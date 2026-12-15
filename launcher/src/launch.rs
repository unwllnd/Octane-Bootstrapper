use std::collections::HashMap;
use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};
use std::{env, fs};

use anyhow::{bail, Context, Result};
use percent_encoding::{percent_decode_str, utf8_percent_encode, NON_ALPHANUMERIC};
use reqwest::Url;
use windows::core::w;
use windows::Win32::System::Threading::{CreateMutexW, WaitForSingleObject, INFINITE};

use crate::window::{self, Status};
use crate::{package, shell, site, update, veil};



pub fn run(args: Vec<String>) -> Result<()>
{
	let studio = args.iter().any(|arg| arg == "--studio" || arg.starts_with("octane-studio:"));
	let name = if studio { "Octane Studio" } else { "Octane" };
	window::show(name, move |status| start(name, studio, &args, status))
}



fn start(name: &str, studio: bool, args: &[String], status: &Status) -> Result<()>
{
	status.text("connecting", name);
	veil::enable(!studio && veil::wanted());
	let http = site::client()?;
	let release = site::release(&http)?;
	if update::install(&http, &release, args)? {
		return Ok(());
	}

	unsafe { WaitForSingleObject(CreateMutexW(None, false, w!("Octane.Install"))?, INFINITE) };
	update::copy_self()?;
	shell::register()?;
	for old in ["clients", "voice", r"Studio\2021"] {
		fs::remove_dir_all(crate::root().join(old)).ok();
	}

	let link = args.iter().find(|arg| arg.starts_with("octane-"));
	let fields = link.map(|link| fields(link)).unwrap_or_default();
	let (exe, parts, mode, args) = if studio {
		(r"Studio\OctaneStudioBeta.exe", "studio", "--run-studio", studio_args(&fields))
	} else if fields.contains_key("gameinfo") {
		(r"Player\RobloxPlayerBeta.exe", "client", "--client", vec![game_link(&fields)?])
	} else {
		(r"Player\RobloxPlayerBeta.exe", "client", "--client", vec!["--app".into()])
	};
	let exe = crate::root().join(exe);
	package::install(&http, name, &exe, &release[parts], status)?;

	status.text("starting", name);
	let veiled = if veil::enabled() { "1" } else { "0" };
	let mut watch = Command::new(env::current_exe()?).arg(mode).arg(exe).args(args).env("OCTANE_VEIL", veiled).stdout(Stdio::piped()).spawn()?;
	if watch.stdout.take().context("no output")?.read(&mut [0])? == 0 {
		bail!("{name} has closed");
	}
	Ok(())
}



fn fields(link: &str) -> HashMap<&str, String>
{
	let pairs = link.split('+').filter_map(|part| part.split_once(':'));
	pairs.map(|(key, value)| (key, percent_decode_str(value).decode_utf8_lossy().into())).collect()
}



fn game_link(fields: &HashMap<&str, String>) -> Result<String>
{
	let ticket = &fields["gameinfo"];
	let place = Url::parse(fields.get("placelauncherurl").context("The link has no place")?)?;
	if !is_safe(ticket) {
		bail!("The link is broken");
	}

	let place = place.query_pairs().filter(|(key, value)| is_safe(key) && is_safe(value));
	let place = Url::parse_with_params("https://www.roblox.com/Game/PlaceLauncher.ashx", place)?;
	let place = utf8_percent_encode(place.as_str(), NON_ALPHANUMERIC);
	let time = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
	Ok(format!("roblox-player:1+launchmode:play+gameinfo:{ticket}+launchtime:{time}+placelauncherurl:{place}+browsertrackerid:0+robloxLocale:en_us+gameLocale:en_us+channel:"))
}



fn studio_args(fields: &HashMap<&str, String>) -> Vec<String>
{
	let names = ["task", "placeId", "universeId", "assetId"];
	let given = names.iter().filter(|name| fields.get(**name).is_some_and(|value| is_safe(value)));
	given.flat_map(|name| [format!("-{name}"), fields[name].clone()]).collect()
}



fn is_safe(text: &str) -> bool
{
	!text.starts_with('-') && text.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
}
