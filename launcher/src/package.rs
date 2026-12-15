use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use reqwest::blocking::Client;
use serde_json::Value;
use zip::ZipArchive;

use crate::site;
use crate::window::Status;



pub fn install(http: &Client, name: &str, exe: &Path, parts: &Value, status: &Status) -> Result<()>
{
	let installed = exe.exists();
	if installed && OpenOptions::new().write(true).open(exe).is_err() {
		return Ok(());
	}

	let dir = exe.parent().unwrap();
	let parts = parts.as_array().context("The update has no files")?;
	let state = |part: &Value| format!("{name} {}", part["name"].as_str().unwrap_or_default());
	let missing = |part: &Value| {
		crate::load_state(&format!("{}.files", state(part))).is_some_and(|list| {
			list.lines().filter(|file| file.ends_with(".dll") || file.ends_with(".exe")).any(|file| !dir.join(file).exists())
		})
	};
	let parts = parts.iter().filter(|part| !installed || crate::load_state(&state(part)).as_deref() != part["hash"].as_str() || missing(part));
	let total: u64 = parts.clone().filter_map(|part| part["size"].as_u64()).sum();

	let mut ready = 0;
	for part in parts {
		status.text(if installed { "upgrading" } else { "installing" }, name);
		let hash = part["hash"].as_str().unwrap_or_default();
		let zip = site::download(http, hash, |size| status.progress((ready + size) as f32 / total as f32))?;
		unpack(&zip, dir, &format!("{}.files", state(part)))?;
		fs::remove_file(zip)?;
		crate::save_state(&state(part), hash)?;
		ready += part["size"].as_u64().unwrap_or_default();
	}
	Ok(())
}



fn unpack(zip: &Path, dir: &Path, list: &str) -> Result<()>
{
	for old in crate::load_state(list).unwrap_or_default().lines() {
		fs::remove_file(dir.join(old)).ok();
	}

	let mut zip = ZipArchive::new(File::open(zip)?)?;
	let mut files = vec![];
	let mut copies = String::new();
	for i in 0..zip.len() {
		let mut file = zip.by_index(i)?;
		if file.name() == "copies.txt" {
			copies = io::read_to_string(file)?;
			continue;
		}
		let path = file.enclosed_name().context("The update has a bad file")?;
		io::copy(&mut file, &mut File::create(free(dir.join(path))?)?)?;
		files.push(file.name().to_string());
	}

	for (from, to) in copies.lines().filter_map(|line| line.split_once('\t')) {
		fs::hard_link(dir.join(from), free(dir.join(to))?)?;
		files.push(to.to_string());
	}
	crate::save_state(list, &files.join("\n"))
}



fn free(path: PathBuf) -> Result<PathBuf>
{
	fs::create_dir_all(path.parent().unwrap())?;
	fs::remove_file(&path).ok();
	Ok(path)
}
