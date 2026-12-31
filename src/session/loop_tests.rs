//! The whole loop against a scripted game and a stand-in for the site.

use std::collections::HashSet;
use std::sync::Mutex;

use sc_telemetry_mock::{AfterFrames, MockServer};
use tokio::task::JoinHandle;

use super::*;
use crate::here::Here;
use crate::test_site::{Request, TestSite};
use crate::{mock, time};

fn sharing(interval_s: u64) -> Value {
    json!({ "uploads_enabled": true, "sharing": true, "share_mode": "always", "upload_interval_s": interval_s })
}

/// A session on a paired PC whose settings were just read, without a game.
fn session(site: &TestSite, control: &Arc<Control>) -> Session {
    let config = Config { site: site.address.clone(), token: Some("t".into()), ..Default::default() };
    let mut session = Session::new(&config, control.clone(), Arc::new(|_| {}));
    session.apply(Settings::from_json(&sharing(300)));
    session.on_arrival(Arrival { frame: Some(in_flight()), pauses: control.pauses() });
    session.queue.clear();
    session
}

/// A frame of the scripted flight with the player in a ship.
fn in_flight() -> TelemetryStreamResponse {
    mock::frames("TestPilot", 1_798_000_000_000).swap_remove(10)
}

fn numbered_events(count: usize) -> Vec<Value> {
    (0..count).map(|i| json!({ "id": i.to_string(), "kind": "spawn" })).collect()
}

/// Answers uploads with this status until `trouble_over` is set.
async fn site_in_trouble(status: &'static str, trouble_over: &Arc<AtomicBool>) -> TestSite {
    let over = trouble_over.clone();
    TestSite::serve(Duration::ZERO, move |request: &Request| {
        let body = if request.path.ends_with("/config") { sharing(300) } else { json!({ "stored": 1 }) };
        let status = if over.load(Ordering::SeqCst) { "200 OK" } else { status };
        (status.to_owned(), body.to_string().into_bytes())
    })
    .await
}

#[tokio::test]
async fn nothing_is_sent_on_old_settings() {
    let trouble_over = Arc::new(AtomicBool::new(false));
    let site = site_in_trouble("500 Internal Server Error", &trouble_over).await;
    let mut session = session(&site, &Arc::default());
    let too_old = Instant::now().checked_sub(SETTINGS_GOOD_FOR).unwrap();
    session.settings_read = too_old;
    session.on_arrival(Arrival { frame: None, pauses: 0 });
    assert!(session.tracker.wants_early_upload());
    assert!(session.next_upload > Instant::now() + EARLY_DELAY, "the site is not asked again and again");
    session.on_arrival(Arrival { frame: Some(in_flight()), pauses: 0 });
    session.on_upload_time().await;
    assert!(site.uploads().is_empty());
    session.finish().await;
    assert!(site.uploads().is_empty(), "not even when the app stops");

    trouble_over.store(true, Ordering::SeqCst);
    session.on_upload_time().await;
    assert_eq!(site.uploads().len(), 1, "the settings were read again first");
}

#[tokio::test]
async fn events_wait_while_the_site_has_a_problem() {
    let trouble_over = Arc::new(AtomicBool::new(false));
    let site = site_in_trouble("502 Bad Gateway", &trouble_over).await;
    let mut session = session(&site, &Arc::default());
    session.enqueue(numbered_events(450));
    session.on_upload_time().await;
    assert_eq!(session.queue.len(), 450);
    assert!(session.next_upload > Instant::now() + MIN_UPLOAD_GAP, "no hurry while the site has a problem");

    trouble_over.store(true, Ordering::SeqCst);
    for left in [250, 50, 0] {
        session.on_upload_time().await;
        assert_eq!(session.queue.len(), left);
    }
    assert_eq!(events(&site.uploads()[1..]), numbered_events(450));
}

#[tokio::test]
async fn events_that_the_site_can_never_handle_are_dropped() {
    let site = site_in_trouble("500 Internal Server Error", &Arc::default()).await;
    let mut session = session(&site, &Arc::default());
    session.enqueue(numbered_events(1));
    session.upload().await;
    session.upload().await;
    assert_eq!(session.queue.len(), 1);
    session.failing_since = Instant::now().checked_sub(GIVE_UP_AFTER);
    session.upload().await;
    assert!(session.queue.is_empty());
}

