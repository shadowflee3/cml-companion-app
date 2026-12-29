//! A tiny stand-in for CML.tools on this PC, for the tests. It records every request.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::broadcast;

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
    #[cfg_attr(not(feature = "mock"), expect(dead_code))]
    pub live: Arc<Lasting>,
    #[cfg_attr(not(feature = "mock"), expect(dead_code))]
    pub edge: Arc<Lasting>,
}

/// One of the two connections that go on: what the site says there, and what the app sends for it.
pub struct Lasting {
    says: broadcast::Sender<String>,
    lines: Mutex<Vec<Line>>,
    /// Long requests are held back until they end, as some virus scanners do.
    pub holds_back: AtomicBool,
    /// The site says no: the app gets the usual answer.
    pub refuses: AtomicBool,
    pub opened: AtomicUsize,
    /// How many requests brought lines.
    pub requests: AtomicUsize,
}

#[derive(Clone, Debug)]
#[cfg_attr(not(feature = "mock"), expect(dead_code))]
pub struct Line {
    pub ticket: String,
    pub text: String,
    pub at: std::time::Instant,
}

impl Default for Lasting {
    fn default() -> Self {
        Lasting {
            says: broadcast::Sender::new(100),
            lines: Mutex::default(),
            holds_back: AtomicBool::default(),
            refuses: AtomicBool::default(),
            opened: AtomicUsize::default(),
            requests: AtomicUsize::default(),
        }
    }
}

#[cfg_attr(not(feature = "mock"), expect(dead_code))]
impl Lasting {
    /// Says this to the app, once it is there.
    pub async fn say(&self, line: Value) {
        wait_until("the app is there", || self.says.receiver_count() > 0).await;
        self.says.send(line.to_string()).unwrap();
    }

    pub fn is_open(&self) -> bool {
        self.says.receiver_count() > 0
    }

    pub fn lines(&self) -> Vec<Line> {
        self.lines.lock().unwrap().clone()
    }
}

#[cfg_attr(not(feature = "mock"), expect(dead_code))]
pub async fn wait_until(what: &str, is_so: impl Fn() -> bool) {
    for _ in 0..1000 {
        if is_so() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("never: {what}");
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
        let (live, edge) = (Arc::<Lasting>::default(), Arc::<Lasting>::default());
        let ways = [("/api/companion/live", live.clone()), ("/api/companion/edge", edge.clone())];
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let (answer, record, ways) = (answer.clone(), record.clone(), ways.clone());
                tokio::spawn(async move {
                    let mut data = Vec::new();
                    let Some(head) = read_head(&mut socket, &mut data).await else {
                        return;
                    };
                    let way = ways.into_iter().find(|(path, _)| head.contains(&format!(" {path} ")));
                    if let Some((_, way)) = way.as_ref().filter(|_| head.starts_with("put ")) {
                        let _ = take_lines(&mut socket, &head, data, way).await;
                        return;
                    }
                    let Some(request) = read_request(&mut socket, &head, data).await else {
                        return;
                    };
                    let (status, body) = answer(&request);
                    if request.path == INGEST {
                        tokio::time::sleep(upload_time).await;
                    }
                    record.lock().unwrap().push(request);
                    if let Some((_, way)) = way.filter(|(_, way)| !way.refuses.load(Ordering::SeqCst)) {
                        let _ = talk(&mut socket, &way).await;
                        return;
                    }
                    let head =
                        format!("HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len());
                    let _ = socket.write_all(&[head.as_bytes(), &body].concat()).await;
                });
            }
        });
        TestSite { address, requests, live, edge }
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

/// Reads up to the end of the head of a request. Gives it in lower case, and leaves what came after it in `data`.
async fn read_head(socket: &mut TcpStream, data: &mut Vec<u8>) -> Option<String> {
    loop {
        if let Some(end) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = data.drain(..end + 4).collect::<Vec<u8>>();
            return Some(String::from_utf8_lossy(&head).to_ascii_lowercase());
        }
        if socket.read_buf(data).await.ok()? == 0 {
            return None;
        }
    }
}

