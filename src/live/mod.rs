//! The member's own telemetry in real time: up to 20 readings a second, which is every frame that the game makes, while
//! somebody has it open on CML.tools. The site decides how often: 20 a second while the member looks at themselves, and five
//! for others. While nobody looks, nothing is sent here. The site passes these readings on and doesn't keep them.
//!
//! This comes on top of the ordinary uploads (session/mod.rs), under the same rules: only while sharing is on, not paused, on
//! settings that aren't old, and without what the member keeps for themselves. `Watcher::allowed` asks for every reading.
//!
//! The app keeps one connection open while its member plays and shares. The site says there when somebody looks. Readings go
//! as the lines of one long request (way.rs), and only what changed since the one before (patch.rs).

mod patch;
mod way;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use reqwest::StatusCode;
use serde_json::{json, Value};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinSet;
use tokio::time::{interval, sleep, Instant, MissedTickBehavior};

use self::patch::{bare, diff};
use self::way::Way;
use crate::privacy::Privacy;
use crate::session::{Arrival, Control};
use crate::site::{Lines, Site};
use crate::tracker::Tracker;

const ENDPOINT: &str = "live";
/// The site may ask for a reading this often, and not more often. The game makes one every 50 ms.
const FASTEST: Duration = Duration::from_millis(50);
const SLOWEST: Duration = Duration::from_secs(5);
/// Frames don't come exactly on time. One that is this much early is taken all the same.
const EARLY: Duration = Duration::from_millis(15);
/// A long request is renewed after this time, before anything on the way gets tired of it.
const RENEW_AFTER: Duration = Duration::from_secs(60);
/// The site says every second how many readings came. If it doesn't for this long, something on the way holds the long
/// request back, for example a virus scanner. Then each reading gets a request of its own.
const HELD_BACK_AFTER: Duration = Duration::from_secs(3);
/// Time between two readings then.
const ONE_BY_ONE: Duration = Duration::from_millis(200);
/// Then all of a reading goes along this often, in case a change got lost.
const WHOLE_EVERY: Duration = Duration::from_secs(10);
/// How often to look whether there is something to share.
const LOOK_EVERY: Duration = Duration::from_secs(1);
/// The wait after a connection that ended. It doubles each time, up to `LONGEST_WAIT`.
const FIRST_WAIT: Duration = Duration::from_secs(2);
const LONGEST_WAIT: Duration = Duration::from_secs(30);
/// The wait after the site said no, and after it didn't know this address at all.
const WAIT_AFTER_NO: Duration = Duration::from_secs(20);
const WAIT_FOR_NEWER_SITE: Duration = Duration::from_secs(600);

/// What the member allows, and how long that counts. The session says it after each time that it read the settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Allowed {
    pub privacy: Privacy,
    pub until: Instant,
}

/// Runs beside the session until it is dropped. `settings_changed` gets a word when the site says that the member changed
/// what they share.
pub async fn run(
    site: Site,
    control: Arc<Control>,
    allowed: watch::Receiver<Option<Allowed>>,
    frames: mpsc::Receiver<Arrival>,
    settings_changed: mpsc::Sender<()>,
) {
    let (newest, news) = watch::channel(());
    let watcher = Arc::new(Watcher { control, allowed, tracker: Mutex::new(Tracker::new()) });
    let mut tasks = JoinSet::new();
    tasks.spawn(watcher.clone().follow(frames, newest));
    let site = Arc::new(site);
    let mut wait = FIRST_WAIT;
    loop {
        while watcher.reading().is_none() {
            sleep(LOOK_EVERY).await;
        }
        let started = Instant::now();
        match site.open_lines(ENDPOINT, None).await {
            Ok(Ok(lines)) => {
                Lane::new(site.clone(), watcher.clone(), settings_changed.clone()).run(lines, news.clone()).await;
            }
            Ok(Err(StatusCode::NOT_FOUND | StatusCode::METHOD_NOT_ALLOWED)) => sleep(WAIT_FOR_NEWER_SITE).await,
            Ok(Err(_)) => sleep(WAIT_AFTER_NO).await,
            Err(_) => {}
        }
        if started.elapsed() > LONGEST_WAIT {
            wait = FIRST_WAIT;
        }
        sleep(wait).await;
        wait = (wait * 2).min(LONGEST_WAIT);
    }
}

