use std::fs;
use std::path::{Path, PathBuf};
use std::process::id;

use anyhow::Result;
use serde_json::Value;
use windows::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
use windows::Win32::System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

const KEPT: [&str; 2] = ["LocalStorage", "OTAPatchBackups"];
const PATCHES: [&str; 2] = ["_Patch__InExperiencePatch", "_Patch__UniversalAppPatch"];
const OUR_VERSIONS: u64 = 900_000_000;



fn roblox() -> PathBuf
{
	crate::local().join("Roblox")
}



fn ours() -> PathBuf
{
	crate::root().join("RobloxData")
}



fn sessions() -> PathBuf
{
	ours().join("sessions")
}



fn marker() -> PathBuf
{
	ours().join("inside")
}



fn parked(name: &str) -> PathBuf
{
	roblox().join(format!("{name}.roblox"))
}



fn alive(pid: u32) -> bool
{
	unsafe {
		let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
		let mut code = 0u32;
		let running = GetExitCodeProcess(process, &mut code).is_ok() && code == STILL_ACTIVE.0 as u32;
		CloseHandle(process).ok();
		running
	}
}



fn others() -> usize
{
	let Ok(entries) = fs::read_dir(sessions()) else { return 0 };
	let mut count = 0;
	for entry in entries.flatten() {
		let pid = entry.file_name().to_string_lossy().parse::<u32>().unwrap_or(0);
		if pid == id() {
			continue;
		}
		if pid != 0 && alive(pid) {
			count += 1;
		} else {
			fs::remove_file(entry.path()).ok();
		}
	}
	count
}



fn spare(path: &Path) -> PathBuf
{
	let mut index = 1;
	loop {
		let candidate = PathBuf::from(format!("{}.{index}", path.display()));
		if !candidate.exists() {
			return candidate;
		}
		index += 1;
	}
}



fn clean_patches(storage: &Path)
{
	let file = storage.join("appStorage.json");
	let Ok(text) = fs::read_to_string(&file) else { return };
	let Ok(mut root) = serde_json::from_str::<Value>(&text) else { return };
	let mut changed = false;
	for key in PATCHES {
		let Some(raw) = root.get(key).and_then(Value::as_str) else { continue };
		let Ok(mut stored) = serde_json::from_str::<Value>(raw) else { continue };
		let Some(apps) = stored.as_object_mut() else { continue };
		for configs in apps.values_mut() {
			let Some(list) = configs.as_array_mut() else { continue };
			let before = list.len();
			list.retain(|config| {
				let version = &config["AssetVersion"];
				let number = version.as_u64().or_else(|| version.as_str().and_then(|text| text.parse().ok())).unwrap_or(0);
				number < OUR_VERSIONS
			});
			changed |= list.len() != before;
		}
		if changed {
			root[key] = Value::String(stored.to_string());
		}
	}
	if changed {
		fs::write(&file, root.to_string()).ok();
	}
}



fn swapped() -> Vec<String>
{
	fs::read_to_string(marker()).unwrap_or_default().lines().map(str::to_string).filter(|name| KEPT.contains(&name.as_str())).collect()
}



fn swap_out() -> Result<()>
{
	for name in swapped() {
		let live = roblox().join(&name);
		let own = ours().join(&name);
		let kept = parked(&name);
		if live.exists() {
			let target = if own.exists() { spare(&own) } else { own };
			fs::rename(&live, target)?;
		}
		if kept.exists() {
			fs::rename(&kept, &live)?;
		}
	}
	fs::remove_file(marker()).ok();
	Ok(())
}



pub fn recover() -> Result<()>
{
	if marker().exists() && others() == 0 {
		swap_out()?;
	}
	Ok(())
}



pub fn enter(roblox_running: bool) -> Result<bool>
{
	fs::create_dir_all(sessions())?;
	let shared = others() > 0;
	fs::write(sessions().join(id().to_string()), b"")?;
	if shared || marker().exists() {
		return Ok(marker().exists());
	}
	if roblox_running {
		return Ok(false);
	}
	let mut moved = String::new();
	for name in KEPT {
		let live = roblox().join(name);
		if live.exists() {
			if name == "LocalStorage" {
				clean_patches(&live);
			}
			fs::rename(&live, parked(name))?;
		}
		moved.push_str(name);
		moved.push('\n');
		fs::write(marker(), &moved)?;
		let own = ours().join(name);
		if own.exists() {
			fs::rename(&own, &live)?;
		}
	}
	Ok(true)
}



pub fn leave()
{
	fs::remove_file(sessions().join(id().to_string())).ok();
	if marker().exists() && others() == 0 {
		swap_out().ok();
	}
}
