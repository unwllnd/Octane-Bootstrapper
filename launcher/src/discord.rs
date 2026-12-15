use std::fs::*;
use std::io::*;
use std::process;
use std::sync::atomic::Ordering::Relaxed;
use std::thread::{self, sleep};
use std::time::*;

use anyhow::{Context, Result};
use reqwest::header::COOKIE;
use serde_json::{json, Value};

use crate::log::PLACE;
use crate::{session, site};



pub fn show(mode: &'static str)
{
	let start = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
	thread::spawn(move || loop {
		talk(mode, start).ok();
		sleep(Duration::from_secs(15));
	});
}



fn talk(mode: &str, start: u64) -> Result<()>
{
	let pipe = |n| OpenOptions::new().read(true).write(true).open(format!(r"\\.\pipe\discord-ipc-{n}"));
	let mut pipe = (0..10).find_map(|n| pipe(n).ok()).context("Discord is closed")?;
	send(&mut pipe, 0, json!({ "v": 1, "client_id": "1551561149126942810" }))?;

	let http = site::client()?;
	let mut shown = json!(null);
	loop {
		let place = PLACE.load(Relaxed);
		let url = format!("{}/rich-presence/discord?mode={mode}&placeId={place}", crate::SITE);
		let answer = http.get(url).header(COOKIE, session::cookie()).send()?.error_for_status()?;
		let mut activity: Value = answer.json()?;
		activity["timestamps"] = json!({ "start": start });

		if activity != shown {
			let args = json!({ "pid": process::id(), "activity": activity });
			send(&mut pipe, 1, json!({ "cmd": "SET_ACTIVITY", "nonce": "octane", "args": args }))?;
			shown = activity;
		}
		for _ in 0..15 {
			if PLACE.load(Relaxed) == place {
				sleep(Duration::from_secs(1));
			}
		}
	}
}



fn send(pipe: &mut File, kind: u32, message: Value) -> Result<()>
{
	let message = message.to_string();
	let head = [kind.to_le_bytes(), (message.len() as u32).to_le_bytes()].concat();
	pipe.write_all(&[&head, message.as_bytes()].concat())?;

	let mut head = [0; 8];
	pipe.read_exact(&mut head)?;
	let size = u32::from_le_bytes(head[4..].try_into()?);
	pipe.read_exact(&mut vec![0; size as usize])?;
	Ok(())
}