/// Reads every frame, also while nobody looks, because some things are only told once: a death, or a contract.
struct Watcher {
    control: Arc<Control>,
    allowed: watch::Receiver<Option<Allowed>>,
    tracker: Mutex<Tracker>,
}

impl Watcher {
    async fn follow(self: Arc<Self>, mut frames: mpsc::Receiver<Arrival>, newest: watch::Sender<()>) {
        let mut pauses_seen = self.control.pauses();
        while let Some(arrival) = frames.recv().await {
            let mut tracker = self.tracker();
            if self.control.pauses() != pauses_seen {
                pauses_seen = self.control.pauses();
                *tracker = Tracker::new();
            }
            // Nothing from a pause is kept.
            if self.control.paused() || arrival.pauses != pauses_seen {
                continue;
            }
            match &arrival.frame {
                Some(frame) => drop(tracker.absorb(frame)),
                None => drop(tracker.game_closed()),
            }
            drop(tracker);
            newest.send_replace(());
        }
    }

    fn tracker(&self) -> MutexGuard<'_, Tracker> {
        self.tracker.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What may be sent now. None: nothing.
    fn allowed(&self) -> Option<Privacy> {
        let allowed = (*self.allowed.borrow()).filter(|_| !self.control.paused())?;
        (Instant::now() < allowed.until).then_some(allowed.privacy)
    }

    /// The player's name and their status, the same as in an ordinary upload. None while there is nothing to share, or
    /// while it may not be shared.
    fn reading(&self) -> Option<(String, Value)> {
        let privacy = self.allowed()?;
        let mut tracker = self.tracker();
        tracker.set_privacy(privacy);
        let status = tracker.snapshot()?;
        Some((tracker.player_name()?.to_owned(), status))
    }
}

/// One connection, from its start to its end.
struct Lane {
    site: Arc<Site>,
    watcher: Arc<Watcher>,
    settings_changed: mpsc::Sender<()>,
    ticket: String,
    /// The site takes many readings in one request.
    takes_lines: bool,
    /// Time between two readings. None while nobody looks.
    every: Option<Duration>,
    next: Instant,
    /// The last reading that went out, and when a whole one did. None: the next one goes whole.
    last: Option<Value>,
    whole_at: Instant,
    way: Option<Way>,
    /// Requests with one reading each, one at a time.
    single: JoinSet<Option<StatusCode>>,
    /// How many readings went into long requests, how many of them the site has seen, and when that last went well.
    sent: u64,
    arrived: u64,
    good_until: Instant,
}

/// What a connection has to react to.
enum News {
    Line(Option<Value>),
    Frame,
    Look,
    /// A long request ended, or one with a single reading.
    Answer(Option<StatusCode>),
}

impl Lane {
    fn new(site: Arc<Site>, watcher: Arc<Watcher>, settings_changed: mpsc::Sender<()>) -> Self {
        let now = Instant::now();
        Lane {
            site,
            watcher,
            settings_changed,
            ticket: String::new(),
            takes_lines: false,
            every: None,
            next: now,
            last: None,
            whole_at: now,
            way: None,
            single: JoinSet::new(),
            sent: 0,
            arrived: 0,
            good_until: now,
        }
    }