fn header<'a>(head: &'a str, name: &str) -> &'a str {
    head.lines().find_map(|line| line.strip_prefix(name)).unwrap_or("").trim()
}

/// Reads the rest of a request with a content-length body.
async fn read_request(socket: &mut TcpStream, head: &str, mut data: Vec<u8>) -> Option<Request> {
    let length: usize = header(head, "content-length:").parse().unwrap_or(0);
    while data.len() < length {
        if socket.read_buf(&mut data).await.ok()? == 0 {
            return None;
        }
    }
    let path = head.split_whitespace().nth(1)?.to_owned();
    let body = serde_json::from_slice(&data).unwrap_or_default();
    Some(Request { path, authorization: header(head, "authorization:").to_owned(), body })
}

/// The answer that goes on, until the app leaves.
async fn talk(socket: &mut TcpStream, way: &Lasting) -> std::io::Result<()> {
    let mut says = way.says.subscribe();
    let ticket = json!({ "ticket": format!("t{}", way.opened.fetch_add(1, Ordering::SeqCst) + 1), "lines": true });
    socket.write_all(format!("HTTP/1.1 200 OK\r\nconnection: close\r\n\r\n{ticket}\n").as_bytes()).await?;
    loop {
        let line = tokio::select! {
            Ok(line) = says.recv() => line,
            _ = socket.read_u8() => return Ok(()),
        };
        if line == r#"{"bye":true}"# {
            return Ok(());
        }
        // Cut in two, because that can happen on the way.
        let (one, two) = line.split_at(line.len() / 2);
        socket.write_all(one.as_bytes()).await?;
        socket.flush().await?;
        tokio::time::sleep(Duration::from_millis(5)).await;
        socket.write_all(format!("{two}\n\n").as_bytes()).await?;
    }
}

/// Takes lines, in one piece or in chunks, and says how many came.
async fn take_lines(socket: &mut TcpStream, head: &str, mut data: Vec<u8>, way: &Lasting) -> std::io::Result<()> {
    way.requests.fetch_add(1, Ordering::SeqCst);
    let ticket = header(head, "authorization:").to_owned();
    let is_chunked = header(head, "transfer-encoding:") == "chunked";
    let length: usize = header(head, "content-length:").parse().unwrap_or(0);
    let holds_back = is_chunked && way.holds_back.load(Ordering::SeqCst);
    let mut text = Vec::new();
    loop {
        let mut is_done = !is_chunked && data.len() >= length;
        if is_done {
            text.append(&mut data);
            text.push(b'\n');
        }
        while let Some(end) = data.windows(2).position(|w| w == b"\r\n").filter(|_| is_chunked) {
            let size = usize::from_str_radix(std::str::from_utf8(&data[..end]).unwrap(), 16).unwrap();
            if data.len() < end + 2 + size + 2 {
                break;
            }
            text.extend(&data[end + 2..end + 2 + size]);
            data.drain(..end + 2 + size + 2);
            is_done |= size == 0;
        }
        while let Some(end) = text.iter().position(|b| *b == b'\n').filter(|_| !holds_back) {
            let line = String::from_utf8(text.drain(..=end).collect()).unwrap().trim().to_owned();
            if !line.is_empty() {
                let mut lines = way.lines.lock().unwrap();
                lines.push(Line { ticket: ticket.clone(), text: line, at: std::time::Instant::now() });
                let _ = way.says.send(json!({ "got": lines.len() }).to_string());
            }
        }
        if is_done {
            return socket.write_all(b"HTTP/1.1 204 No Content\r\nconnection: close\r\n\r\n").await;
        }
        if socket.read_buf(&mut data).await? == 0 {
            return Ok(());
        }
    }
}
