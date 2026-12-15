use std::path::{Path, PathBuf};

use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::shell::{self, PLAYER};



pub unsafe fn rename_client(pid: u32) -> bool
{
	let mut after = HWND(0);
	loop {
		let game = FindWindowExW(HWND(0), after, w!("WINDOWSCLIENT"), w!("Roblox"));
		if game == HWND(0) {
			return false;
		}
		let mut owner = 0u32;
		GetWindowThreadProcessId(game, Some(&mut owner));
		if owner == pid {
			return dress(game).is_ok();
		}
		after = game;
	}
}



pub unsafe fn roblox_open() -> bool
{
	FindWindowW(w!("WINDOWSCLIENT"), PCWSTR::null()) != HWND(0)
}



pub unsafe fn raise_client(exe: &Path) -> bool
{
	let mut after = HWND(0);
	loop {
		let game = FindWindowExW(HWND(0), after, w!("WINDOWSCLIENT"), PCWSTR::null());
		if game == HWND(0) {
			return false;
		}
		let mut owner = 0u32;
		GetWindowThreadProcessId(game, Some(&mut owner));
		if image_of(owner).is_some_and(|image| image.as_os_str().eq_ignore_ascii_case(exe.as_os_str())) {
			if IsIconic(game).as_bool() {
				ShowWindow(game, SW_RESTORE);
			}
			SetForegroundWindow(game);
			return true;
		}
		after = game;
	}
}



unsafe fn image_of(pid: u32) -> Option<PathBuf>
{
	let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
	let mut buffer = [0u16; 1024];
	let mut size = buffer.len() as u32;
	let found = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut size);
	CloseHandle(process).ok();
	found.ok()?;
	Some(PathBuf::from(String::from_utf16_lossy(&buffer[..size as usize])))
}



unsafe fn dress(game: HWND) -> anyhow::Result<()>
{
	let exe = GetModuleHandleW(None)?;
	let small = LoadImageW(exe, PCWSTR(1 as _), IMAGE_ICON, 16, 16, LR_SHARED)?;
	let big = LoadImageW(exe, PCWSTR(1 as _), IMAGE_ICON, 32, 32, LR_SHARED)?;
	PostMessageW(game, WM_SETICON, WPARAM(ICON_SMALL as usize), LPARAM(small.0))?;
	PostMessageW(game, WM_SETICON, WPARAM(ICON_BIG as usize), LPARAM(big.0))?;

	shell::set_taskbar(game, &PLAYER)?;
	Ok(SetWindowTextW(game, w!("Octane"))?)
}
