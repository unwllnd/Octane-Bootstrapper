use std::process::Command;
use std::thread::sleep;
use std::time::Duration;
use std::{env, fs};

use anyhow::Result;
use windows::core::w;
use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, IDYES, MB_ICONQUESTION, MB_YESNO};
use winreg::enums::HKEY_CURRENT_USER;
use winreg::RegKey;

use crate::shell::{self, PLAYER, STUDIO};
use crate::update;



pub fn run() -> Result<()>
{
	let me = env::current_exe()?;
	if me == update::launcher() {
		let copy = env::temp_dir().join("OctaneUninstall.exe");
		fs::copy(me, &copy)?;
		Command::new(copy).arg("--uninstall").spawn()?;
		return Ok(());
	}

	let answer = unsafe { MessageBoxW(None, w!("Remove Octane from this computer?"), w!("Octane"), MB_YESNO | MB_ICONQUESTION) };
	if answer != IDYES {
		return Ok(());
	}

	let user = RegKey::predef(HKEY_CURRENT_USER);
	user.delete_subkey_all(shell::UNINSTALL).ok();
	for app in [PLAYER, STUDIO] {
		user.delete_subkey_all(format!(r"Software\Classes\{}", app.link)).ok();
		for shortcut in shell::shortcuts(&app)? {
			fs::remove_file(shortcut).ok();
		}
	}

	sleep(Duration::from_secs(1));
	for folder in ["Player", "Studio", "downloads", "state"] {
		fs::remove_dir_all(crate::root().join(folder)).ok();
	}
	fs::remove_file(update::launcher()).ok();
	Ok(())
}
