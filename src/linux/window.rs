//! The app's window on Linux: a page in the member's browser, served by the app itself on 127.0.0.1. It asks for the
//! passphrase, shows the pairing code and has the same choices as the tray menu, for desktops without a tray.
//!
//! What keeps others out:
//! - The address holds a key that works once, for two minutes. The page trades it for the key that all other requests
//!   need. So the address is of no use to someone who finds it later, for example in the history of the browser.
//! - Only the newest window works.
//! - Requests from other websites are refused, see `Request::is_ours`.
//! - The passphrase only goes from the page to the app. The page never gets it back.

use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::AsyncReadExt;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::watch;
use tokio::time::Instant;
use zeroize::{Zeroize, Zeroizing};

use super::http::{self, Request};
use super::{desk, Event, Origin};
use crate::desktop::menu::Action;
use crate::edge::new_key;

const PAGE: &str = include_str!("window.html");
const SCRIPT: &str = include_str!("window.js");
/// The page may only load this app's script and talk to this app. No other page may show it in a frame.
const POLICY: &str = "content-security-policy: default-src 'none'; script-src 'self'; style-src 'unsafe-inline'; \
    connect-src 'self'; img-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'\r\n";
/// A browser that isn't running yet can take a while.
const ADDRESS_WORKS_FOR: Duration = Duration::from_secs(120);

pub struct Window {
    port: u16,
    inside: Arc<Inside>,
    task: tokio::task::JoinHandle<()>,
}

struct Inside {
    events: UnboundedSender<Event>,
    keys: Mutex<Keys>,
    /// What the page shows, as JSON.
    view: watch::Sender<String>,
}

#[derive(Default)]
struct Keys {
    /// The key in the newest address, until it is used, and when it was made.
    first: Option<(String, Instant)>,
    /// The key of the window that is open.
    current: Option<String>,
}

impl Window {
    /// Starts to serve the page, at a free port. It is new after each start of the app.
    pub async fn serve(events: UnboundedSender<Event>) -> std::io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let port = listener.local_addr()?.port();
        let inside = Arc::new(Inside { events, keys: Mutex::default(), view: watch::Sender::default() });
        let for_requests = inside.clone();
        let task = tokio::spawn(http::accept_all(listener, move |socket| answer(socket, port, for_requests.clone())));
        Ok(Window { port, inside, task })
    }

    /// Opens the page in the browser. The window that was open before stops working.
    pub fn open(&self, token: Option<String>) {
        let address = self.new_address();
        if !desk::open_page(&address, token) {
            eprintln!("Open this address in a browser on this PC, within two minutes: {address}");
        }
    }

    fn new_address(&self) -> String {
        let key = new_key();
        let address = format!("http://127.0.0.1:{}/#{key}", self.port);
        self.inside.keys().first = Some((key, Instant::now()));
        address
    }

    /// The page is open in a browser.
    pub fn is_open(&self) -> bool {
        self.inside.view.receiver_count() > 0
    }

    pub fn show(&self, view: &Value) {
        let view = view.to_string() + "\n";
        self.inside.view.send_if_modified(|shown| {
            let changed = *shown != view;
            *shown = view;
            changed
        });
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Inside {
    fn keys(&self) -> std::sync::MutexGuard<'_, Keys> {
        self.keys.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Trades the key from the address for a lasting one. The old window doesn't work from then on.
    fn trade(&self, request: &Request) -> Option<String> {
        let mut keys = self.keys();
        keys.first.take_if(|(key, made)| request.has_key(key) && made.elapsed() < ADDRESS_WORKS_FOR)?;
        let key = new_key();
        keys.current = Some(key.clone());
        Some(key)
    }

    fn is_open_with(&self, request: &Request) -> bool {
        self.keys().current.as_ref().is_some_and(|key| request.has_key(key))
    }

    /// What the member did in the window.
    fn event(request: &mut Request) -> Option<Event> {
        match request.path.as_str() {
            "/do" => {
                let action: Action = serde_json::from_slice(&request.body).ok()?;
                Some(Event::Do(action, Origin::Window))
            }
            "/passphrase" => {
                let text = std::str::from_utf8(&request.body).ok().map(|text| Zeroizing::new(text.to_owned()));
                request.body.zeroize();
                text.map(Event::Passphrase)
            }
            "/yes" => Some(Event::Answer(true)),
            "/no" => Some(Event::Answer(false)),
            _ => None,
        }
    }
}

async fn answer(mut socket: TcpStream, port: u16, inside: Arc<Inside>) -> std::io::Result<()> {
    let Ok(mut request) = Request::arrive(&mut socket).await else {
        return Ok(());
    };
    if !request.is_for_this_pc(port) {
        return http::send(&mut socket, "403 Forbidden", "text/plain", "", "Not here.").await;
    }
    match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/") => return http::send(&mut socket, "200 OK", "text/html; charset=utf-8", POLICY, PAGE).await,
        ("GET", "/window.js") => {
            return http::send(&mut socket, "200 OK", "text/javascript; charset=utf-8", "", SCRIPT).await;
        }
        ("GET", "/icon.svg") => {
            return http::send(&mut socket, "200 OK", "image/svg+xml", "", include_str!("icon.svg")).await;
        }
        ("POST", "/key") if request.is_ours(port) => {
            if let Some(key) = inside.trade(&request) {
                return http::send_json(&mut socket, "200 OK", &json!({ "key": key })).await;
            }
        }
        _ if !request.is_ours(port) || !inside.is_open_with(&request) => {}
        ("GET", "/view") => {
            let result = stream(&mut socket, &inside, &request).await;
            // An update may have waited for the member to close the page.
            let _ = inside.events.send(Event::Changed);
            return result;
        }
        ("POST", _) => {
            let Some(event) = Inside::event(&mut request) else {
                return http::send_json(&mut socket, "400 Bad Request", &json!({})).await;
            };
            // The app is closing when nobody listens any more.
            let _ = inside.events.send(event);
            return http::send_json(&mut socket, "200 OK", &json!({})).await;
        }
        _ => return http::send(&mut socket, "404 Not Found", "text/plain", "", "Not here.").await,
    }
    http::send_json(&mut socket, "401 Unauthorized", &json!({})).await
}