    async fn run(mut self, mut lines: Lines, mut frames: watch::Receiver<()>) {
        let mut look = interval(LOOK_EVERY);
        look.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            let news = tokio::select! {
                line = lines.next() => News::Line(line),
                changed = frames.changed() => if changed.is_ok() { News::Frame } else { return },
                _ = look.tick() => News::Look,
                answer = answer_of(&mut self.way) => News::Answer(answer),
                Some(answer) = self.single.join_next() => News::Answer(answer.ok().flatten()),
            };
            let goes_on = match news {
                News::Line(None) => false,
                News::Line(Some(line)) => {
                    self.hear(&line);
                    true
                }
                News::Frame => {
                    self.show(Instant::now());
                    true
                }
                // Without sharing there is no connection either.
                News::Look => self.watcher.reading().is_some(),
                News::Answer(answer) => self.on_answer(answer),
            };
            if !goes_on {
                return;
            }
        }
    }

    fn hear(&mut self, line: &Value) {
        if let Some(ticket) = line["ticket"].as_str() {
            self.ticket = format!("Live {ticket}");
            self.takes_lines = line["lines"] == true;
        }
        if let Some(is_watched) = line["watch"].as_bool() {
            let every = Duration::from_millis(line["every"].as_u64().unwrap_or(200)).clamp(FASTEST, SLOWEST);
            if self.every.is_none() {
                self.last = None;
                self.next = Instant::now();
            }
            self.every = is_watched.then_some(every);
            if !is_watched {
                if let Some(way) = &mut self.way {
                    way.close();
                }
            }
        }
        if let Some(arrived) = line["got"].as_u64() {
            self.arrived = arrived;
            self.good_until = Instant::now() + HELD_BACK_AFTER;
        }
        if line["settings"] == true {
            // If one waits already, that is enough.
            let _ = self.settings_changed.try_send(());
        }
    }

    /// Sends the newest reading if it is time for one.
    fn show(&mut self, now: Instant) {
        let Some(every) = self.every.filter(|_| !self.ticket.is_empty()) else { return };
        let every = if self.takes_lines { every } else { every.max(ONE_BY_ONE) };
        if now + EARLY < self.next {
            return;
        }
        // On a grid, so that small delays don't add up. After a gap it starts anew.
        let next = if now > self.next + every { now + every } else { self.next + every };
        let sent = if self.takes_lines { self.send_line(now) } else { self.send_single(now) };
        if sent {
            self.next = next;
        }
    }

    /// The next reading as a line: all of it, or what changed. None when nothing may be sent or nothing changed.
    fn line(&self) -> Option<(String, Value)> {
        let (player, status) = self.watcher.reading()?;
        let status = bare(status);
        let line = match &self.last {
            Some(last) => json!({ "changed": diff(last, &status)? }),
            None => json!({ "player_name": player, "all": status }),
        };
        Some((line.to_string() + "\n", status))
    }

    fn send_line(&mut self, now: Instant) -> bool {
        if self.sent > self.arrived && now > self.good_until && self.way.is_some() {
            self.takes_lines = false;
            self.way = None;
            self.last = None;
            return self.send_single(now);
        }
        if let Some(way) = self.way.as_mut().filter(|way| way.opened.elapsed() > RENEW_AFTER) {
            way.close();
        }
        if self.way.as_ref().is_some_and(Way::is_closing) {
            // The next request starts after the answer to this one, so that no line overtakes another.
            return false;
        }
        if self.way.is_none() {
            self.last = None;
            self.way = Some(Way::open(self.site.clone(), ENDPOINT, self.ticket.clone()));
            self.good_until = now + HELD_BACK_AFTER;
        }
        let Some((line, status)) = self.line() else { return false };
        let Some(room) = self.way.as_ref().and_then(Way::room) else { return false };
        room.send(line.into());
        if self.sent == self.arrived {
            self.good_until = now + HELD_BACK_AFTER;
        }
        self.sent += 1;
        self.last = Some(status);
        true
    }

    fn send_single(&mut self, now: Instant) -> bool {
        if !self.single.is_empty() {
            return false;
        }
        if self.whole_at.elapsed() > WHOLE_EVERY {
            self.last = None;
        }
        let Some((line, status)) = self.line() else { return false };
        if self.last.is_none() {
            self.whole_at = now;
        }
        let (site, ticket) = (self.site.clone(), self.ticket.clone());
        self.single.spawn(async move { site.send_line(ENDPOINT, &ticket, line).await.ok() });
        self.last = Some(status);
        true
    }

    /// False when the connection is over.
    fn on_answer(&mut self, answer: Option<StatusCode>) -> bool {
        self.way = None;
        match answer {
            Some(status) if status.is_success() => true,
            // The site lost the reading before, or the way there broke: the next one goes whole, after a moment.
            Some(StatusCode::CONFLICT) | None => {
                self.last = None;
                self.next = Instant::now() + LOOK_EVERY;
                true
            }
            Some(_) => false,
        }
    }
}

/// Waits for the answer to a long request. For ever while there is none.
async fn answer_of(way: &mut Option<Way>) -> Option<StatusCode> {
    match way {
        Some(way) => way.answer().await,
        None => std::future::pending().await,
    }
}

#[cfg(test)]
#[cfg(feature = "mock")]
mod tests;
