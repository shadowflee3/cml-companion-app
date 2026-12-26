//! The very small web server behind the Edge screen. It listens on 127.0.0.1 and knows five addresses. On Linux, the app's
//! window uses the same parts (linux/window.rs).

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinSet;
use tokio::time::timeout;

use super::{next_reading, Desk, Reading, Stage, View};
use crate::config::Config;

const PAGE: &str = include_str!("page.html");
const SCRIPT: &str = include_str!("page.js");

/// Most connections at a time. One screen needs two.
const MAX_CONNECTIONS: usize = 16;
/// Largest request, in bytes.
const MAX_REQUEST: usize = 16 * 1024;
/// How long a request may take to arrive, and how long the page may take to accept a reading.
const PATIENCE: Duration = Duration::from_secs(5);

/// Serves the Edge screen until this is dropped. That also closes every connection.
pub async fn serve(listener: TcpListener, stage: Arc<Stage>, key: String, config: Config) {
    let port = listener.local_addr().map_or(super::PORT, |address| address.port());
    let desk = Arc::new(Desk { stage, view: View::new(&config, port), key, port });
    accept_all(listener, move |socket| answer(socket, desk.clone())).await;
}

/// Answers every connection until this is dropped.
pub async fn accept_all<F>(listener: TcpListener, answer: impl Fn(TcpStream) -> F)
where
    F: Future<Output = std::io::Result<()>> + Send + 'static,
{
    let mut open = JoinSet::new();
    loop {
        while open.try_join_next().is_some() {}
        if open.len() >= MAX_CONNECTIONS {
            open.join_next().await;
        }
        let Ok((socket, _)) = listener.accept().await else {
            // For example too many open files. Don't spin.
            tokio::time::sleep(Duration::from_secs(1)).await;
            continue;
        };
        // An error means that the page closed the connection. There is nobody to tell.
        open.spawn(answer(socket));
    }
}

pub struct Request {
    pub method: String,
    pub path: String,
    query: String,
    headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    /// Waits for a request. None when none arrives in time.
    pub async fn arrive(socket: &mut TcpStream) -> Option<Self> {
        timeout(PATIENCE, Self::read(socket)).await.ok().flatten()
    }

    /// Reads one HTTP request. None when it is not one, or too big.
    async fn read(socket: &mut TcpStream) -> Option<Self> {
        let mut data = Vec::new();
        let mut part = [0u8; 4096];
        let end = loop {
            if let Some(end) = data.windows(4).position(|bytes| bytes == b"\r\n\r\n") {
                break end;
            }
            let n = socket.read(&mut part).await.ok().filter(|n| *n > 0)?;
            data.extend_from_slice(&part[..n]);
            if data.len() > MAX_REQUEST {
                return None;
            }
        };
        let head = std::str::from_utf8(&data[..end]).ok()?;
        let mut lines = head.split("\r\n");
        let mut first = lines.next()?.split(' ');
        let (method, target) = (first.next()?.to_owned(), first.next()?);
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let headers: Vec<_> = lines
            .filter_map(|line| line.split_once(':'))
            .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_owned()))
            .collect();
        let (path, query) = (path.to_owned(), query.to_owned());
        let mut request = Request { method, path, query, headers, body: data.split_off(end + 4) };
        let length: usize = request.header("content-length").map_or(Some(0), |text| text.parse().ok())?;
        if length > MAX_REQUEST {
            return None;
        }
        while request.body.len() < length {
            let n = socket.read(&mut part).await.ok().filter(|n| *n > 0)?;
            request.body.extend_from_slice(&part[..n]);
        }
        request.body.truncate(length);
        Some(request)
    }

    /// The value of a header. None when it isn't there or is there twice.
    fn header(&self, name: &str) -> Option<&str> {
        let mut values = self.headers.iter().filter(|(n, _)| n == name).map(|(_, value)| value.as_str());
        values.next().filter(|_| values.next().is_none())
    }

    fn has(&self, name: &str) -> bool {
        self.headers.iter().any(|(n, _)| n == name)
    }

    /// Whether the browser asked for this PC by its number. A website can point its own name at 127.0.0.1, and then the
    /// browser takes this page for a part of that website. The name in `Host` gives that away.
    pub fn is_for_this_pc(&self, port: u16) -> bool {
        self.header("host").is_some_and(|host| host == format!("127.0.0.1:{port}"))
    }

    /// Whether the request comes from the page that this app served. Browsers say where a request comes from, and a website
    /// can't change that.
    pub fn is_ours(&self, port: u16) -> bool {
        let origin = !self.has("origin") || self.header("origin") == Some(&format!("http://127.0.0.1:{port}"));
        let place = !self.has("sec-fetch-site") || self.header("sec-fetch-site") == Some("same-origin");
        origin && place
    }

    pub fn has_key(&self, key: &str) -> bool {
        // Hashes, so that the time this takes says nothing about the key.
        self.header("x-cml-key").is_some_and(|given| Sha256::digest(given) == Sha256::digest(key))
    }
}