/// Sends what the page shows, one line of JSON each time it changes, until the page goes away or a newer one is open.
async fn stream(socket: &mut TcpStream, inside: &Inside, request: &Request) -> std::io::Result<()> {
    let mut view = inside.view.subscribe();
    http::start_stream(socket).await?;
    loop {
        let line = view.borrow_and_update().clone();
        http::write(socket, line.as_bytes()).await?;
        let goes_on = tokio::select! {
            changed = view.changed() => changed.is_ok() && inside.is_open_with(request),
            // The page sends nothing more, so this only ends when it closes the connection.
            _ = socket.read_u8() => false,
        };
        if !goes_on {
            return Ok(());
        }
    }
}

#[cfg(test)]
mod tests {
    use tokio::io::AsyncWriteExt;
    use tokio::sync::mpsc;

    use super::*;

    /// Sends this to the window, and gives the start of the answer.
    async fn ask(port: u16, request: &str) -> String {
        let mut socket = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await.unwrap();
        // The app may hang up in the middle of one that is too big.
        let _ = socket.write_all(request.as_bytes()).await;
        let mut answer = Vec::new();
        let _ = tokio::time::timeout(Duration::from_secs(2), socket.read_to_end(&mut answer)).await;
        String::from_utf8(answer).unwrap()
    }

    #[tokio::test]
    async fn only_the_page_of_this_app_gets_in() {
        let (events, mut heard) = mpsc::unbounded_channel();
        let window = Window::serve(events).await.unwrap();
        let port = window.port;
        let own = format!("Host: 127.0.0.1:{port}\r\n");
        assert!(ask(port, &format!("GET / HTTP/1.1\r\n{own}\r\n")).await.contains("frame-ancestors 'none'"));
        // A website can point its own name at this PC.
        let strange = ask(port, &format!("GET / HTTP/1.1\r\nHost: evil.example:{port}\r\n\r\n")).await;
        assert!(strange.starts_with("HTTP/1.1 403"), "{strange}");

        let address = window.new_address();
        let first = address.split_once('#').unwrap().1;
        let trade = |more: &str| format!("POST /key HTTP/1.1\r\n{own}x-cml-key: {first}\r\n{more}\r\n");
        for more in ["Origin: https://evil.example\r\n", "Origin: null\r\n", "Sec-Fetch-Site: cross-site\r\n"] {
            assert!(ask(port, &trade(more)).await.starts_with("HTTP/1.1 401"), "{more}");
        }
        let answer =
            ask(port, &trade(&format!("Origin: http://127.0.0.1:{port}\r\nSec-Fetch-Site: same-origin\r\n"))).await;
        let key = answer.split(r#""key":""#).nth(1).expect(&answer).split('"').next().unwrap();
        assert!(ask(port, &trade("")).await.starts_with("HTTP/1.1 401"), "it works once");

        let press = |key: &str| format!("POST /yes HTTP/1.1\r\n{own}x-cml-key: {key}\r\n\r\n");
        assert!(ask(port, &press(first)).await.starts_with("HTTP/1.1 401"));
        assert!(heard.try_recv().is_err(), "none of these did anything");
        assert!(ask(port, &press(key)).await.starts_with("HTTP/1.1 200"));
        assert!(matches!(heard.try_recv(), Ok(Event::Answer(true))));

        let long = "x".repeat(20_000);
        for request in [format!("POST /yes HTTP/1.1\r\ncontent-length: 20000\r\n{own}\r\n{long}"), long.clone()] {
            assert_eq!(ask(port, &request).await, "", "too big");
        }
    }
}
