use std::fs::{self, File};
use std::io::{self, BufRead, BufReader};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::thread;
use std::time::{Duration, SystemTime};

pub static PLACE: AtomicU64 = AtomicU64::new(0);



pub fn follow(folder: PathBuf, kind: &'static str)
{
	let since = SystemTime::now() - Duration::from_secs(20);
	thread::spawn(move || loop {
		thread::sleep(Duration::from_secs(1));
		for log in fs::read_dir(&folder).into_iter().flatten().flatten() {
			let fresh = log.metadata().and_then(|meta| meta.created()).is_ok_and(|born| born > since);
			if fresh && log.file_name().to_string_lossy().contains(kind) {
				read(log.path()).ok();
			}
		}
	});
}



fn read(log: PathBuf) -> io::Result<()>
{
	let mut log = BufReader::new(File::open(log)?);
	let mut line = vec![];
	loop {
		if log.read_until(b'\n', &mut line)? == 0 {
			thread::sleep(Duration::from_secs(1));
		}
		if !line.ends_with(b"\n") {
			continue;
		}

		let text = String::from_utf8_lossy(&line);
		if text.contains("leaveUGCGameInternal") || text.contains("close IDE doc") {
			PLACE.store(0, Relaxed);
		}
		if text.contains("[FLog::Network] Connection attempt failed") {
			crate::veil::fallback();
		}
		for opened in ["' place ", "open place (identifier = "] {
			let Some((_, rest)) = text.split_once(opened) else { continue };
			let digits = rest.split(|c: char| !c.is_ascii_digit()).next().unwrap();
			PLACE.store(digits.parse().unwrap_or(0), Relaxed);
		}
		line.clear();
	}
}
