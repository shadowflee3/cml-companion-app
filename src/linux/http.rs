//! The very small web server behind the app's window on Linux (window.rs). It listens on 127.0.0.1 only.

use std::future::Future;
use std::time::Duration;

use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinSet;
use tokio::time::timeout;

/// Most connections at a time. A browser opens up to six for one screen.
const MAX_CONNECTIONS: usize = 16;
/// Largest request, in bytes.
const MAX_REQUEST: usize = 16 * 1024;
/// How long a request may take to arrive, and how long the page may take to accept a reading.
const PATIENCE: Duration = Duration::from_secs(5);

/// The first byte of a browser that wants to talk https.
const START_OF_HTTPS: u8 = 0x16;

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

/// Why there is no request to answer.
#[derive(Debug, PartialEq)]
pub enum NoRequest {
    /// The browser opened a connection and didn't use it.
    Nothing,
    Https,
    /// Cut short, too big or not HTTP.
    Unreadable,
}

pub struct Request {
    pub method: String,
    /// Without what follows a question mark.
    pub path: String,
    headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    /// Waits for a request.
    pub async fn arrive(socket: &mut TcpStream) -> Result<Self, NoRequest> {
        let mut data = Vec::new();
        let request = timeout(PATIENCE, Self::read(socket, &mut data)).await.ok().flatten();
        request.ok_or(match data.first() {
            None => NoRequest::Nothing,
            Some(&START_OF_HTTPS) => NoRequest::Https,
            Some(_) => NoRequest::Unreadable,
        })
    }

    /// Reads one HTTP request. None when it is not one, or too big. `data` keeps what came.
    async fn read(socket: &mut TcpStream, data: &mut Vec<u8>) -> Option<Self> {
        let mut part = [0u8; 4096];
        let end = loop {
            if let Some(end) = data.windows(4).position(|bytes| bytes == b"\r\n\r\n") {
                break end;
            }
            let n = socket.read(&mut part).await.ok().filter(|n| *n > 0)?;
            data.extend_from_slice(&part[..n]);
            if data.len() > MAX_REQUEST || data[0] == START_OF_HTTPS {
                return None;
            }
        };
        let head = std::str::from_utf8(&data[..end]).ok()?;
        let mut lines = head.split("\r\n");
        let mut first = lines.next()?.split(' ');
        let (method, target) = (first.next()?.to_owned(), first.next()?);
        let path = target.split('?').next()?.to_owned();
        let headers: Vec<_> = lines
            .filter_map(|line| line.split_once(':'))
            .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_owned()))
            .collect();
        let mut request = Request { method, path, headers, body: data.split_off(end + 4) };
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

pub async fn send(
    socket: &mut TcpStream,
    status: &str,
    kind: &str,
    more: &str,
    body: impl AsRef<[u8]>,
) -> std::io::Result<()> {
    let body = body.as_ref();
    let more = format!("content-length: {}\r\n{more}", body.len());
    write(socket, &[head(status, kind, &more).as_bytes(), body].concat()).await
}

pub async fn send_json(socket: &mut TcpStream, status: &str, body: &Value) -> std::io::Result<()> {
    send(socket, status, "application/json", "", body.to_string()).await
}
