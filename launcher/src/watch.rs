use std::env;
use std::io::{stdout, Write};
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::Duration;

use anyhow::Result;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Threading::WaitForInputIdle;

use crate::{certificate, discord, dress, log, proxy, session, storage, veil};



pub fn client(args: &[String]) -> Result<()>
{
	session::load();
	veil::enable(env::var("OCTANE_VEIL").map_or_else(|_| veil::wanted(), |value| value == "1"));
	let pem = certificate::load(Path::new(&args[0]).parent().unwrap())?;
	let key = certificate::fingerprint(&pem)?;
	let proxy = format!("http://127.0.0.1:{}", proxy::start(&pem)?);
	let browser = format!("--proxy-server={proxy} --ignore-certificate-errors-spki-list={key}");
	env::set_var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", browser);
	env::set_var("WEBVIEW2_USER_DATA_FOLDER", crate::root().join("WebView2"));
	env::set_var("https_proxy", proxy);

	storage::recover().ok();
	storage::enter(unsafe { dress::roblox_open() }).ok();
	let mut game = match start(args) {
		Ok(game) => game,
		Err(error) => {
			storage::leave();
			return Err(error);
		}
	};
	log::follow(crate::local().join(r"Roblox\logs"), "_Player_");
	discord::show("play");
	let pid = game.id();
	let mut shown = false;
	while game.try_wait()?.is_none() {
		if unsafe { dress::rename_client(pid) } {
			shown = true;
			stdout().write_all(b"\n").ok();
		}
		sleep(Duration::from_millis(250));
	}
	if !shown && unsafe { dress::raise_client(Path::new(&args[0])) } {
		stdout().write_all(b"\n").ok();
	}
	storage::leave();
	Ok(())
}



pub fn studio(args: &[String]) -> Result<()>
{
	session::load();
	let mut studio = start(args)?;
	log::follow(crate::root().join("logs"), "_Studio_");
	discord::show("studio");

	unsafe { WaitForInputIdle(HANDLE(studio.as_raw_handle() as isize), 60000) };
	stdout().write_all(b"\n").ok();
	studio.wait()?;
	Ok(())
}



fn start(args: &[String]) -> Result<Child>
{
	let dir = Path::new(&args[0]).parent().unwrap();
	Ok(Command::new(&args[0]).args(&args[1..]).current_dir(dir).stdout(Stdio::null()).spawn()?)
}
