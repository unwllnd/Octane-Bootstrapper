use std::collections::HashMap;
use std::net::{SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::Result;
use tokio::sync::mpsc;
use wtransport::Connection;

use crate::relay;

const VEIL_PORT: u16 = 64980;
const TURN_PORT: u16 = 64908;
const PROBE_CLAMP: usize = 1160;
const MAGIC: [u8; 16] = [0x00, 0xff, 0xff, 0x00, 0xfe, 0xfe, 0xfe, 0xfe, 0xfd, 0xfd, 0xfd, 0xfd, 0x12, 0x34, 0x56, 0x78];
const VERSION: u8 = 0x5B;
const PROBE_LIMIT: usize = 1400;
const IDLE: Duration = Duration::from_secs(600);
const REMEMBER: Duration = Duration::from_secs(86400);
const BLOCKED: [&str; 2] = ["EG", "RU"];
const TRACES: [&str; 2] = ["https://octane.wtf/cdn-cgi/trace", "https://www.cloudflare.com/cdn-cgi/trace"];

static ENABLED: AtomicBool = AtomicBool::new(false);
static TURNING: AtomicBool = AtomicBool::new(false);

static ENCODE: [u8; 256] = [
	0x54, 0xba, 0xc8, 0x79, 0x7e, 0xd2, 0x17, 0x85, 0x7c, 0xc3, 0x42, 0x9d, 0x33, 0x3f, 0x8a, 0x93,
	0x7a, 0x44, 0xf5, 0xd9, 0x88, 0x50, 0xf7, 0x39, 0xac, 0x04, 0x2c, 0xa3, 0xf3, 0xff, 0x3e, 0x40,
	0xd1, 0x16, 0xc7, 0x94, 0x53, 0xd8, 0x49, 0x59, 0xa9, 0x56, 0xd4, 0xde, 0x6f, 0x57, 0x19, 0x4d,
	0x4f, 0xeb, 0x1b, 0x63, 0x29, 0x8e, 0xb3, 0xb7, 0xcc, 0x46, 0x0d, 0x65, 0x5e, 0x1f, 0xa1, 0x36,
	0x10, 0x89, 0xfa, 0x91, 0x99, 0x4e, 0xf8, 0x27, 0x5a, 0xf6, 0xd3, 0x60, 0x71, 0xfc, 0x95, 0xaf,
	0x3b, 0xf4, 0xc6, 0x1d, 0x31, 0x73, 0xd5, 0x34, 0x14, 0x9a, 0xf9, 0xab, 0x75, 0x61, 0x6c, 0x1c,
	0x24, 0x5c, 0xe7, 0xe1, 0x05, 0x90, 0xea, 0x07, 0xe2, 0x0e, 0x72, 0xbf, 0x0f, 0xb8, 0xf2, 0x03,
	0x38, 0x97, 0xe5, 0xb9, 0xaa, 0xdc, 0x32, 0xfd, 0x70, 0x8b, 0xda, 0xef, 0xa0, 0xc4, 0xb1, 0x82,
	0xdd, 0x3d, 0x1a, 0x83, 0x6e, 0x62, 0xcb, 0x41, 0x78, 0x81, 0x0b, 0xc0, 0x15, 0x45, 0x8f, 0x51,
	0x9e, 0x8c, 0xbb, 0x68, 0x3a, 0xe4, 0xd6, 0xb0, 0xad, 0x18, 0x92, 0x43, 0x25, 0x6b, 0x76, 0xbd,
	0x5b, 0x22, 0xdb, 0xe9, 0x7d, 0x2a, 0x23, 0xfb, 0x08, 0x47, 0xb5, 0x55, 0x9f, 0xa7, 0x86, 0x52,
	0x6a, 0x20, 0x67, 0x69, 0x66, 0xd7, 0xee, 0x00, 0xec, 0x01, 0x28, 0x2f, 0xbe, 0xc9, 0x64, 0x09,
	0x35, 0x98, 0x02, 0xa4, 0x30, 0xb2, 0x6d, 0x3c, 0xa8, 0x11, 0x5d, 0x4b, 0xc1, 0x4c, 0x8d, 0x58,
	0xe0, 0xa6, 0x80, 0xe6, 0x74, 0x2d, 0xa5, 0x21, 0x77, 0x13, 0xc2, 0xe8, 0xae, 0xf0, 0x37, 0xf1,
	0x9b, 0xfe, 0x96, 0x2e, 0xa2, 0x26, 0x2b, 0xc5, 0x4a, 0xb6, 0xca, 0xcd, 0x7f, 0x12, 0xd0, 0xed,
	0xb4, 0x87, 0xce, 0x06, 0x9c, 0x1e, 0x48, 0x7b, 0xdf, 0x0c, 0x0a, 0xbc, 0xcf, 0xe3, 0x84, 0x5f,
];
static DECODE: [u8; 256] = [
	0xb7, 0xb9, 0xc2, 0x6f, 0x19, 0x64, 0xf3, 0x67, 0xa8, 0xbf, 0xfa, 0x8a, 0xf9, 0x3a, 0x69, 0x6c,
	0x40, 0xc9, 0xed, 0xd9, 0x58, 0x8c, 0x21, 0x06, 0x99, 0x2e, 0x82, 0x32, 0x5f, 0x53, 0xf5, 0x3d,
	0xb1, 0xd7, 0xa1, 0xa6, 0x60, 0x9c, 0xe5, 0x47, 0xba, 0x34, 0xa5, 0xe6, 0x1a, 0xd5, 0xe3, 0xbb,
	0xc4, 0x54, 0x76, 0x0c, 0x57, 0xc0, 0x3f, 0xde, 0x70, 0x17, 0x94, 0x50, 0xc7, 0x81, 0x1e, 0x0d,
	0x1f, 0x87, 0x0a, 0x9b, 0x11, 0x8d, 0x39, 0xa9, 0xf6, 0x26, 0xe8, 0xcb, 0xcd, 0x2f, 0x45, 0x30,
	0x15, 0x8f, 0xaf, 0x24, 0x00, 0xab, 0x29, 0x2d, 0xcf, 0x27, 0x48, 0xa0, 0x61, 0xca, 0x3c, 0xff,
	0x4b, 0x5d, 0x85, 0x33, 0xbe, 0x3b, 0xb4, 0xb2, 0x93, 0xb3, 0xb0, 0x9d, 0x5e, 0xc6, 0x84, 0x2c,
	0x78, 0x4c, 0x6a, 0x55, 0xd4, 0x5c, 0x9e, 0xd8, 0x88, 0x03, 0x10, 0xf7, 0x08, 0xa4, 0x04, 0xec,
	0xd2, 0x89, 0x7f, 0x83, 0xfe, 0x07, 0xae, 0xf1, 0x14, 0x41, 0x0e, 0x79, 0x91, 0xce, 0x35, 0x8e,
	0x65, 0x43, 0x9a, 0x0f, 0x23, 0x4e, 0xe2, 0x71, 0xc1, 0x44, 0x59, 0xe0, 0xf4, 0x0b, 0x90, 0xac,
	0x7c, 0x3e, 0xe4, 0x1b, 0xc3, 0xd6, 0xd1, 0xad, 0xc8, 0x28, 0x74, 0x5b, 0x18, 0x98, 0xdc, 0x4f,
	0x97, 0x7e, 0xc5, 0x36, 0xf0, 0xaa, 0xe9, 0x37, 0x6d, 0x73, 0x01, 0x92, 0xfb, 0x9f, 0xbc, 0x6b,
	0x8b, 0xcc, 0xda, 0x09, 0x7d, 0xe7, 0x52, 0x22, 0x02, 0xbd, 0xea, 0x86, 0x38, 0xeb, 0xf2, 0xfc,
	0xee, 0x20, 0x05, 0x4a, 0x2a, 0x56, 0x96, 0xb5, 0x25, 0x13, 0x7a, 0xa2, 0x75, 0x80, 0x2b, 0xf8,
	0xd0, 0x63, 0x68, 0xfd, 0x95, 0x72, 0xd3, 0x62, 0xdb, 0xa3, 0x66, 0x31, 0xb8, 0xef, 0xb6, 0x7b,
	0xdd, 0xdf, 0x6e, 0x1c, 0x51, 0x12, 0x49, 0x16, 0x46, 0x5a, 0x42, 0xa7, 0x4d, 0x77, 0xe1, 0x1d,
];


pub fn enable(on: bool)
{
	ENABLED.store(on, Ordering::Relaxed);
}



pub fn enabled() -> bool
{
	ENABLED.load(Ordering::Relaxed)
}



pub fn wanted() -> bool
{
	match crate::load_state("veil").as_deref().map(str::trim) {
		Some("on") => return true,
		Some("off") => return false,
		Some(text) if text.strip_prefix("auto ").and_then(|until| until.parse::<u64>().ok()).is_some_and(|until| until > now()) => return true,
		_ => {}
	}
	let Ok(http) = reqwest::blocking::Client::builder().timeout(Duration::from_secs(4)).no_proxy().build() else { return false };
	TRACES
		.iter()
		.find_map(|url| http.get(*url).send().and_then(|answer| answer.text()).ok())
		.is_some_and(|trace| trace.lines().any(|line| BLOCKED.iter().any(|country| line == format!("loc={country}"))))
}



pub fn fallback()
{
	if crate::load_state("veil").as_deref().map(str::trim) == Some("off") {
		return;
	}
	ENABLED.store(true, Ordering::Relaxed);
	if crate::load_state("veil").as_deref().map(str::trim) != Some("on") {
		crate::save_state("veil", &format!("auto {}", now() + REMEMBER.as_secs())).ok();
	}
}



fn now() -> u64
{
	SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs())
}