#[tokio::test]
async fn a_short_pause_during_an_upload_counts() {
    let site = TestSite::start_slow(sharing(300), Duration::from_secs(1)).await;
    let control = Arc::<Control>::default();
    let mut session = session(&site, &control);
    let before = control.pauses();
    tokio::join!(session.on_upload_time(), async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        control.set_paused(true);
        control.set_paused(false);
    });
    session.enqueue(numbered_events(1));
    session.on_arrival(Arrival { frame: Some(in_flight()), pauses: before });
    assert!(session.queue.is_empty(), "nothing from before the pause is left");
    assert_eq!(session.tracker.snapshot(), None);
}

#[tokio::test]
async fn frames_during_a_pause_are_not_kept() {
    let (senders, receivers) = stream::channels();
    let control = Arc::<Control>::default();
    let mut frames = keep_frames(receivers.frames, control.clone());
    control.set_paused(true);
    senders.frames.send_replace(Some(in_flight()));
    let waited = tokio::time::timeout(Duration::from_millis(300), frames.recv()).await;
    assert!(waited.is_err(), "a frame came through");
    control.set_paused(false);
    senders.frames.send_replace(None);
    let arrival = frames.recv().await.unwrap();
    assert!(arrival.frame.is_none());
    assert_eq!(arrival.pauses, 1);
}

