//! A tiny stand-in for CML.tools on this PC, for the tests. It records every request.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const INGEST: &str = "/api/companion/ingest";

#[derive(Clone, Debug)]
pub struct Request {
    pub path: String,
    /// The `authorization` header, in lower case.
    #[cfg_attr(not(feature = "mock"), expect(dead_code))]
    pub authorization: String,
    pub body: Value,
}

pub struct TestSite {
    pub address: String,
    requests: Arc<Mutex<Vec<Request>>>,
}

impl TestSite {
    /// Answers the companion API. `settings` is the answer to `/api/companion/config`.
    pub async fn start(settings: Value) -> Self {
        Self::start_slow(settings, Duration::ZERO).await
    }

    /// Like `start`, but every upload takes this long.
    pub async fn start_slow(settings: Value, upload_time: Duration) -> Self {
        Self::serve(upload_time, move |request| {
            let body = match request.path.as_str() {
                "/api/companion/config" => settings.clone(),
                INGEST => {
                    let events = request.body["events"].as_array().map_or(0, Vec::len);
                    json!({ "stored": events, "snapshot": true })
                }
                _ => json!({}),
            };
            ("200 OK".to_owned(), body.to_string().into_bytes())
        })
        .await
    }

    /// Answers every request with a redirect.
    pub async fn redirecting_to(address: &str) -> Self {
        let status = format!("307 Temporary Redirect\r\nlocation: {address}/api/companion/ingest");
        Self::serve(Duration::ZERO, move |_| (status.clone(), Vec::new())).await
    }

    /// Answers every request with this file.
    pub async fn with_file(file: &'static [u8]) -> Self {
        Self::serve(Duration::ZERO, move |_| ("200 OK".to_owned(), file.to_vec())).await
    }

    /// Answers every request with the status and body that `answer` gives. An upload takes `upload_time`.
    pub async fn serve(
        upload_time: Duration,
        answer: impl Fn(&Request) -> (String, Vec<u8>) + Clone + Send + 'static,
    ) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let record = requests.clone();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let (answer, record) = (answer.clone(), record.clone());
                tokio::spawn(async move {
                    let Some(request) = read_request(&mut socket).await else {
                        return;
                    };
                    let (status, body) = answer(&request);
                    if request.path == INGEST {
                        tokio::time::sleep(upload_time).await;
                    }
                    record.lock().unwrap().push(request);
                    let head =
                        format!("HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len());
                    let _ = socket.write_all(&[head.as_bytes(), &body].concat()).await;
                });
            }
        });
        TestSite { address, requests }
    }

    pub fn requests(&self) -> Vec<Request> {
        self.requests.lock().unwrap().clone()
    }

    /// The bodies of all telemetry uploads so far.
    #[cfg(feature = "mock")]
    pub fn uploads(&self) -> Vec<Value> {
        self.requests().into_iter().filter(|r| r.path == INGEST).map(|r| r.body).collect()
    }
}

/// Reads one HTTP request with a content-length body.
async fn read_request(socket: &mut TcpStream) -> Option<Request> {
    let mut data = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        if let Some(end) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&data[..end]).to_ascii_lowercase();
            let header = |name: &str| head.lines().find_map(|line| line.strip_prefix(name)).unwrap_or("").trim();
            let length: usize = header("content-length:").parse().unwrap_or(0);
            if data.len() >= end + 4 + length {
                let path = head.split_whitespace().nth(1)?.to_owned();
                let body = serde_json::from_slice(&data[end + 4..]).unwrap_or_default();
                return Some(Request { path, authorization: header("authorization:").to_owned(), body });
            }
        }
        let n = socket.read(&mut chunk).await.ok()?;
        if n == 0 {
            return None;
        }
        data.extend_from_slice(&chunk[..n]);
    }
}