fn encode(data: &[u8], port: u16) -> Vec<u8>
{
	let mut out = Vec::with_capacity(data.len() + 3);
	out.push(VERSION);
	out.push((port >> 8) as u8);
	out.push(port as u8);
	out.extend(data.iter().map(|byte| ENCODE[*byte as usize]));
	out
}



fn decode(data: &[u8], port: u16) -> Option<Vec<u8>>
{
	if data.len() < 4 || data[0] != VERSION || (u16::from(data[1]) << 8 | u16::from(data[2])) != port {
		return None;
	}
	Some(data[3..].iter().map(|byte| DECODE[*byte as usize]).collect())
}



pub fn start(host: &str, port: u16) -> Result<u16>
{
	let local = UdpSocket::bind(("127.0.0.1", 0))?;
	let opened = local.local_addr()?.port();
	let host = host.to_string();
	thread::spawn(move || {
		let Ok(runtime) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
		match runtime.block_on(relay::session(&host, &port.to_string())) {
			Some(connection) => runtime.block_on(quic(local, connection)),
			None => {
				udp(local, &host, port).ok();
			}
		}
	});
	Ok(opened)
}



pub fn turn(host: &str)
{
	if TURNING.swap(true, Ordering::Relaxed) {
		return;
	}
	let host = host.to_string();
	thread::spawn(move || {
		let Ok(runtime) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return };
		runtime.block_on(turns(host));
	});
}



