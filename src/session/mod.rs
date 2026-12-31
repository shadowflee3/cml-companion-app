//! The loop that runs while the app is on: it reads the game's telemetry and uploads what the member allows. While somebody
//! has the member's readings open on the site, live/mod.rs sends them in real time beside it.
//! Used by the `run` command and by the tray app.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use reqwest::StatusCode;
use sc_telemetry_client::{stream, ConnectionStatus, Passphrase};
use sc_telemetry_proto::v1::TelemetryStreamResponse;
use serde_json::{json, Value};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinSet;
use tokio::time::{sleep_until, Instant};

use crate::blueprints::BlueprintWatch;
use crate::config::{self, Config};
use crate::edge::{Live, Stage};
use crate::kills::KillWatch;
use crate::live::{self, Allowed};
use crate::party::{self, PartyWatch};
use crate::settings::{Danger, Settings, Warning};
use crate::site::{Site, SiteError};
use crate::tracker::Tracker;

/// Where the game offers its telemetry.
pub const GAME_ADDRESS: &str = "127.0.0.1:2942";

/// Most events kept while the site can't be reached. The oldest are dropped first.
const MAX_QUEUE: usize = 2000;
/// Most events in one upload. The site takes up to 500.
const MAX_EVENTS_PER_UPLOAD: usize = 200;
/// If the site fails on the same events for this long, they are dropped, so that they don't block the rest.
const GIVE_UP_AFTER: Duration = Duration::from_secs(10 * 60);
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
/// Nothing is sent on settings that are older than this. So if the site can't tell what the member allows, sending stops.
const SETTINGS_GOOD_FOR: Duration = Duration::from_secs(90);
const READ_BLUEPRINTS_EVERY: Duration = Duration::from_secs(60);
/// While all logs are being read, which goes on beside the loop.
const LOOK_AT_LOG_READER_EVERY: Duration = Duration::from_secs(5);
const READ_KILLS_EVERY: Duration = Duration::from_secs(15);
/// A lead wants to know at once who joined. Only new text of the log is read.
const LOOK_AT_PARTY_EVERY: Duration = Duration::from_secs(3);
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
pub enum Note {
    /// A line for the member to read.
    Say(String),
    Game(GameLink),
    /// The member's settings were read, or could not be read this time.
    Settings(Result<Settings, SiteError>),
    /// They could not be read for so long that nothing is sent any more.
    SettingsTooOld,
    /// The site accepted an upload.
    Sent,
    /// Another member reported a danger on the member's own game server.
    Danger(Danger),
    /// For leads: somebody from their list of griefers is in the party.
    Warning(Warning),
}

pub type Sink = Arc<dyn Fn(Note) + Send + Sync>;

/// Lets the caller stop or pause the loop.
#[derive(Default)]
pub struct Control {
    stop: AtomicBool,
    paused: AtomicBool,
    /// How often sharing was paused. A pause can begin and end while the loop waits for an upload; the count shows it.
    pauses: AtomicUsize,
    changed: tokio::sync::Notify,
    /// What the member's own Edge screen shows.
    stage: Arc<Stage>,
}

impl Control {
    pub fn new(paused: bool, stage: Arc<Stage>) -> Self {
        Control { paused: AtomicBool::new(paused), stage, ..Default::default() }
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
        self.changed.notify_one();
    }

