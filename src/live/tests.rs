//! Readings in real time, from the game stand-in of CIG's SDK to a stand-in for CML.tools.

use std::sync::atomic::Ordering;
use std::time::Instant as Clock;

use sc_telemetry_client::Passphrase;
use sc_telemetry_mock::MockServer;
use sc_telemetry_proto::v1::{FrameHeader, TelemetryStreamResponse};
use tokio::task::JoinHandle;

use super::patch::patch;
use super::*;
use crate::config::Config;
use crate::session::{self, End, Game, GAME_ADDRESS};
use crate::test_site::{wait_until, Line, TestSite};
use crate::{mock, time};

/// What the site answers when the app asks for the member's settings.
fn settings(change: Value) -> Value {
    let mut settings = json!({
        "uploads_enabled": true, "sharing": true, "share_mode": "always", "upload_interval_s": 300,
        "share_location": true, "share_vitals": true, "share_crime_stat": true,
    });
    patch(&mut settings, &change);
    settings
}

struct Flight {
    site: TestSite,
    control: Arc<Control>,
    task: JoinHandle<End>,
    _game: MockServer,
}

/// A member who sits in a ship and shares: a new frame every 50 ms, as in the game.
async fn flight(site: TestSite) -> Flight {
    let seated = mock::frames("TestPilot", 0).swap_remove(14);
    let start = time::now_ms();
    let frames = (0..600).map(|i: i64| {
        let header = FrameHeader { sequence: i as u64 + 1, game_time_unix_ms: start + i * 50 };
        TelemetryStreamResponse { header: Some(header), ..seated.clone() }
    });
    let game = MockServer::builder()
        .frames(frames)
        .interval(Duration::from_millis(50))
        .passphrase(mock::PASSPHRASE)
        .start()
        .await;
    let control = Arc::<Control>::default();
    let config = Config { site: site.address.clone(), token: Some("t".into()), ..Default::default() };
    let link = Game {
        address: game.addr().to_string(),
        passphrase: Passphrase::parse(mock::PASSPHRASE).unwrap(),
        mock: false,
    };
    assert_ne!(link.address, GAME_ADDRESS);
    let task = tokio::spawn(session::run(config, link, control.clone(), Arc::new(|_| {})));
    Flight { site, control, task, _game: game }
}

impl Flight {
    async fn watch(&self, every_ms: u64) {
        self.site.live.say(json!({ "watch": true, "every": every_ms })).await;
    }

    /// The readings of this long a time.
    async fn readings_in(&self, wait: Duration) -> Vec<Line> {
        let before = self.site.live.lines().len();
        tokio::time::sleep(wait).await;
        self.site.live.lines().split_off(before)
    }
}

/// Puts the readings together, as the site does. Gives the last one.
fn whole(lines: &[Line]) -> Value {
    let mut reading = Value::Null;
    for line in lines {
        let line: Value = serde_json::from_str(&line.text).unwrap();
        if line["all"].is_object() {
            assert_eq!(line["player_name"], "TestPilot");
            reading = line["all"].clone();
        } else {
            assert!(reading.is_object(), "a change without a reading before it");
            patch(&mut reading, &line["changed"]);
        }
    }
    reading
}

