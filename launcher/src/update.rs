use std::path::{Path, PathBuf};
use std::process::{id, Command};
use std::{env, fs};

use anyhow::Result;
use reqwest::blocking::Client;
use serde_json::Value;

use crate::site;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");



pub fn launcher() -> PathBuf
{
	crate::root().join("OctanePlayerLauncher.exe")
}



pub fn install(http: &Client, release: &Value, args: &[String]) -> Result<bool>
{
	if release["version"] == VERSION || env::var_os("OCTANE_UPDATED").is_some() {
		return Ok(false);
	}

	let new = site::download(http, release["launcher"].as_str().unwrap_or_default(), |_| ())?;
	replace(&new)?;
	fs::remove_file(new)?;
	Command::new(launcher()).args(args).env("OCTANE_UPDATED", "1").spawn()?;
	Ok(true)
}



pub fn copy_self() -> Result<()>
{
	let me = env::current_exe()?;
	if me != launcher() {
		replace(&me)?;
	}
	for file in fs::read_dir(crate::root())?.flatten() {
		if file.file_name().to_string_lossy().starts_with("bootstrapper.") {
			fs::remove_file(file.path()).ok();
		}
	}
	Ok(())
}



fn replace(new: &Path) -> Result<()>
{
	fs::create_dir_all(crate::root())?;
	fs::rename(launcher(), crate::root().join(format!("bootstrapper.{}", id()))).ok();
	fs::copy(new, launcher())?;
	Ok(())
}
