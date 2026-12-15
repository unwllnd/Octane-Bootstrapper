use std::fs::{self, File, OpenOptions};
use std::future::Future;
use std::io::{copy, Read, Write};
use std::path::PathBuf;
use std::thread::sleep;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use base64::prelude::*;
use reqwest::blocking::Client;
use reqwest::header::{HeaderMap, HeaderValue, RANGE, USER_AGENT};
use ring::digest::{digest, SHA256};
use ring::signature::{UnparsedPublicKey, ED25519};
use serde_json::Value;
use tokio::io::AsyncReadExt;

use crate::{relay, veil};

const AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) OctaneBootstrapper/2.0 (+https://www.octane.wtf)";



pub fn client() -> Result<Client>
{
	Ok(Client::builder().user_agent(AGENT).timeout(Duration::from_secs(60)).build()?)
}



fn relayed<T>(work: impl Future<Output = Result<T>>) -> Result<T>
{
	tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(work)
}



fn headers(from: Option<u64>) -> Result<HeaderMap>
{
	let mut headers = HeaderMap::new();
	headers.insert(USER_AGENT, HeaderValue::from_static(AGENT));
	if let Some(from) = from {
		headers.insert(RANGE, HeaderValue::try_from(format!("bytes={from}-"))?);
	}
	Ok(headers)
}



async fn text(url: &str) -> Result<String>
{
	let (_link, mut answer) = relay::get(url, &headers(None)?).await?;
	if !answer.status.is_success() {
		bail!("The server answered {}", answer.status);
	}
	let mut bytes = Vec::new();
	answer.stream.read_to_end(&mut bytes).await?;
	Ok(String::from_utf8(bytes)?)
}



async fn save(url: &str, file: &mut File, mut size: u64, progress: &impl Fn(u64)) -> Result<()>
{
	let (_link, mut answer) = relay::get(url, &headers(Some(size))?).await?;
	if answer.status == 416 {
		return Ok(());
	}
	if answer.status != 206 {
		bail!("The server answered {}", answer.status);
	}
	let mut buffer = vec![0u8; 1 << 16];
	loop {
		let read = answer.stream.read(&mut buffer).await?.unwrap_or(0);
		if read == 0 {
			return Ok(());
		}
		file.write_all(&buffer[..read])?;
		size += read as u64;
		progress(size);
	}
}



pub fn release(http: &Client) -> Result<Value>
{
	let url = format!("{}/setup/release", crate::SITE);
	let text = if veil::enabled() { relayed(text(&url))? } else { http.get(url).send()?.error_for_status()?.text()? };
	let (signature, release) = text.split_once('\n').context("The update is broken")?;
	let signature = BASE64_STANDARD.decode(signature)?;

	let octane = UnparsedPublicKey::new(&ED25519, include_bytes!("../release.pub"));
	if octane.verify(release.as_bytes(), &signature).is_err() {
		bail!("The update is not from Octane");
	}
	Ok(serde_json::from_str(release)?)
}



pub fn download(http: &Client, hash: &str, progress: impl Fn(u64)) -> Result<PathBuf>
{
	let path = crate::root().join("downloads").join(hash);
	fs::create_dir_all(crate::root().join("downloads"))?;

	let mut tries = 0;
	while let Err(error) = resume(http, hash, &path, &progress) {
		tries += 1;
		if tries == 20 {
			return Err(error);
		}
		sleep(Duration::from_secs(2));
	}

	let real = digest(&SHA256, &fs::read(&path)?);
	if real.as_ref().iter().map(|byte| format!("{byte:02x}")).collect::<String>() != hash {
		fs::remove_file(path)?;
		bail!("The download is damaged, try again");
	}
	Ok(path)
}



fn resume(http: &Client, hash: &str, path: &PathBuf, progress: &impl Fn(u64)) -> Result<()>
{
	let mut file = OpenOptions::new().create(true).append(true).open(path)?;
	let mut size = file.metadata()?.len();
	let url = format!("{}/setup/files/{hash}.zip", crate::SITE);
	if veil::enabled() {
		return relayed(save(&url, &mut file, size, progress));
	}
	let mut answer = http.get(url).header(RANGE, format!("bytes={size}-")).send()?;
	if answer.status() == 416 {
		return Ok(());
	}
	if answer.status() != 206 {
		bail!("The server answered {}", answer.status());
	}

	loop {
		match copy(&mut answer.by_ref().take(1 << 20), &mut file)? {
			0 => return Ok(()),
			more => size += more,
		}
		progress(size);
	}
}