    pub fn set_paused(&self, paused: bool) {
        if paused {
            self.pauses.fetch_add(1, Ordering::SeqCst);
        }
        self.paused.store(paused, Ordering::SeqCst);
        self.changed.notify_one();
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    pub fn paused(&self) -> bool {
        self.paused.load(Ordering::SeqCst)
    }

    pub fn pauses(&self) -> usize {
        self.pauses.load(Ordering::SeqCst)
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
    control.stage.enter(Live {
        frames: receivers.frames.clone(),
        status: receivers.status.clone(),
        channel: receivers.channel.clone(),
        actions: receivers.actions.clone(),
        contract: receivers.contract.clone(),
    });
    let reader = stream::spawn(dial, senders);
    let for_live = keep_frames(receivers.frames.clone(), control.clone());
    let mut frames = keep_frames(receivers.frames, control.clone());
    let mut session = Session::new(&config, control.clone(), out);
    session.out(Note::Game(GameLink::Waiting));
    session.read_settings().await;
    let (settings_changed, mut site_says_changed) = mpsc::channel(1);
    // It stops when this function ends.
    let mut beside = JoinSet::new();
    let allowed = session.allowed.subscribe();
    beside.spawn(live::run(Site::new(&config), control.clone(), allowed, for_live, settings_changed));

    let end = loop {
        tokio::select! {
            frame = frames.recv() => match frame {
                Some(arrival) => session.on_arrival(arrival),
                None => break End::Lost,
            },
            changed = receivers.status.changed() => {
                if changed.is_err() { break End::Lost; }
                let status = receivers.status.borrow_and_update().clone();
                if session.on_status(status) == GameLink::Refused { break End::Refused; }
            }
            () = sleep_until(session.next_upload) => session.on_upload_time().await,
            () = sleep_until(session.next_settings) => session.read_settings().await,
            Some(()) = site_says_changed.recv() => session.read_settings().await,
            () = sleep_until(session.next_blueprints), if !game.mock => session.read_blueprints().await,
            () = sleep_until(session.next_kills), if !game.mock => session.read_kills(),
            () = sleep_until(session.next_party), if !game.mock => session.check_party().await,
            () = control.changed.notified() => {
                if control.stopped() {
                    session.finish().await;
                    session.say("Stopped.");
                    break End::Stopped;
                }
                session.notice_pause();
            }
        }
        if game.mock && session.tracker.mock_done() && session.queue.is_empty() {
            session.finish().await;
            session.say("Test flight finished.");
            break End::TestFlightDone;
        }
    };
    reader.abort();
    control.stage.leave();
    end
}

/// A frame as it came in. No frame means that the game isn't connected (any more).
pub struct Arrival {
    pub frame: Option<TelemetryStreamResponse>,
    /// `Control::pauses` at that time.
    pub pauses: usize,
}

/// The SDK only holds the newest frame. This keeps the ones before it too, because a frame can carry an event (a seat
/// change, a death) that would be missed while an upload is under way. Frames that come in during a pause are not kept.
fn keep_frames(mut newest: stream::FrameReceiver, control: Arc<Control>) -> mpsc::Receiver<Arrival> {
    let (sender, receiver) = mpsc::channel(MAX_WAITING_FRAMES);
    tokio::spawn(async move {
        while newest.changed().await.is_ok() {
            let frame = newest.borrow_and_update().clone();
            // Read before `paused`: if a pause begins in between, the count is the old one and the frame is not used.
            let pauses = control.pauses();
            if !control.paused() && sender.send(Arrival { frame, pauses }).await.is_err() {
                break;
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
    settings_read: Instant,
    /// The same, for the readings in real time.
    allowed: watch::Sender<Option<Allowed>>,
    tracker: Tracker,
    /// Events that wait for the next upload.
    queue: Vec<Value>,
    blueprints: BlueprintWatch,
    kills: KillWatch,
    party: PartyWatch,
    game_folder: Option<String>,
    was_paused: bool,
    /// `Control::pauses` when this was last looked at.
    pauses_seen: usize,
    /// Since when the site fails on every upload.
    failing_since: Option<Instant>,
    last_upload: Instant,
    next_upload: Instant,
    next_settings: Instant,
    next_blueprints: Instant,
    next_kills: Instant,
    next_party: Instant,
    last_status: ConnectionStatus,
    /// The last lines said about the settings and about uploads, so that they aren't repeated every time.
    last_summary: String,
    last_answer: String,
    /// The dangers and warnings that the member knows about.
    told: HashSet<String>,
}

impl Session {
    fn new(config: &Config, control: Arc<Control>, out: Sink) -> Self {
        let now = Instant::now();
        let mut session = Session {
            site: Site::new(config),
            was_paused: control.paused(),
            pauses_seen: control.pauses(),
            control,
            out,
            settings: None,
            settings_read: now,
            allowed: watch::Sender::default(),
            failing_since: None,
            tracker: Tracker::new(),
            queue: Vec::new(),
            blueprints: BlueprintWatch::default(),
            kills: KillWatch::default(),
            party: PartyWatch::default(),
            game_folder: None,
            last_upload: now,
            next_upload: now + FIRST_UPLOAD,
            next_settings: now + READ_SETTINGS_EVERY,
            next_blueprints: now + Duration::from_secs(10),
            next_kills: now + READ_KILLS_EVERY,
            next_party: now + LOOK_AT_PARTY_EVERY,
            last_status: ConnectionStatus::disconnected(),
            last_summary: String::new(),
            last_answer: String::new(),
            told: HashSet::new(),
        };
        session.look_for_logs(config);
        if session.was_paused {
            session.say("Sharing is paused on this PC. No game data is sent.");
        }
        session
    }

    fn out(&self, note: Note) {
        (self.out)(note);
    }

    fn say(&self, line: impl Into<String>) {
        self.out(Note::Say(line.into()));
    }

    /// Whether telemetry and kills may be kept for the next upload. While they may not, they are dropped.
    fn may_queue(&self) -> bool {
        !self.control.paused() && self.settings.as_ref().is_some_and(Settings::may_send)
    }

    /// Says to live/mod.rs what `may_send` says here. It looks at Pause by itself.
    fn allow_live(&self) {
        let settings = self.settings.as_ref().filter(|settings| settings.may_send());
        let until = self.settings_read + SETTINGS_GOOD_FOR;
        self.allowed.send_replace(settings.map(|settings| Allowed { privacy: settings.privacy(), until }));
    }

    /// Whether they may be sent now: the same, on settings that are not too old.
    fn may_send(&self) -> bool {
        self.may_queue() && self.settings_read.elapsed() < SETTINGS_GOOD_FOR
    }

    fn enqueue(&mut self, events: Vec<Value>) {
        self.queue.extend(events);
        let too_many = self.queue.len().saturating_sub(MAX_QUEUE);
        self.queue.drain(..too_many);
    }

    fn look_for_logs(&mut self, config: &Config) {
        self.blueprints.look_for_log(config);
        self.kills.look_for_log(config.game_folder.as_deref());
        self.game_folder.clone_from(&config.game_folder);
    }

    fn on_arrival(&mut self, arrival: Arrival) {
        self.notice_pause();
        if self.control.paused() || arrival.pauses != self.pauses_seen {
            return;
        }
        // With sharing off, the newest state is kept in memory only, so that it is right when sharing starts.
        let events = match &arrival.frame {
            Some(frame) => self.tracker.absorb(frame),
            None => self.tracker.game_closed(),
        };
        if self.may_queue() {
            self.enqueue(events);
            // On old settings nothing goes out, so there is no hurry then.
            if self.may_send() && self.tracker.wants_early_upload() {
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
                ConnectionStatus::Connected => {
                    self.say("Connected to the game.");
                    self.look_for_logs(&config::load());
                }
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

    async fn on_upload_time(&mut self) {
        self.notice_pause();
        let interval = self.settings.as_ref().map_or(READ_SETTINGS_EVERY, |s| s.interval);
        self.next_upload = Instant::now() + interval;
        // After a while without an answer from the site, ask first what is still allowed.
        if self.may_queue() && !self.may_send() {
            self.read_settings().await;
        }
        if self.upload().await && !self.queue.is_empty() {
            self.next_upload = Instant::now() + MIN_UPLOAD_GAP;
        }
    }

    /// Uploads if that is allowed now. True when the site took it.
    async fn upload(&mut self) -> bool {
        if !self.may_send() {
            return false;
        }
        self.last_upload = Instant::now();
        self.tracker.mark_uploaded();
        let count = self.queue.len().min(MAX_EVENTS_PER_UPLOAD);
        let Some(body) = self.upload_body(count) else {
            return false;
        };
        let mut taken = false;
        let answer = match self.site.send_telemetry(&body).await {
            Ok((status, answer)) => {
                let trouble = is_passing_trouble(status, &answer);
                let since = trouble.then(|| self.failing_since.unwrap_or_else(Instant::now));
                self.failing_since = since.filter(|since| since.elapsed() < GIVE_UP_AFTER);
                if self.failing_since.is_none() {
                    // The site has seen these events. Whatever it answered, they are not offered again.
                    self.queue.drain(..count);
                }
                if refused_by_settings(status, &answer) {
                    // Sharing was switched off, or the op is over: read the settings now, not in a minute.
                    self.next_settings = Instant::now();
                } else if status == StatusCode::OK {
                    taken = true;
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
        taken
    }

    /// The first `count` events and the current status. None when there is nothing to send, or when the game hasn't said
    /// who the player is yet.
    fn upload_body(&self, count: usize) -> Option<Value> {
        let snapshot = self.tracker.snapshot();
        if count == 0 && snapshot.is_none() {
            return None;
        }
        let player = self.tracker.player_name()?;
        Some(json!({ "player_name": player, "events": self.queue[..count], "snapshot": snapshot }))
    }

    async fn read_settings(&mut self) {
        let result = self.site.settings().await;
        match &result {
            Ok(new) => self.apply(new.clone()),
            Err(SiteError::NotPaired) => {
                self.settings = None;
                self.queue.clear();
            }
            // Any other trouble: the settings that were read last count for a little longer (SETTINGS_GOOD_FOR).
            Err(SiteError::Other(_)) => {}
        }
        self.allow_live();
        let too_old = self.settings.is_some() && self.settings_read.elapsed() >= SETTINGS_GOOD_FOR;
        let summary = match &self.settings {
            Some(_) if too_old => {
                "Could not read your CML.tools settings for a while. Nothing is sent until that works again."
            }
            Some(settings) => settings.summary(),
            None => "Could not read your CML.tools settings yet; will retry.",
        };
        if summary != self.last_summary {
            self.say(summary);
            summary.clone_into(&mut self.last_summary);
        }
        let open = self.settings.as_ref().is_some_and(Settings::may_send);
        self.next_settings = Instant::now() + if open { READ_SETTINGS_EVERY } else { READ_SETTINGS_WHILE_CLOSED_EVERY };
        self.tell_dangers();
        self.tell_warnings();
        self.out(Note::Settings(result));
        if too_old {
            self.out(Note::SettingsTooOld);
        }
    }

    /// Tells the member once about each danger on the game server that they are on. The app compares the servers itself, so
    /// this sends nothing.
    fn tell_dangers(&mut self) {
        let Some(server) = self.control.stage.here().and_then(|here| here.server_key()) else {
            return;
        };
        let dangers = self.settings.iter().flat_map(|settings| &settings.dangers);
        for danger in dangers.filter(|danger| danger.server == server) {
            if self.told.insert(danger.id.clone()) {
                (self.out)(Note::Danger(danger.clone()));
            }
        }
    }

    /// Tells a lead once about each griefer in the party.
    fn tell_warnings(&mut self) {
        for warning in self.settings.iter().flat_map(|settings| &settings.warnings) {
            if self.told.insert(warning.id.clone()) {
                (self.out)(Note::Warning(warning.clone()));
            }
        }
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
        if !new.import_kills {
            self.queue.retain(|event| event["kind"] != "kill_log");
        }
        self.tracker.set_privacy(new.privacy());
        // A shorter interval (an op just started) counts from the last upload, not from the next one.
        self.next_upload = self.next_upload.min(self.last_upload + new.interval);
        self.settings = Some(new);
        self.settings_read = Instant::now();
    }

    async fn read_blueprints(&mut self) {
        self.next_blueprints = Instant::now() + READ_BLUEPRINTS_EVERY;
        if !self.may_import_blueprints() {
            self.blueprints.start_over();
            return;
        }
        let read = self.blueprints.read(&self.site).await;
        // The member can press Pause meanwhile.
        let sent = if self.may_import_blueprints() { self.blueprints.send(&self.site).await } else { None };
        if self.blueprints.is_reading() {
            self.next_blueprints = Instant::now() + LOOK_AT_LOG_READER_EVERY;
        }
        for line in [read, sent].into_iter().flatten() {
            self.say(line);
        }
    }

    /// Blueprint import has its own switch on the site. It doesn't depend on telemetry sharing.
    fn may_import_blueprints(&self) -> bool {
        let on = self.settings.as_ref().is_some_and(|s| s.import_blueprints);
        on && !self.control.paused() && self.settings_read.elapsed() < SETTINGS_GOOD_FOR
    }

    fn read_kills(&mut self) {
        self.notice_pause();
        self.next_kills = Instant::now() + READ_KILLS_EVERY;
        let settings = self.settings.as_ref().filter(|s| s.import_kills);
        match settings.map(|s| s.share_location) {
            Some(share_location) if self.may_queue() => {
                let events = self.kills.poll(share_location);
                self.enqueue(events);
            }
            _ => self.kills.skip(),
        }
    }

    /// The check of the party has its own switch on the site, like the blueprint import.
    fn may_check_party(&self) -> bool {
        let on = self.settings.as_ref().is_some_and(|s| s.uploads_enabled && s.check_party);
        on && !self.control.paused() && self.settings_read.elapsed() < SETTINGS_GOOD_FOR
    }

    async fn check_party(&mut self) {
        self.next_party = Instant::now() + LOOK_AT_PARTY_EVERY;
        if !self.may_check_party() {
            self.party.forget();
            return;
        }
        let Some(people) = self.party.look(self.game_folder.as_deref()) else {
            return;
        };
        match self.site.send_party(&party::message(&people)).await {
            Ok(StatusCode::OK) => self.party.was_sent(people),
            // The op is over, or the member switched it off: read the settings.
            Ok(StatusCode::FORBIDDEN) => self.next_settings = Instant::now(),
            // The site is busy or away. Nothing gets lost: what it has is compared again.
            _ => self.next_party = Instant::now() + 5 * LOOK_AT_PARTY_EVERY,
        }
    }

    /// Reacts to Pause and Resume. Everything from the paused time is dropped, not sent later.
    fn notice_pause(&mut self) {
        let (paused, pauses) = (self.control.paused(), self.control.pauses());
        if pauses != self.pauses_seen {
            self.pauses_seen = pauses;
            self.queue.clear();
            self.tracker = Tracker::new();
            if let Some(s) = &self.settings {
                self.tracker.set_privacy(s.privacy());
            }
            self.kills.skip();
        }
        if paused && !self.was_paused {
            self.say("Sharing paused on this PC. No game data is sent until you resume.");
        } else if !paused && self.was_paused {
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

/// The site is restarting or busy. The same events can be sent again: each has an id, so the site stores it once.
fn is_passing_trouble(status: StatusCode, answer: &Value) -> bool {
    status == StatusCode::TOO_MANY_REQUESTS || (status.is_server_error() && !uploads_are_off(answer))
}

fn uploads_are_off(answer: &Value) -> bool {
    answer["error"] == "uploads_disabled"
}

/// The site refused because of the member's settings, or because no op is live.
fn refused_by_settings(status: StatusCode, answer: &Value) -> bool {
    matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN)
        || uploads_are_off(answer)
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
        _ if uploads_are_off(answer) => {
            "Uploads are switched off on the CML.tools server. It refused the last upload.".into()
        }
        StatusCode::UNAUTHORIZED => {
            format!("The site refused the upload: {}.", SiteError::NotPaired)
        }
        _ if is_passing_trouble(status, answer) => format!("CML.tools has a problem ({status}); will retry."),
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
        // A 503 can come from the site's own switch, or from a site that is just restarting.
        let (off, busy) = (json!({ "error": "uploads_disabled" }), Value::Null);
        assert!(refused_by_settings(StatusCode::SERVICE_UNAVAILABLE, &off));
        assert!(!is_passing_trouble(StatusCode::SERVICE_UNAVAILABLE, &off));
        assert!(!refused_by_settings(StatusCode::SERVICE_UNAVAILABLE, &busy));
        assert!(is_passing_trouble(StatusCode::SERVICE_UNAVAILABLE, &busy));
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
