use std::net::*;
use std::sync::Arc;
use std::thread;

use anyhow::Result;
use http_body_util::{BodyExt, Empty};
use hyper::body::{Bytes, Incoming};
use hyper::header::*;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{upgrade, Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use reqwest::{redirect, Body, Client};
use tokio::io::copy_bidirectional;
use tokio::net::TcpStream;
use tokio::runtime;
use tokio_rustls::TlsAcceptor;

use crate::{certificate, relay, session, veil};

const TELEMETRY: [&str; 4] = ["client-telemetry.", "ecsv2.", "ephemeralcounters.", "tracing."];



pub fn start(pem: &str) -> Result<u16>
{
	let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
	listener.set_nonblocking(true)?;
	let port = listener.local_addr()?.port();
	let tls = TlsAcceptor::from(Arc::new(certificate::server(pem)?));
	let http = Client::builder().redirect(redirect::Policy::none()).build()?;

	let runtime = runtime::Builder::new_current_thread().enable_all().build()?;
	thread::spawn(move || runtime.block_on(listen(listener, tls, http)));
	Ok(port)
}



async fn listen(listener: TcpListener, tls: TlsAcceptor, http: Client) -> Result<()>
{
	let listener = tokio::net::TcpListener::from_std(listener)?;
	loop {
		let Ok((client, _)) = listener.accept().await else { continue };
		let (tls, http) = (tls.clone(), http.clone());
		let serve = service_fn(move |request| connect(tls.clone(), http.clone(), request));
		tokio::spawn(http1::Builder::new().serve_connection(TokioIo::new(client), serve).with_upgrades());
	}
}



async fn connect(tls: TlsAcceptor, http: Client, request: Request<Incoming>) -> Result<Response<Empty<Bytes>>>
{
	let mut answer = Response::new(Empty::new());
	if request.method() == Method::CONNECT {
		tokio::spawn(tunnel(tls, http, request));
	} else {
		*answer.status_mut() = StatusCode::METHOD_NOT_ALLOWED;
	}
	Ok(answer)
}



async fn tunnel(tls: TlsAcceptor, http: Client, request: Request<Incoming>) -> Result<()>
{
	let target = request.uri().to_string();
	let host = target.split(':').next().unwrap().to_string();
	let mut client = TokioIo::new(upgrade::on(request).await?);

	let ours = host == "roblox.com" || host.ends_with(".roblox.com") || host == "tr.rbxcdn.com";
	if !ours {
		copy_bidirectional(&mut client, &mut TcpStream::connect(target).await?).await?;
		return Ok(());
	}

	let octane = host.replace("tr.rbxcdn.com", "tc.octane.wtf").replace("roblox.com", "octane.wtf");
	let client = TokioIo::new(tls.accept(client).await?);
	let serve = service_fn(move |request| forward(http.clone(), octane.clone(), request));
	http1::Builder::new().serve_connection(client, serve).await?;
	Ok(())
}



async fn forward(http: Client, host: String, request: Request<Incoming>) -> Result<Response<Body>>
{
	if TELEMETRY.iter().any(|name| host.starts_with(name)) {
		return Ok(Response::new("{}".into()));
	}

	let (mut head, body) = request.into_parts();
	let path = head.uri.path_and_query().map_or("/", |path| path.as_str()).to_string();
	let url = format!("https://{host}{path}");
	clean(&mut head.headers);
	session::attach(&mut head.headers)?;
	head.headers.insert("x-octane-app", HeaderValue::from_static("pc"));
	let rewrite = veil::enabled() && joining(&host, &path);
	if rewrite {
		head.headers.remove(ACCEPT_ENCODING);
	}

	let body = body.collect().await?.to_bytes();
	let streams = if veil::enabled() { relay::open().await } else { None };
	let mut answer = match streams {
		Some(streams) => relay::response(relay::ask(streams, head.method.as_str(), &url, &head.headers, &body).await?),
		None => Response::from(http.request(head.method, url).headers(head.headers).body(body).send().await?),
	};
	if rewrite {
		return rewritten(&host, answer).await;
	}
	clean(answer.headers_mut());
	session::keep(answer.headers_mut())?;
	Ok(answer)
}



fn joining(host: &str, path: &str) -> bool
{
	let path = path.to_ascii_lowercase();
	(host.starts_with("gamejoin.") && path.starts_with("/v1/join-")) || path.starts_with("/game/join.ashx")
}



fn veiled(script: &mut serde_json::Value) -> Result<()>
{
	let (Some(address), Some(port)) = (script["MachineAddress"].as_str(), script["ServerPort"].as_u64()) else { return Ok(()) };
	let local = veil::start(address, port as u16)?;
	veil::turn(address);
	script["MachineAddress"] = "127.0.0.1".into();
	script["ServerPort"] = local.into();
	if script.get("ServerConnections").is_some() {
		script["ServerConnections"] = serde_json::json!([{ "Address": "127.0.0.1", "Port": local }]);
	}
	Ok(())
}



async fn rewritten(host: &str, response: Response<Body>) -> Result<Response<Body>>
{
	let (parts, body) = response.into_parts();
	let (status, mut headers) = (parts.status, parts.headers);
	let bytes = body.collect().await?.to_bytes();
	let text = String::from_utf8_lossy(&bytes).into_owned();
	let start = text.find('{').unwrap_or(0);
	let mut body = bytes.to_vec();
	if let Ok(mut value) = serde_json::from_str::<serde_json::Value>(&text[start..]) {
		if host.starts_with("gamejoin.") {
			if let Some(url) = value["joinScriptUrl"].as_str() {
				value["joinScriptUrl"] = url.replace("://www.octane.wtf/", "://www.roblox.com/").replace("://octane.wtf/", "://roblox.com/").into();
			}
			if value["joinScript"].is_object() {
				veiled(&mut value["joinScript"])?;
			}
		} else {
			veiled(&mut value)?;
		}
		body = format!("{}{}", &text[..start], value).into_bytes();
	}
	for name in [CONTENT_LENGTH, CONTENT_ENCODING] {
		headers.remove(name);
	}
	clean(&mut headers);
	session::keep(&mut headers)?;
	let mut answer = Response::new(Body::from(body));
	*answer.status_mut() = status;
	*answer.headers_mut() = headers;
	Ok(answer)
}



fn clean(headers: &mut HeaderMap)
{
	for name in [CONNECTION, HOST, TE, TRANSFER_ENCODING, UPGRADE] {
		headers.remove(name);
	}
}