fn longest_gap(lines: &[Line]) -> Duration {
    lines.windows(2).map(|pair| pair[1].at - pair[0].at).max().unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sends_twenty_a_second_while_the_member_looks() {
    let flight = flight(TestSite::start(settings(json!({}))).await).await;
    wait_until("it is connected", || flight.site.live.is_open()).await;
    assert!(flight.readings_in(Duration::from_millis(600)).await.is_empty(), "nobody looks yet");

    flight.watch(50).await;
    wait_until("a reading comes", || !flight.site.live.lines().is_empty()).await;
    let count = flight.readings_in(Duration::from_secs(5)).await.len();
    assert!((95..=105).contains(&count), "{count} in 5 seconds");
    let lines = flight.site.live.lines();
    assert!(longest_gap(&lines) < Duration::from_millis(250), "{:?}", longest_gap(&lines));
    assert_eq!(flight.site.live.requests.load(Ordering::SeqCst), 1, "all of them in one request");
    assert!(lines.iter().all(|line| line.ticket == "live t1"));
    let is_whole = |line: &&Line| line.text.contains(r#""all":"#);
    assert_eq!(lines.iter().filter(is_whole).count(), 1);
    let change = lines.last().unwrap().text.len();
    assert!(change < 400, "only what changed: {change}");

    let reading = whole(&lines);
    assert_eq!(reading["ship_class"], "DRAK_Cutlass_Black");
    assert_eq!(reading["extra"]["crime_stat"], 2);
    assert!(!reading.to_string().contains("uec_balance"));

    // Others get five a second.
    flight.watch(200).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let count = flight.readings_in(Duration::from_secs(4)).await.len();
    assert!((18..=22).contains(&count), "{count} in 4 seconds");

    flight.site.live.say(json!({ "watch": false })).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(flight.readings_in(Duration::from_secs(1)).await.is_empty(), "nobody looks any more");
    flight.watch(50).await;
    let lines = flight.readings_in(Duration::from_secs(1)).await;
    assert!(lines[0].text.contains(r#""all":"#), "the site has forgotten the last one");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pause_stops_it_at_once() {
    let flight = flight(TestSite::start(settings(json!({}))).await).await;
    flight.watch(50).await;
    wait_until("a reading comes", || !flight.site.live.lines().is_empty()).await;
    flight.control.set_paused(true);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(flight.readings_in(Duration::from_secs(2)).await.is_empty());
    assert!(!flight.site.live.is_open(), "the connection is closed as well");
    flight.control.set_paused(false);
    flight.watch(50).await;
    wait_until("it goes on", || flight.site.live.lines().last().unwrap().ticket == "live t2").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn there_is_no_connection_unless_sharing_is_on() {
    let mut flights = Vec::new();
    for change in [json!({ "sharing": false }), json!({ "share_mode": "ops" }), json!({ "uploads_enabled": false })] {
        flights.push(flight(TestSite::start(settings(change)).await).await);
    }
    tokio::time::sleep(Duration::from_secs(3)).await;
    for flight in flights {
        assert_eq!(flight.site.live.opened.load(Ordering::SeqCst), 0);
        assert!(!flight.site.requests().is_empty(), "the settings were never read");
    }
}

/// The site says at once when the member changes what they share, and the next reading is without it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn follows_what_the_member_shares() {
    let shared = Arc::new(Mutex::new(settings(json!({}))));
    let now = shared.clone();
    let site = TestSite::serve(Duration::ZERO, move |request| {
        let body = if request.path.ends_with("/config") { now.lock().unwrap().clone() } else { json!({}) };
        ("200 OK".into(), body.to_string().into())
    });
    let flight = flight(site.await).await;
    flight.watch(50).await;
    wait_until("a reading comes", || flight.site.live.lines().len() > 5).await;
    let before = whole(&flight.site.live.lines());
    assert!(before["location"].is_string() && before["health"].is_number());

    *shared.lock().unwrap() =
        settings(json!({ "share_location": false, "share_vitals": false, "share_crime_stat": false }));
    flight.site.live.say(json!({ "settings": true })).await;
    tokio::time::sleep(Duration::from_millis(700)).await;
    let after = whole(&flight.site.live.lines());
    let text = after.to_string();
    for private in ["Orison", "Tressler", "vitals", "crime_stat"] {
        assert!(!text.contains(private), "{private}: {text}");
    }
    assert!(after["health"].is_null());
    assert_eq!(after["ship_class"], "DRAK_Cutlass_Black");
}

/// A virus scanner that keeps the long request until it ends: then each reading has a request of its own.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn goes_on_when_long_requests_are_held_back() {
    let site = TestSite::start(settings(json!({}))).await;
    site.live.holds_back.store(true, Ordering::SeqCst);
    let flight = flight(site).await;
    flight.watch(50).await;
    wait_until("readings come one by one", || flight.site.live.lines().len() > 2).await;
    let count = flight.readings_in(Duration::from_secs(3)).await.len();
    assert!((12..=17).contains(&count), "{count} in 3 seconds");
    assert_eq!(whole(&flight.site.live.lines())["ship_class"], "DRAK_Cutlass_Black");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn comes_back_after_a_restart_of_the_site() {
    let flight = flight(TestSite::start(settings(json!({}))).await).await;
    flight.watch(50).await;
    wait_until("a reading comes", || !flight.site.live.lines().is_empty()).await;
    let started = Clock::now();
    flight.site.live.say(json!({ "bye": true })).await;
    wait_until("it is back", || flight.site.live.opened.load(Ordering::SeqCst) == 2).await;
    assert!(started.elapsed() < Duration::from_secs(4), "{:?}", started.elapsed());
    flight.control.stop();
    assert_eq!(flight.task.await.unwrap(), End::Stopped);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!flight.site.live.is_open(), "gone with the session");
}
