use std::io;
use std::pin::Pin;
use std::sync::{Arc, Mutex, OnceLock};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use anyhow::{bail, Context as _, Result};
use hyper::body::{Body as Payload, Bytes, Frame};
use hyper::header::{HeaderMap, HeaderName, HeaderValue};
use hyper::{Response, StatusCode};
use reqwest::Body;
use ring::digest::{digest, SHA256};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{verify_tls12_signature, verify_tls13_signature, WebPkiSupportedAlgorithms};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use serde_json::{json, Value};
use tokio::io::{AsyncRead, AsyncWriteExt, ReadBuf};
use wtransport::{ClientConfig, Connection, Endpoint, RecvStream, SendStream};

pub const HOST: &str = "185.83.154.172";
const PORT: u16 = 64982;
const PIN: [u8; 32] = [
	0x4a, 0x71, 0xfa, 0x52, 0x78, 0x89, 0x1c, 0xa3, 0x0d, 0xdd, 0x22, 0xb3, 0x6c, 0x13, 0xbc, 0x30,
	0x53, 0xe9, 0x82, 0x25, 0x3b, 0xae, 0xf3, 0xd3, 0x4b, 0x41, 0xc8, 0xb2, 0x37, 0x1c, 0x7a, 0x30,
];
const REST: Duration = Duration::from_secs(60);

static LINK: OnceLock<tokio::sync::Mutex<Option<Connection>>> = OnceLock::new();
static RESTING: Mutex<Option<Instant>> = Mutex::new(None);

pub struct Answer
{
	pub status: StatusCode,
	pub headers: HeaderMap,
	pub stream: RecvStream,
}



#[derive(Debug)]
struct Pinned(WebPkiSupportedAlgorithms);

impl ServerCertVerifier for Pinned
{
	fn verify_server_cert(&self, end: &CertificateDer, _: &[CertificateDer], _: &ServerName, _: &[u8], _: UnixTime) -> Result<ServerCertVerified, rustls::Error>
	{
		if digest(&SHA256, end.as_ref()).as_ref() == PIN {
			Ok(ServerCertVerified::assertion())
		} else {
			Err(rustls::Error::General("This is not the Octane relay".into()))
		}
	}

	fn verify_tls12_signature(&self, message: &[u8], cert: &CertificateDer, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error>
	{
		verify_tls12_signature(message, cert, dss, &self.0)
	}

	fn verify_tls13_signature(&self, message: &[u8], cert: &CertificateDer, dss: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error>
	{
		verify_tls13_signature(message, cert, dss, &self.0)
	}

	fn supported_verify_schemes(&self) -> Vec<SignatureScheme>
	{
		self.0.supported_schemes()
	}
}



struct Stream(RecvStream);

impl Payload for Stream
{
	type Data = Bytes;
	type Error = io::Error;

	fn poll_frame(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Option<Result<Frame<Bytes>, io::Error>>>
	{
		let mut buffer = [0u8; 16384];
		let mut read = ReadBuf::new(&mut buffer);
		match Pin::new(&mut self.0).poll_read(context, &mut read) {
			Poll::Pending => Poll::Pending,
			Poll::Ready(Err(error)) => Poll::Ready(Some(Err(error))),
			Poll::Ready(Ok(())) if read.filled().is_empty() => Poll::Ready(None),
			Poll::Ready(Ok(())) => Poll::Ready(Some(Ok(Frame::data(Bytes::copy_from_slice(read.filled()))))),
		}
	}
}



fn tls() -> Result<rustls::ClientConfig>
{
	let provider = Arc::new(rustls::crypto::ring::default_provider());
	let algorithms = provider.signature_verification_algorithms;
	let mut config = rustls::ClientConfig::builder_with_provider(provider)
		.with_protocol_versions(&[&rustls::version::TLS13])?
		.dangerous()
		.with_custom_certificate_verifier(Arc::new(Pinned(algorithms)))
		.with_no_client_auth();
	config.alpn_protocols = vec![b"h3".to_vec()];
	Ok(config)
}



pub async fn session(host: &str, path: &str) -> Option<Connection>
{
	let config = ClientConfig::builder()
		.with_bind_default()
		.with_custom_tls(tls().ok()?)
		.keep_alive_interval(Some(Duration::from_secs(3)))
		.max_idle_timeout(Some(Duration::from_secs(30)))
		.ok()?
		.build();
	let endpoint = Endpoint::client(config).ok()?;
	let url = format!("https://{host}:{PORT}/{path}");
	tokio::time::timeout(Duration::from_secs(5), endpoint.connect(url)).await.ok()?.ok()
}



async fn link(fresh: bool) -> Option<Connection>
{
	let mut held = LINK.get_or_init(Default::default).lock().await;
	if fresh {
		*held = None;
	}
	if let Some(connection) = held.as_ref() {
		return Some(connection.clone());
	}
	if RESTING.lock().unwrap().is_some_and(|since| since.elapsed() < REST) {
		return None;
	}
	let connection = session(HOST, "http").await;
	*RESTING.lock().unwrap() = connection.is_none().then(Instant::now);
	held.clone_from(&connection);
	connection
}



pub async fn open() -> Option<(SendStream, RecvStream)>
{
	if let Some(connection) = link(false).await {
		if let Ok(opening) = connection.open_bi().await {
			if let Ok(streams) = opening.await {
				return Some(streams);
			}
		}
	}
	link(true).await?.open_bi().await.ok()?.await.ok()
}



pub async fn ask((mut send, mut recv): (SendStream, RecvStream), method: &str, url: &str, headers: &HeaderMap, body: &[u8]) -> Result<Answer>
{
	let pairs: Vec<Value> = headers.iter().map(|(name, value)| json!([name.as_str(), String::from_utf8_lossy(value.as_bytes())])).collect();
	let head = serde_json::to_vec(&json!({ "m": method, "u": url, "h": pairs }))?;
	send.write_all(&(head.len() as u32).to_be_bytes()).await?;
	send.write_all(&head).await?;
	send.write_all(body).await?;
	AsyncWriteExt::shutdown(&mut send).await?;

	let mut size = [0u8; 4];
	recv.read_exact(&mut size).await?;
	let size = u32::from_be_bytes(size) as usize;
	if size > 1 << 16 {
		bail!("The relay answer is too big");
	}
	let mut head = vec![0u8; size];
	recv.read_exact(&mut head).await?;
	let head: Value = serde_json::from_slice(&head)?;

	let status = StatusCode::from_u16(head["s"].as_u64().context("The relay answer has no status")? as u16)?;
	let mut headers = HeaderMap::new();
	for pair in head["h"].as_array().into_iter().flatten() {
		let (Some(name), Some(value)) = (pair[0].as_str(), pair[1].as_str()) else { continue };
		let (Ok(name), Ok(value)) = (HeaderName::from_bytes(name.as_bytes()), HeaderValue::from_str(value)) else { continue };
		headers.append(name, value);
	}
	Ok(Answer { status, headers, stream: recv })
}



pub fn response(answer: Answer) -> Response<Body>
{
	let mut response = Response::new(Body::wrap(Stream(answer.stream)));
	*response.status_mut() = answer.status;
	*response.headers_mut() = answer.headers;
	response
}



pub async fn get(url: &str, headers: &HeaderMap) -> Result<(Connection, Answer)>
{
	let connection = session(HOST, "http").await.context("The Octane relay is unreachable")?;
	let streams = connection.open_bi().await?.await?;
	let answer = ask(streams, "GET", url, headers, &[]).await?;
	Ok((connection, answer))
}
