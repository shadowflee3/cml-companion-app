//! A stand-in for the game and for CML.tools on this PC, to measure what the app costs. See
//! scripts/measure-on-windows.ps1.
//!
//!   cargo run --release --example stand_in
//!
//! The game sends a new frame every 50 ms, as Star Citizen does. In each frame every field has a value and every list has
//! four entries, which is more than the real game sends at any one time. The site takes every upload. For a PC with the token
//! `watched` it acts as if the member had their own readings open, so the app sends them in real time.
//! With `--game-only` there is no site, to try the app against a real one.
//! It listens on the game's usual port (2942) and, for the site, on 38124.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage, Kind, MapKey, MessageDescriptor, ReflectMessage, Value};
use sc_telemetry_mock::MockServer;
use sc_telemetry_proto::v1::{FrameHeader, GameState, TelemetryStreamResponse};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const GAME: &str = "127.0.0.1:2942";
const SITE: &str = "127.0.0.1:38124";
/// Six minutes at 20 frames a second. After that the last frame is repeated.
const FRAMES: u64 = 6 * 60 * 20;
const LIST_LENGTH: usize = 4;
/// What the site answers when the app asks what it may send. Everything is on, except for a PC with the token `off`.
const ALL_ON: &str = r#"{"uploads_enabled":true,"sharing":true,"share_mode":"always","upload_interval_s":5,
    "share_location":true,"share_vitals":true,"share_crime_stat":true,"import_kills":true,"import_blueprints":true}"#;
const OFF: &str = r#"{"uploads_enabled":true,"sharing":false}"#;

static UPLOADS: AtomicUsize = AtomicUsize::new(0);
static BYTES: AtomicUsize = AtomicUsize::new(0);
/// Readings in real time.
static LIVE: AtomicUsize = AtomicUsize::new(0);

#[tokio::main]
async fn main() {
    let frames: Vec<_> = (0..FRAMES).map(full_frame).collect();
    println!("One frame is {} bytes.", frames[0].encoded_len());
    let game = MockServer::builder().interval(Duration::from_millis(50)).frames(frames).start().await;
    let game_door = TcpListener::bind(GAME).await.expect("no game is running");
    let is_game_only = std::env::args().any(|word| word == "--game-only");
    let site = TcpListener::bind(if is_game_only { "127.0.0.1:0" } else { SITE }).await.expect("the port is free");
    println!("Ready.");
    loop {
        tokio::select! {
            Ok((mut app, _)) = game_door.accept() => {
                let address = game.addr();
                tokio::spawn(async move {
                    let mut game = TcpStream::connect(address).await?;
                    tokio::io::copy_bidirectional(&mut app, &mut game).await
                });
            }
            Ok((app, _)) = site.accept() => {
                tokio::spawn(answer(app));
            }
            _ = tokio::signal::ctrl_c() => return,
        }
    }
}

/// A frame of a flight that goes on and on: the numbers change a little, the ship, seat and place stay the same.
fn full_frame(number: u64) -> TelemetryStreamResponse {
    let schema: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/telemetry.desc"));
    thread_local!(static SCHEMA: std::cell::OnceCell<MessageDescriptor> = const { std::cell::OnceCell::new() });
    let schema = SCHEMA.with(|cell| {
        let load = || {
            let pool = DescriptorPool::decode(schema).expect("build.rs made this file");
            pool.get_message_by_name("sc.game.telemetry.v1.TelemetryStreamResponse").expect("it is in the SDK")
        };
        cell.get_or_init(load).clone()
    });
    let filled = filled(schema, number);
    let mut frame = TelemetryStreamResponse::decode(filled.encode_to_vec().as_slice()).expect("same schema");
    frame.header =
        Some(FrameHeader { sequence: number + 1, game_time_unix_ms: 1_798_000_000_000 + number as i64 * 50 });
    frame.events = None;
    if let Some(game) = &mut frame.game {
        game.state = GameState::InGame.into();
    }
    frame
}