#[tokio::test]
async fn switching_the_kill_feed_off_drops_waiting_kills() {
    let site = TestSite::start(sharing(300)).await;
    let mut session = session(&site, &Arc::default());
    session.enqueue(vec![json!({ "kind": "kill_log" }), json!({ "kind": "dead" })]);
    session.apply(Settings::from_json(&sharing(300)));
    assert_eq!(session.queue, [json!({ "kind": "dead" })]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn uploads_stop_when_the_game_closes() {
    let site = TestSite::start(sharing(5)).await;
    let control = Arc::<Control>::default();
    let mut frames = mock::frames("TestPilot", time::now_ms());
    frames.truncate(11);
    let game = MockServer::builder()
        .frames(frames)
        .interval(Duration::from_millis(100))
        .after_frames(AfterFrames::EndStream)
        .passphrase(mock::PASSPHRASE)
        .start()
        .await;
    let task = start_with(&site, &control, false, &game, Arc::new(|_| {}));
    tokio::time::sleep(Duration::from_millis(600)).await;
    // The frames that are left still arrive. Then the game is gone.
    drop(game);
    tokio::time::sleep(Duration::from_millis(4500)).await;
    let uploads = site.uploads();
    let last = uploads.last().expect("nothing was uploaded");
    assert_eq!(last["events"].as_array().unwrap().last().unwrap()["kind"], "session_end");
    assert_eq!(last["snapshot"], Value::Null);
    tokio::time::sleep(Duration::from_secs(6)).await;
    assert_eq!(site.uploads().len(), uploads.len(), "kept uploading without a game");
    control.stop();
    assert_eq!(end_of(task).await, End::Stopped);
}

/// Starts the loop on a paired PC, with the scripted flight. With `mock` it ends by itself once the flight is over.
async fn start(site: &TestSite, control: &Arc<Control>, mock: bool, out: Sink) -> (JoinHandle<End>, MockServer) {
    let game = mock::start("TestPilot").await;
    (start_with(site, control, mock, &game, out), game)
}

fn start_with(site: &TestSite, control: &Arc<Control>, mock: bool, game: &MockServer, out: Sink) -> JoinHandle<End> {
    let config = Config { site: site.address.clone(), token: Some("t".into()), ..Default::default() };
    let passphrase = Passphrase::parse(mock::PASSPHRASE).unwrap();
    let game = Game { address: game.addr().to_string(), passphrase, mock };
    tokio::spawn(run(config, game, control.clone(), out))
}

async fn end_of(task: JoinHandle<End>) -> End {
    tokio::time::timeout(Duration::from_secs(60), task).await.expect("the loop did not end").unwrap()
}

fn events(uploads: &[Value]) -> Vec<Value> {
    uploads.iter().flat_map(|u| u["events"].as_array().unwrap().clone()).collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pause_resume_and_stop() {
    let site = TestSite::start(sharing(5)).await;
    let control = Arc::new(Control::new(true, Arc::default()));
    let said = Arc::new(Mutex::new(String::new()));
    let log = said.clone();
    let out: Sink = Arc::new(move |note| {
        if let Note::Say(line) = note {
            *log.lock().unwrap() += &(line + "\n");
        }
    });
    let (task, _game) = start(&site, &control, false, out).await;

    tokio::time::sleep(Duration::from_secs(6)).await;
    assert!(site.uploads().is_empty(), "uploaded while paused");
    control.set_paused(false);
    tokio::time::sleep(Duration::from_millis(6500)).await;
    let after_resume = site.uploads().len();
    assert!(after_resume >= 1, "nothing uploaded after resume");
    control.set_paused(true);
    tokio::time::sleep(Duration::from_millis(5500)).await;
    control.stop();
    assert_eq!(end_of(task).await, End::Stopped);

    let uploads = site.uploads();
    assert_eq!(uploads.len(), after_resume, "uploaded while paused, or when stopped while paused");
    // The flight spawns 1.5 seconds in, while sharing was still paused. That must never arrive.
    assert!(!events(&uploads).iter().any(|e| e["kind"] == "spawn"));
    let said = said.lock().unwrap();
    for word in ["paused", "resumed", "Stopped."] {
        assert!(said.contains(word), "{said}");
    }
}

/// With an upload every 300 seconds, the uploads during the flight are the early ones after important changes.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn important_changes_are_sent_soon() {
    let site = TestSite::start(sharing(300)).await;
    let (task, _game) = start(&site, &Arc::new(Control::new(false, Arc::default())), true, Arc::new(|_| {})).await;
    assert_eq!(end_of(task).await, End::TestFlightDone);

    let uploads = site.uploads();
    assert!(uploads.len() >= 6, "expected early uploads, got {}", uploads.len());
    let events = events(&uploads);
    for kind in ["spawn", "enter_seat", "ship_change", "leave_seat", "downed", "dead", "respawn"] {
        assert!(events.iter().any(|e| e["kind"] == kind), "missing {kind}");
    }
    assert!(uploads.iter().all(|u| u["snapshot"]["state"] != "unknown"));
    let ids: HashSet<&str> = events.iter().map(|e| e["id"].as_str().unwrap()).collect();
    assert_eq!(ids.len(), events.len(), "an event was sent twice");
}

/// A slow site: what happens in the game during an upload is still sent.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nothing_is_missed_during_a_slow_upload() {
    let site = TestSite::start_slow(sharing(5), Duration::from_secs(4)).await;
    let (task, _game) = start(&site, &Arc::new(Control::new(false, Arc::default())), true, Arc::new(|_| {})).await;
    assert_eq!(end_of(task).await, End::TestFlightDone);
    let events = events(&site.uploads());
    for kind in ["spawn", "enter_seat", "quantum_start", "quantum_end", "leave_seat", "downed", "dead", "respawn"] {
        assert_eq!(events.iter().filter(|e| e["kind"] == kind).count(), 1, "{kind}");
    }
}

/// The whole flight with sharing off, with no op live, or with uploads off: the site must not receive a single
/// upload, not even one that it would throw away.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn nothing_is_sent_unless_sharing_is_on() {
    let mut flights = Vec::new();
    for (key, value) in [("sharing", json!(false)), ("share_mode", json!("ops")), ("uploads_enabled", json!(false))] {
        let mut settings = sharing(5);
        settings[key] = value;
        flights.push(tokio::spawn(async move {
            let site = TestSite::start(settings).await;
            let (task, _game) =
                start(&site, &Arc::new(Control::new(false, Arc::default())), true, Arc::new(|_| {})).await;
            assert_eq!(end_of(task).await, End::TestFlightDone);
            assert!(site.uploads().is_empty(), "uploaded with {key} off");
            assert!(!site.requests().is_empty(), "the settings were never read");
        }));
    }
    for flight in flights {
        flight.await.unwrap();
    }
}

/// Once for each danger, and only on the member's own game server.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn tells_about_a_danger_on_the_own_game_server_once() {
    let own = Here { server: Some("pub_use1b_mock_042".into()), ..Default::default() }.server_key();
    let mut settings = sharing(300);
    settings["dangers"] = json!([
        { "id": "1", "what": "Pirates", "place": "Yela", "to": null, "by": "Tarn", "server": own },
        { "id": "2", "what": "Pirates", "place": "Daymar", "to": null, "by": "Orla", "server": "other" },
    ]);
    let site = TestSite::start(settings).await;
    let config = Config { site: site.address.clone(), token: Some("t".into()), ..Default::default() };
    let control = Arc::<Control>::default();
    let told = Arc::new(Mutex::new(Vec::new()));
    let kept = told.clone();
    let out: Sink = Arc::new(move |note| {
        if let Note::Danger(danger) = note {
            kept.lock().unwrap().push(danger.about());
        }
    });
    let mut session = Session::new(&config, control.clone(), out);
    session.read_settings().await;
    assert!(told.lock().unwrap().is_empty(), "not in the game");
    let (senders, receivers) = stream::channels();
    senders.frames.send_replace(Some(in_flight()));
    control.stage.enter(Live {
        frames: receivers.frames,
        status: receivers.status,
        channel: receivers.channel,
        actions: receivers.actions,
        contract: receivers.contract,
    });
    session.read_settings().await;
    session.read_settings().await;
    assert_eq!(*told.lock().unwrap(), ["Yela. Tarn reported it."]);
}

