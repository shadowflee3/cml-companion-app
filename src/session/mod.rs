//! The loop that runs while the app is on: it reads the game's telemetry and uploads what the member allows.
//! Used by the `run` command and by the tray app.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use reqwest::StatusCode;
use sc_telemetry_client::{stream, ConnectionStatus, Passphrase};
use sc_telemetry_proto::v1::TelemetryStreamResponse;
use serde_json::{json, Value};
use tokio::sync::mpsc;
use tokio::time::{sleep_until, Instant};

use crate::blueprints::BlueprintWatch;
use crate::config::Config;
use crate::kills::KillWatch;
use crate::settings::Settings;
use crate::site::{Site, SiteError};
use crate::tracker::Tracker;

/// Where the game offers its telemetry.
pub const GAME_ADDRESS: &str = "127.0.0.1:2942";

/// Most events kept while the site can't be reached. Newer ones are dropped.
const MAX_QUEUE: usize = 2000;
/// Most frames kept while an upload is under way.
const MAX_WAITING_FRAMES: usize = 2000;
/// After an important change (seat, ship, downed, death...) an upload follows about this soon. A seat and its ship name
/// can arrive a frame apart; this way they go together.
const EARLY_DELAY: Duration = Duration::from_secs(1);
/// Uploads are never closer together than this.
const MIN_UPLOAD_GAP: Duration = Duration::from_secs(2);
/// The first upload after the start, or after Resume.
const FIRST_UPLOAD: Duration = Duration::from_secs(5);
const READ_SETTINGS_EVERY: Duration = Duration::from_secs(60);
/// While nothing may be sent, look more often, so that sharing starts soon after an op does.
const READ_SETTINGS_WHILE_CLOSED_EVERY: Duration = Duration::from_secs(20);
const READ_BLUEPRINTS_EVERY: Duration = Duration::from_secs(60);
const READ_KILLS_EVERY: Duration = Duration::from_secs(15);
/// How long to look for the game often. The tray usually starts before the game does.
const LOOK_OFTEN_FOR: Duration = Duration::from_secs(120);

/// The link to the game, as the tray shows it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GameLink {
    Waiting,
    Connected,
    Refused,
}

/// What the loop reports to whoever started it. The commands only use `Say`.
#[cfg_attr(not(windows), allow(dead_code))]
pub enum Note {
    /// A line for the member to read.
    Say(String),
    Game(GameLink),
    /// The member's settings were read, or could not be read this time.
    Settings(Result<Settings, SiteError>),
    /// The site accepted an upload.
    Sent,
}

pub type Sink = Arc<dyn Fn(Note) + Send + Sync>;

/// Lets the caller stop or pause the loop.
#[derive(Default)]
pub struct Control {
    stop: AtomicBool,
    paused: AtomicBool,
    changed: tokio::sync::Notify,
}

impl Control {
    pub fn new(paused: bool) -> Self {
        Control { paused: AtomicBool::new(paused), ..Default::default() }
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
        self.changed.notify_one();
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::SeqCst);
        self.changed.notify_one();
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    fn paused(&self) -> bool {
        self.paused.load(Ordering::SeqCst)
    }
}

/// Why the loop ended.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum End {
    /// Stopped by the caller.
    Stopped,
    /// The game refused the passphrase.
    Refused,
    /// The scripted test flight is over.
    TestFlightDone,
    /// The task that reads the game went away.
    Lost,
}

pub struct Game {
    pub address: String,
    pub passphrase: Option<Passphrase>,
    /// The scripted test flight (`run --mock`) instead of the real game.
    pub mock: bool,
}

/// Reads telemetry and uploads until stopped.
pub async fn run(config: Config, game: Game, control: Arc<Control>, out: Sink) -> End {
    let (senders, mut receivers) = stream::channels();
    let dial = stream::Dial {
        addr: game.address,
        passphrase: game.passphrase,
        after_rejection: false,
        fast_until: Some(Instant::now() + LOOK_OFTEN_FOR),
    };
    let reader = stream::spawn(dial, senders);
    let mut frames = keep_every_frame(receivers.frames);
    let mut session = Session::new(&config, control.clone(), out);
    session.out(Note::Game(GameLink::Waiting));
    session.read_settings().await;

    let end = loop {
        tokio::select! {
            frame = frames.recv() => match frame {
                Some(frame) => session.on_frame(&frame),
                None => break End::Lost,
            },
            changed = receivers.status.changed() => {
                if changed.is_err() { break End::Lost; }
                let status = receivers.status.borrow_and_update().clone();
                if session.on_status(status) == GameLink::Refused { break End::Refused; }
            }
            () = sleep_until(session.next_upload) => session.upload().await,
            () = sleep_until(session.next_settings) => session.read_settings().await,
            () = sleep_until(session.next_blueprints), if !game.mock => session.read_blueprints().await,
            () = sleep_until(session.next_kills), if !game.mock => session.read_kills(),
            () = control.changed.notified() => {
                if control.stopped() {
                    session.finish().await;
                    session.say("Stopped.");
                    break End::Stopped;
                }
                session.on_pause_changed();
            }
        }
        if game.mock && session.tracker.mock_done() && session.queue.is_empty() {
            session.finish().await;
            session.say("Test flight finished.");
            break End::TestFlightDone;
        }
    };
    reader.abort();
    end
}

