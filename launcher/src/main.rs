#![windows_subsystem = "windows"]

mod certificate;
mod discord;
mod dress;
mod launch;
mod log;
mod package;
mod proxy;
mod relay;
mod session;
mod shell;
mod site;
mod storage;
mod uninstall;
mod update;
mod veil;
mod watch;
mod window;

use std::path::PathBuf;
use std::{env, fs};

use anyhow::Result;

const SITE: &str = "https://octane.wtf";



fn main() -> Result<()>
{
	let args: Vec<String> = env::args().skip(1).collect();
	match args.first().map(String::as_str) {
		Some("--client") => watch::client(&args[1..]),
		Some("--run-studio") => watch::studio(&args[1..]),
		Some("--uninstall") => uninstall::run(),
		_ => launch::run(args),
	}
}



fn local() -> PathBuf
{
	env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA is not set").into()
}



fn root() -> PathBuf
{
	local().join("Octane")
}



fn load_state(name: &str) -> Option<String>
{
	fs::read_to_string(root().join("state").join(name)).ok()
}



fn save_state(name: &str, text: &str) -> Result<()>
{
	fs::create_dir_all(root().join("state"))?;
	Ok(fs::write(root().join("state").join(name), text)?)
}