/// The party goes to the site only while the site asks for it, not while paused, and only when it changed.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_party_is_sent_only_when_the_site_asks() {
    let folder = crate::test_folder("party-session");
    let t = "<2026-12-31T02:28:23.034Z>";
    let joined = |name: &str, number: u64| {
        format!(
            "{t} [Notice] <SHUDEvent_OnNotification> Added notification \"New Member Joined\r\n{t} {name} has joined the party.: \" [3]\r\n\
             {t} [Notice] <CPartyMarkerComponent RWES> Streamed in party marker id 1. TrackedEntityId: {number} [x]\r\n"
        )
    };
    std::fs::write(folder.join("Game.log"), joined("Made-Up_1", 300_000_000_001)).unwrap();
    // The answer to the settings changes during the test. Sharing telemetry is off: the check doesn't depend on it.
    let asks = Arc::new(AtomicBool::new(false));
    let site_asks = asks.clone();
    let site = TestSite::serve(Duration::ZERO, move |request| {
        let settings =
            json!({ "uploads_enabled": true, "sharing": false, "check_party": site_asks.load(Ordering::SeqCst) });
        let body = if request.path.ends_with("/config") { settings } else { json!({ "ok": true }) };
        ("200 OK".to_owned(), body.to_string().into_bytes())
    })
    .await;
    let parties = || -> Vec<Value> {
        site.requests()
            .into_iter()
            .filter(|r| r.path == "/api/companion/party")
            .map(|r| r.body["people"].clone())
            .collect()
    };
    let control = Arc::<Control>::default();
    let mut session = session(&site, &control);
    session.game_folder = folder.to_str().map(str::to_owned);

    session.read_settings().await;
    session.check_party().await;
    assert!(parties().is_empty(), "the site didn't ask");
    asks.store(true, Ordering::SeqCst);
    session.read_settings().await;
    control.set_paused(true);
    session.check_party().await;
    assert!(parties().is_empty(), "paused");
    control.set_paused(false);
    session.check_party().await;
    session.check_party().await;
    let one = json!([{ "id": "300000000001", "name": "Made-Up_1" }]);
    assert_eq!(parties(), std::slice::from_ref(&one), "once, because nothing changed");
    let two = joined("Made-Up_1", 300_000_000_001) + &joined("Made-Up_2", 300_000_000_002);
    std::fs::write(folder.join("Game.log"), two).unwrap();
    session.check_party().await;
    assert_eq!(parties().len(), 2);
    assert_eq!(parties()[1][1], json!({ "id": "300000000002", "name": "Made-Up_2" }));
    asks.store(false, Ordering::SeqCst);
    session.read_settings().await;
    session.check_party().await;
    assert_eq!(parties().len(), 2, "the op is over");
    assert!(!site.requests().iter().any(|r| r.path == "/api/companion/ingest"));
    std::fs::remove_dir_all(&folder).unwrap();
}

#[tokio::test]
async fn a_lead_hears_once_about_each_warning() {
    let mut settings = sharing(300);
    settings["warnings"] =
        json!([{ "id": "1id", "title": "Griefer in the party: Made-Up_1", "text": "Rammed the Polaris" }]);
    let site = TestSite::start(settings).await;
    let config = Config { site: site.address.clone(), token: Some("t".into()), ..Default::default() };
    let told = Arc::new(Mutex::new(Vec::new()));
    let kept = told.clone();
    let out: Sink = Arc::new(move |note| {
        if let Note::Warning(warning) = note {
            kept.lock().unwrap().push(format!("{}. {}", warning.title, warning.text));
        }
    });
    let mut session = Session::new(&config, Arc::default(), out);
    session.read_settings().await;
    session.read_settings().await;
    assert_eq!(*told.lock().unwrap(), ["Griefer in the party: Made-Up_1. Rammed the Polaris"]);
}