/// The SDK only holds the newest frame. This keeps the others too, because a frame can carry an event (a seat change, a
/// death) that would be missed while an upload is under way.
fn keep_every_frame(mut newest: stream::FrameReceiver) -> mpsc::Receiver<TelemetryStreamResponse> {
    let (sender, receiver) = mpsc::channel(MAX_WAITING_FRAMES);
    tokio::spawn(async move {
        while newest.changed().await.is_ok() {
            let frame = newest.borrow_and_update().clone();
            // Empty while the game isn't connected. When there is no room, the frame is left out.
            if let Some(frame) = frame {
                let _ = sender.try_send(frame);
            }
        }
    });
    receiver
}

struct Session {
    site: Site,
    control: Arc<Control>,
    out: Sink,
    /// None until they were read, and after the site said that this PC isn't paired.
    settings: Option<Settings>,
    tracker: Tracker,
    /// Events that wait for the next upload.
    queue: Vec<Value>,
    blueprints: BlueprintWatch,
    kills: KillWatch,
    was_paused: bool,
    last_upload: Instant,
    next_upload: Instant,
    next_settings: Instant,
    next_blueprints: Instant,
    next_kills: Instant,
    last_status: ConnectionStatus,
    /// The last lines said about the settings and about uploads, so that they aren't repeated every time.
    last_summary: String,
    last_answer: String,
}

impl Session {
    fn new(config: &Config, control: Arc<Control>, out: Sink) -> Self {
        let now = Instant::now();
        let session = Session {
            site: Site::new(config),
            was_paused: control.paused(),
            control,
            out,
            settings: None,
            tracker: Tracker::new(),
            queue: Vec::new(),
            blueprints: BlueprintWatch::new(config),
            kills: KillWatch::new(config.game_folder.as_deref()),
            last_upload: now,
            next_upload: now + FIRST_UPLOAD,
            next_settings: now + READ_SETTINGS_EVERY,
            next_blueprints: now + Duration::from_secs(10),
            next_kills: now + READ_KILLS_EVERY,
            last_status: ConnectionStatus::disconnected(),
            last_summary: String::new(),
            last_answer: String::new(),
        };
        if session.was_paused {
            session.say("Sharing is paused on this PC. Nothing is sent.");
        }
        session
    }

    fn out(&self, note: Note) {
        (self.out)(note);
    }

    fn say(&self, line: impl Into<String>) {
        self.out(Note::Say(line.into()));
    }

    /// The one gate for telemetry and kills. While it is closed they are not queued and not sent.
    fn may_send(&self) -> bool {
        !self.control.paused() && self.settings.as_ref().is_some_and(Settings::may_send)
    }

    fn enqueue(&mut self, events: Vec<Value>) {
        let room = MAX_QUEUE.saturating_sub(self.queue.len());
        self.queue.extend(events.into_iter().take(room));
    }

    fn on_frame(&mut self, frame: &TelemetryStreamResponse) {
        // While paused, frames are read and dropped: nothing is kept for later.
        if self.control.paused() {
            return;
        }
        // With sharing off, the newest state is kept in memory only, so that it is right when sharing starts.
        let events = self.tracker.absorb(frame);
        if self.may_send() {
            self.enqueue(events);
            if self.tracker.wants_early_upload() {
                self.next_upload = early_upload(Instant::now(), self.last_upload, self.next_upload);
            }
        }
    }