fn filled(schema: MessageDescriptor, number: u64) -> DynamicMessage {
    let mut message = DynamicMessage::new(schema.clone());
    for field in schema.fields() {
        let one = |kind: Kind| match kind {
            Kind::Message(inner) => Value::Message(filled(inner, number)),
            Kind::Enum(kinds) => Value::EnumNumber(kinds.values().nth(1).map_or(0, |kind| kind.number())),
            Kind::String => Value::String(format!("a {}", field.name())),
            Kind::Bytes => Value::Bytes(vec![1; 16].into()),
            Kind::Bool => Value::Bool(true),
            Kind::Double => Value::F64(0.9 + (number % 97) as f64 / 1000.0),
            Kind::Float => Value::F32(0.9 + (number % 97) as f32 / 1000.0),
            Kind::Int32 | Kind::Sint32 | Kind::Sfixed32 => Value::I32((number % 1000) as i32),
            Kind::Int64 | Kind::Sint64 | Kind::Sfixed64 => Value::I64(number as i64),
            Kind::Uint32 | Kind::Fixed32 => Value::U32((number % 1000) as u32),
            Kind::Uint64 | Kind::Fixed64 => Value::U64(number),
        };
        let value = if field.is_map() {
            let Kind::Message(entry) = field.kind() else { continue };
            let value = one(entry.map_entry_value_field().kind());
            let key = match entry.map_entry_key_field().kind() {
                Kind::String => MapKey::String("a key".into()),
                _ => continue,
            };
            Value::Map([(key, value)].into())
        } else if field.is_list() {
            Value::List(vec![one(field.kind()); LIST_LENGTH])
        } else {
            one(field.kind())
        };
        message.set_field(&field, value);
    }
    debug_assert!(message.descriptor() == schema);
    message
}

/// Answers the app's requests on one connection until the app closes it.
async fn answer(mut app: TcpStream) -> Option<()> {
    let mut data = Vec::new();
    loop {
        let (head, length) = next_request(&mut app, &mut data).await?;
        if head.starts_with("post /api/companion/live ") {
            return say_who_looks(&mut app, head.contains("bearer watched")).await;
        }
        if head.starts_with("put /api/companion/live ") {
            count_lines(&mut app, &mut data).await?;
            app.write_all(b"HTTP/1.1 204 No Content\r\n\r\n").await.ok()?;
            continue;
        }
        let body = match head.split_whitespace().nth(1)? {
            "/api/companion/config" if head.contains("bearer off") => OFF,
            "/api/companion/config" => ALL_ON,
            "/api/companion/blueprints" => r#"{"import_blueprints":true,"names":[]}"#,
            "/api/companion/ingest" => {
                let uploads = UPLOADS.fetch_add(1, Ordering::Relaxed) + 1;
                let bytes = BYTES.fetch_add(length, Ordering::Relaxed) + length;
                println!("Uploads: {uploads}, {bytes} bytes.");
                r#"{"stored":0,"snapshot":true}"#
            }
            _ => "{}",
        };
        let answer = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
            body.len()
        );
        app.write_all(answer.as_bytes()).await.ok()?;
    }
}

/// The answer that goes on: whether somebody looks, and how many readings came.
async fn say_who_looks(app: &mut TcpStream, is_watched: bool) -> Option<()> {
    let before = LIVE.load(Ordering::Relaxed);
    let start = format!("{{\"ticket\":\"t\",\"lines\":true}}\n{{\"watch\":{is_watched},\"every\":50}}\n");
    app.write_all(format!("HTTP/1.1 200 OK\r\nconnection: close\r\n\r\n{start}").as_bytes()).await.ok()?;
    loop {
        tokio::select! {
            () = tokio::time::sleep(Duration::from_secs(1)) => {}
            _ = app.read_u8() => return None,
        }
        let all = LIVE.load(Ordering::Relaxed);
        if is_watched {
            println!("Live: {all}.");
        }
        app.write_all(format!("{{\"got\":{}}}\n", all - before).as_bytes()).await.ok()?;
    }
}

/// Counts the readings of one long request until it ends. Each reading is a line, and the app sends each line as a chunk of
/// its own: its length, the line and an empty line.
async fn count_lines(app: &mut TcpStream, data: &mut Vec<u8>) -> Option<()> {
    const END: &[u8] = b"\r\n0\r\n\r\n";
    let mut ends = 0;
    loop {
        let before = ends / 3;
        ends += data.iter().filter(|byte| **byte == b'\n').count();
        LIVE.fetch_add(ends / 3 - before, Ordering::Relaxed);
        if data.ends_with(END) {
            data.clear();
            return Some(());
        }
        // The end can come in two parts.
        let mut rest = data.split_off(data.len().saturating_sub(END.len() - 1));
        ends -= rest.iter().filter(|byte| **byte == b'\n').count();
        if app.read_buf(&mut rest).await.ok()? == 0 {
            return None;
        }
        *data = rest;
    }
}

/// The head of the next request, in lower case, and the length of its body.
async fn next_request(app: &mut TcpStream, data: &mut Vec<u8>) -> Option<(String, usize)> {
    loop {
        if let Some(end) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&data[..end]).to_ascii_lowercase();
            let length = head.lines().find_map(|l| l.strip_prefix("content-length:")?.trim().parse().ok()).unwrap_or(0);
            if data.len() >= end + 4 + length {
                data.drain(..end + 4 + length);
                return Some((head, length));
            }
        }
        if app.read_buf(data).await.ok()? == 0 {
            return None;
        }
    }
}
