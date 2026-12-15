use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::Mutex;
use std::{fs, slice};

use anyhow::Result;
use hyper::header::*;
use windows::Win32::Foundation::*;
use windows::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPT_INTEGER_BLOB as Blob};

static SESSION: Mutex<String> = Mutex::new(String::new());



pub fn load()
{
	let saved = fs::read(file()).ok().and_then(|bytes| crypt(bytes, false).ok());
	*SESSION.lock().unwrap() = saved.and_then(|bytes| String::from_utf8(bytes).ok()).unwrap_or_default();
}



pub fn cookie() -> String
{
	format!(".ROBLOSECURITY={}", SESSION.lock().unwrap())
}



pub fn attach(headers: &mut HeaderMap) -> Result<()>
{
	headers.insert(COOKIE, HeaderValue::try_from(cookie())?);
	Ok(())
}



pub fn keep(headers: &mut HeaderMap) -> Result<()>
{
	for cookie in headers.get_all(SET_COOKIE) {
		let Some(cookie) = cookie.to_str()?.strip_prefix(".ROBLOSECURITY=") else { continue };
		let value = cookie.split(';').next().unwrap();
		fs::write(file(), crypt(value.into(), true)?)?;
		*SESSION.lock().unwrap() = value.into();
	}
	headers.remove(SET_COOKIE);
	Ok(())
}



fn file() -> PathBuf
{
	crate::root().join(r"state\session")
}



fn crypt(mut bytes: Vec<u8>, lock: bool) -> Result<Vec<u8>>
{
	let from = Blob { cbData: bytes.len() as u32, pbData: bytes.as_mut_ptr() };
	let mut to = Blob::default();
	unsafe {
		if lock {
			CryptProtectData(&from, None, None, None, None, 0, &mut to)?;
		} else {
			CryptUnprotectData(&from, None, None, None, None, 0, &mut to)?;
		}
		let copy = slice::from_raw_parts(to.pbData, to.cbData as usize).to_vec();
		LocalFree(HLOCAL(to.pbData as *mut c_void)).ok();
		Ok(copy)
	}
}
