//! The whole loop against a scripted game and a stand-in for the site.

use std::collections::HashSet;
use std::sync::Mutex;

use super::*;
use crate::mock;
use crate::test_site::TestSite;

fn sharing(interval_s: u64) -> Value {
    json!({ "uploads_enabled": true, "sharing": true, "share_mode": "always", "upload_interval_s": interval_s })
}

/// Starts the loop on a paired PC. With `mock` it ends by itself once the scripted flight is over.
async fn start(
    site: &TestSite,
    control: &Arc<Control>,
    mock: bool,
    out: Sink,
) -> (tokio::task::JoinHandle<End>, impl Drop) {
    let server = mock::start("TestPilot").await;
    let config = Config { site: site.address.clone(), token: Some("t".into()), ..Default::default() };
    let game =
        Game { address: server.addr().to_string(), passphrase: Passphrase::parse(mock::PASSPHRASE).unwrap(), mock };
    (tokio::spawn(run(config, game, control.clone(), out)), server)
}

async fn end_of(task: tokio::task::JoinHandle<End>) -> End {
    tokio::time::timeout(Duration::from_secs(60), task).await.expect("the loop did not end").unwrap()
}

fn events(uploads: &[Value]) -> Vec<Value> {
    uploads.iter().flat_map(|u| u["events"].as_array().unwrap().clone()).collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pause_resume_and_stop() {
    let site = TestSite::start(sharing(5)).await;
    let control = Arc::new(Control::new(true));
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
    let (task, _game) = start(&site, &Arc::new(Control::new(false)), true, Arc::new(|_| {})).await;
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
    let (task, _game) = start(&site, &Arc::new(Control::new(false)), true, Arc::new(|_| {})).await;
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
            let (task, _game) = start(&site, &Arc::new(Control::new(false)), true, Arc::new(|_| {})).await;
            assert_eq!(end_of(task).await, End::TestFlightDone);
            assert!(site.uploads().is_empty(), "uploaded with {key} off");
            assert!(!site.requests().is_empty(), "the settings were never read");
        }));
    }
    for flight in flights {
        flight.await.unwrap();
    }
}