async fn turns(host: String)
{
	let Ok(local) = tokio::net::UdpSocket::bind(("0.0.0.0", TURN_PORT)).await else { return };
	let local = Arc::new(local);
	let mut flows: HashMap<SocketAddr, mpsc::UnboundedSender<Vec<u8>>> = HashMap::new();
	let mut buffer = [0u8; 2048];
	loop {
		let Ok((size, from)) = local.recv_from(&mut buffer).await else { continue };
		let packet = buffer[..size].to_vec();
		let packet = match flows.get(&from) {
			Some(flow) => match flow.send(packet) {
				Ok(()) => continue,
				Err(back) => back.0,
			},
			None => packet,
		};
		let (sender, receiver) = mpsc::unbounded_channel();
		sender.send(packet).ok();
		flows.insert(from, sender);
		tokio::spawn(turn_flow(host.clone(), from, local.clone(), receiver));
	}
}



async fn turn_flow(host: String, client: SocketAddr, local: Arc<tokio::net::UdpSocket>, mut packets: mpsc::UnboundedReceiver<Vec<u8>>)
{
	if let Some(connection) = relay::session(&host, &TURN_PORT.to_string()).await {
		loop {
			tokio::select! {
				packet = packets.recv() => {
					let Some(packet) = packet else { return };
					if packet.len() <= connection.max_datagram_size().unwrap_or(0) {
						connection.send_datagram(&packet).ok();
					}
				}
				datagram = connection.receive_datagram() => {
					let Ok(datagram) = datagram else { return };
					local.send_to(&datagram.payload(), client).await.ok();
				}
				_ = tokio::time::sleep(IDLE) => return,
			}
		}
	}
	let Ok(remote) = tokio::net::UdpSocket::bind(("0.0.0.0", 0)).await else { return };
	if remote.connect((host.as_str(), VEIL_PORT)).await.is_err() {
		return;
	}
	let mut buffer = [0u8; 2048];
	loop {
		tokio::select! {
			packet = packets.recv() => {
				let Some(packet) = packet else { return };
				remote.send(&encode(&packet, TURN_PORT)).await.ok();
			}
			received = remote.recv(&mut buffer) => {
				let Ok(size) = received else { continue };
				if let Some(data) = decode(&buffer[..size], TURN_PORT) {
					local.send_to(&data, client).await.ok();
				}
			}
			_ = tokio::time::sleep(IDLE) => return,
		}
	}
}