async fn answer(mut socket: TcpStream, desk: Arc<Desk>) -> std::io::Result<()> {
    let Some(request) = Request::arrive(&mut socket).await else {
        return Ok(());
    };
    if !request.is_for_this_pc(desk.port) {
        return send(&mut socket, "403 Forbidden", "text/plain", "", "Not here.").await;
    }
    match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/") => {
            // The page may only load this app's script, talk to this app, and show CML.tools in its frame.
            let policy = format!(
                "content-security-policy: default-src 'none'; script-src 'self'; style-src 'unsafe-inline'; \
                 connect-src 'self'; frame-src {}; base-uri 'none'; form-action 'none'\r\n",
                desk.view.site_address()
            );
            return send(&mut socket, "200 OK", "text/html; charset=utf-8", &policy, PAGE).await;
        }
        ("GET", "/edge.js") => {
            return send(&mut socket, "200 OK", "text/javascript; charset=utf-8", "", SCRIPT).await;
        }
        _ => {}
    }
    if !request.is_ours(desk.port) || !request.has_key(&desk.key) {
        let text = "This link doesn't fit any more. Choose Copy Edge screen link in the tray menu, and use that one.";
        return send_json(&mut socket, "401 Unauthorized", &json!({ "message": text, "status": "wrong_key" })).await;
    }
    match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/site") => {
            let refused = request.query.strip_prefix("refused=").filter(|end| !end.is_empty());
            let body = match desk.view.url(refused).await {
                Ok(url) => json!({ "url": url }),
                Err(message) => json!({ "message": message }),
            };
            send_json(&mut socket, "200 OK", &body).await
        }
        ("GET", "/live") => stream(&mut socket, &desk.stage).await,
        ("POST", "/press") => {
            let body: Value = serde_json::from_slice(&request.body).unwrap_or_default();
            let action = body["action"].as_str().unwrap_or_default();
            let hold = body["hold"].as_u64().and_then(|ms| u32::try_from(ms).ok());
            let status = desk.stage.press(action, hold).await;
            send_json(&mut socket, "200 OK", &json!({ "status": status })).await
        }
        _ => send(&mut socket, "404 Not Found", "text/plain", "", "Not here.").await,
    }
}

/// Sends readings, one line of JSON each, until the page goes away.
async fn stream(socket: &mut TcpStream, stage: &Stage) -> std::io::Result<()> {
    start_stream(socket).await?;
    let mut before: Option<Reading> = None;
    let mut reading = stage.reading();
    loop {
        write(socket, reading.line(before.as_ref()).as_bytes()).await?;
        let next = next_reading(stage, &reading).await;
        before = Some(std::mem::replace(&mut reading, next));
    }
}

/// The start of an answer that goes on for as long as the page is open, one line of JSON at a time.
pub async fn start_stream(socket: &mut TcpStream) -> std::io::Result<()> {
    write(socket, head("200 OK", "application/x-ndjson", "").as_bytes()).await
}

pub async fn write(socket: &mut TcpStream, bytes: &[u8]) -> std::io::Result<()> {
    timeout(PATIENCE, socket.write_all(bytes)).await.unwrap_or_else(|_| Err(std::io::ErrorKind::TimedOut.into()))
}

/// `more` holds further header lines, each with its line end.
fn head(status: &str, kind: &str, more: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\ncontent-type: {kind}\r\ncache-control: no-store\r\nx-content-type-options: nosniff\r\n\
         referrer-policy: no-referrer\r\nconnection: close\r\n{more}\r\n"
    )
}

pub async fn send(socket: &mut TcpStream, status: &str, kind: &str, more: &str, body: &str) -> std::io::Result<()> {
    let more = format!("content-length: {}\r\n{more}", body.len());
    write(socket, (head(status, kind, &more) + body).as_bytes()).await
}

pub async fn send_json(socket: &mut TcpStream, status: &str, body: &Value) -> std::io::Result<()> {
    send(socket, status, "application/json", "", &body.to_string()).await
}