    fn on_status(&mut self, status: ConnectionStatus) -> GameLink {
        let link = match &status {
            ConnectionStatus::Connected => GameLink::Connected,
            ConnectionStatus::Unauthenticated => GameLink::Refused,
            _ => GameLink::Waiting,
        };
        if status != self.last_status {
            match &status {
                ConnectionStatus::Connected => self.say("Connected to the game."),
                ConnectionStatus::Disconnected { last_error: Some(e) } => {
                    self.say(format!("Waiting for the game ({e})."))
                }
                _ => {}
            }
            self.out(Note::Game(link));
            self.last_status = status;
        }
        link
    }

    /// Uploads if that is allowed now, and plans the next time.
    async fn upload(&mut self) {
        let interval = self.settings.as_ref().map_or(READ_SETTINGS_EVERY, |s| s.interval);
        self.next_upload = Instant::now() + interval;
        if !self.may_send() {
            return;
        }
        self.last_upload = Instant::now();
        self.tracker.mark_uploaded();
        let Some(body) = self.upload_body() else {
            return;
        };
        let answer = match self.site.send_telemetry(&body).await {
            Ok((status, answer)) => {
                // Whatever the site answered, these events were offered once. They are dropped, not kept.
                self.queue.clear();
                if refused_by_settings(status, &answer) {
                    // Sharing was switched off, or the op is over: read the settings now, not in a minute.
                    self.next_settings = Instant::now();
                } else if status == StatusCode::OK {
                    self.out(Note::Sent);
                }
                describe_answer(status, &answer)
            }
            // Network trouble: the queue stays for the next try.
            Err(e) => format!("Could not reach {} ({e}); will retry.", self.site.address),
        };
        if answer != self.last_answer {
            self.say(answer.clone());
            self.last_answer = answer;
        }
    }

    /// None when there is nothing to send, or when the game hasn't said who the player is yet.
    fn upload_body(&self) -> Option<Value> {
        let snapshot = self.tracker.snapshot();
        if self.queue.is_empty() && snapshot.is_none() {
            return None;
        }
        let player = self.tracker.player_name()?;
        Some(json!({ "player_name": player, "events": self.queue, "snapshot": snapshot }))
    }

    async fn read_settings(&mut self) {
        let result = self.site.settings().await;
        match &result {
            Ok(new) => self.apply(new.clone()),
            Err(SiteError::NotPaired) => {
                self.settings = None;
                self.queue.clear();
            }
            // Any other trouble: keep the settings that were read last.
            Err(SiteError::Other(_)) => {}
        }
        let summary = match &self.settings {
            Some(settings) => settings.summary(),
            None => "Could not read your CML.tools settings yet; will retry.",
        };
        if summary != self.last_summary {
            self.say(summary);
            summary.clone_into(&mut self.last_summary);
        }
        let open = self.settings.as_ref().is_some_and(Settings::may_send);
        self.next_settings = Instant::now() + if open { READ_SETTINGS_EVERY } else { READ_SETTINGS_WHILE_CLOSED_EVERY };
        self.out(Note::Settings(result));
    }

    fn apply(&mut self, new: Settings) {
        let was_open = self.settings.as_ref().is_some_and(Settings::may_send);
        if !new.may_send() {
            self.queue.clear();
        } else if !was_open {
            // Sharing starts now: time, places and deaths from before are not sent.
            self.tracker.sharing_starts();
            self.kills.skip();
        }
        if !new.share_location {
            drop_locations(&mut self.queue);
        }
        self.tracker.set_privacy(new.privacy());
        // A shorter interval (an op just started) counts from the last upload, not from the next one.
        self.next_upload = self.next_upload.min(self.last_upload + new.interval);
        self.settings = Some(new);
    }

    async fn read_blueprints(&mut self) {
        self.next_blueprints = Instant::now() + READ_BLUEPRINTS_EVERY;
        // Blueprint import has its own switch on the site. It doesn't depend on telemetry sharing.
        let on = self.settings.as_ref().is_some_and(|s| s.import_blueprints);
        if on && !self.control.paused() {
            if let Some(line) = self.blueprints.poll(&self.site).await {
                self.say(line);
            }
        }
    }

    fn read_kills(&mut self) {
        self.next_kills = Instant::now() + READ_KILLS_EVERY;
        let settings = self.settings.as_ref().filter(|s| s.import_kills);
        match settings.map(|s| s.share_location) {
            Some(share_location) if self.may_send() => {
                let events = self.kills.poll(share_location);
                self.enqueue(events);
            }
            _ => self.kills.skip(),
        }
    }