async fn quic(local: UdpSocket, connection: Connection)
{
	if local.set_nonblocking(true).is_err() {
		return;
	}
	let Ok(local) = tokio::net::UdpSocket::from_std(local) else { return };
	let mut client = None;
	let mut buffer = [0u8; 2048];
	loop {
		tokio::select! {
			received = local.recv_from(&mut buffer) => {
				let Ok((size, from)) = received else { return };
				client = Some(from);
				let limit = connection.max_datagram_size().unwrap_or(0);
				let probe = (buffer[0] == 0x7b || buffer[0] == 0x05) && size > 17 && buffer[1..17] == MAGIC;
				if probe && size > limit.min(PROBE_CLAMP) {
					connection.send_datagram(&buffer[..limit.min(PROBE_CLAMP)]).ok();
				} else if size <= limit {
					connection.send_datagram(&buffer[..size]).ok();
				}
			}
			datagram = connection.receive_datagram() => {
				let Ok(datagram) = datagram else { return };
				if let Some(target) = client {
					local.send_to(&datagram.payload(), target).await.ok();
				}
			}
			_ = tokio::time::sleep(IDLE) => return,
		}
	}
}



fn udp(local: UdpSocket, host: &str, port: u16) -> Result<()>
{
	let remote = UdpSocket::bind(("0.0.0.0", 0))?;
	remote.connect((host, VEIL_PORT))?;
	local.set_read_timeout(Some(IDLE))?;
	remote.set_read_timeout(Some(IDLE))?;
	let client: Arc<Mutex<Option<SocketAddr>>> = Arc::new(Mutex::new(None));

	let (inbound, outbound, seen) = (local.try_clone()?, remote.try_clone()?, client.clone());
	thread::spawn(move || {
		let mut buffer = [0u8; 2048];
		while let Ok((size, from)) = inbound.recv_from(&mut buffer) {
			*seen.lock().unwrap() = Some(from);
			let data = &buffer[..size];
			if size > PROBE_LIMIT && (data[0] == 0x7b || data[0] == 0x05) {
				continue;
			}
			outbound.send(&encode(data, port)).ok();
		}
	});
	thread::spawn(move || {
		let mut buffer = [0u8; 2048];
		while let Ok(size) = remote.recv(&mut buffer) {
			let Some(data) = decode(&buffer[..size], port) else { continue };
			let target = *client.lock().unwrap();
			if let Some(target) = target {
				local.send_to(&data, target).ok();
			}
		}
	});
	Ok(())
}