    fn on_pause_changed(&mut self) {
        let paused = self.control.paused();
        if paused && !self.was_paused {
            self.queue.clear();
            self.say("Sharing paused on this PC. Nothing is sent until you resume.");
        } else if !paused && self.was_paused {
            // Start afresh: nothing from the paused time is sent later.
            self.tracker = Tracker::new();
            if let Some(s) = &self.settings {
                self.tracker.set_privacy(s.privacy());
            }
            self.blueprints.skip_new_lines();
            self.kills.skip();
            self.next_upload = Instant::now() + FIRST_UPLOAD;
            self.say("Sharing resumed.");
        }
        self.was_paused = paused;
    }

    /// Before the loop ends: count the current seat time, unless nothing may be sent.
    async fn finish(&mut self) {
        if self.may_send() {
            let last = self.tracker.finish();
            self.enqueue(last);
            self.upload().await;
        }
    }
}

/// When to upload after an important change: soon, but not right after the last upload, and never later than planned.
fn early_upload(now: Instant, last: Instant, planned: Instant) -> Instant {
    (now + EARLY_DELAY).max(last + MIN_UPLOAD_GAP).min(planned)
}

/// Takes places out of events that wait to be sent, for a member who just switched location off.
fn drop_locations(queue: &mut Vec<Value>) {
    queue.retain(|event| event["kind"] != "location_change");
    for event in queue {
        if let Some(fields) = event.as_object_mut() {
            fields.remove("location");
        }
    }
}

/// The site refused because of the member's settings, or because no op is live.
fn refused_by_settings(status: StatusCode, answer: &Value) -> bool {
    matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN | StatusCode::SERVICE_UNAVAILABLE)
        || answer["reason"] == "no_live_op"
}

/// The site's answer to an upload, as one line for the member.
fn describe_answer(status: StatusCode, answer: &Value) -> String {
    match status {
        StatusCode::OK if answer["reason"] == "no_live_op" => {
            "No live op right now; sharing is set to ops only.".into()
        }
        StatusCode::OK => {
            let snapshot = if answer["snapshot"] == true { " and a snapshot" } else { "" };
            format!("Uploaded {} event(s){snapshot}.", answer["stored"].as_u64().unwrap_or(0))
        }
        StatusCode::SERVICE_UNAVAILABLE => {
            "Uploads are switched off on the CML.tools server. It refused the last upload.".into()
        }
        StatusCode::UNAUTHORIZED => {
            format!("The site refused the upload: {}.", SiteError::NotPaired)
        }
        _ => match answer["message"].as_str() {
            Some(reason) => format!("CML.tools refused the upload: {reason}"),
            None => format!("CML.tools refused the upload ({status})."),
        },
    }
}

#[cfg(test)]
#[cfg(feature = "mock")]
mod loop_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn important_changes_are_sent_early_but_not_too_often() {
        let now = Instant::now();
        let long_ago = now.checked_sub(Duration::from_secs(30)).unwrap();
        let planned = now + Duration::from_secs(20);
        assert_eq!(early_upload(now, long_ago, planned), now + EARLY_DELAY);
        assert_eq!(early_upload(now, now, planned), now + MIN_UPLOAD_GAP, "just uploaded: wait");
        let soon = now + Duration::from_millis(300);
        assert_eq!(early_upload(now, long_ago, soon), soon, "never later than planned");
    }

    #[test]
    fn places_leave_the_queue_when_location_is_switched_off() {
        let mut queue = vec![
            json!({ "kind": "location_change", "location": "Stanton > Orison" }),
            json!({ "kind": "kill_log", "location": "Zone", "detail": {} }),
            json!({ "kind": "enter_seat", "ship_name": "Cutlass" }),
        ];
        drop_locations(&mut queue);
        assert_eq!(queue.len(), 2);
        assert!(!json!(queue).to_string().contains("location"));
    }

    #[test]
    fn answers_are_understood() {
        let no_op = json!({ "stored": 0, "reason": "no_live_op" });
        assert!(refused_by_settings(StatusCode::OK, &no_op));
        assert!(refused_by_settings(StatusCode::FORBIDDEN, &Value::Null));
        assert!(!refused_by_settings(StatusCode::OK, &json!({ "stored": 3 })));
        assert!(!refused_by_settings(StatusCode::CONFLICT, &Value::Null));
        assert_eq!(
            describe_answer(StatusCode::OK, &json!({ "stored": 3, "snapshot": true })),
            "Uploaded 3 event(s) and a snapshot."
        );
        assert!(
            describe_answer(StatusCode::CONFLICT, &json!({ "message": "Wrong handle." })).ends_with("Wrong handle.")
        );
    }
}
