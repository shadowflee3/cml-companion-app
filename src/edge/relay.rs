//! The way between this app and the member's Edge screen, through CML.tools. This PC opens no door for it: the app keeps one
//! connection to the site, and hears there how many screens are open and what they ask. It sends readings only while a
//! screen is open. Every line is closed (seal.rs) before it leaves this PC, and the site can't open it.
//!
//! The site could keep a closed ask and give it to the app again. So each reading carries a new stamp, the page puts the
//! newest one into what it asks, and the app takes each ask once, and only while its stamp is fresh.

use std::collections::{HashSet, VecDeque};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use reqwest::StatusCode;
use serde_json::{json, Value};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinSet;
use tokio::time::{interval, sleep, Instant, MissedTickBehavior};

use super::desk::Desk;
use super::seal::Keys;
use super::{hear, Reading, Stage};
use crate::config::Config;
use crate::site::{Lines, Site, SiteError};

const ENDPOINT: &str = "edge";
/// Time between two readings.
const READING_EVERY: Duration = Duration::from_millis(250);
/// Without news a reading goes out this often, so that the page knows that the app is still there.
const STILL_THERE_EVERY: Duration = Duration::from_secs(2);
/// How long a stamp counts after the page got it.
const STAMP_GOOD_FOR: Duration = Duration::from_secs(6);
/// Most asks that are answered at the same time.
const MAX_ASKS: usize = 16;
/// The wait after a connection that ended. It doubles each time, up to `LONGEST_WAIT`.
const FIRST_WAIT: Duration = Duration::from_secs(2);
const LONGEST_WAIT: Duration = Duration::from_secs(30);
/// The wait after the site said no.
const WAIT_AFTER_NO: Duration = Duration::from_secs(60);

/// Keeps the way open until this is dropped. That also closes every open screen. While sharing is paused it is closed.
/// `tell` gets one line for the member when the site says no, once for each reason.
pub async fn keep_open(stage: Arc<Stage>, key: String, config: Config, tell: fn(&str)) {
    let relay = Arc::new(Relay {
        site: Site::new(&config),
        desk: Desk::new(stage.clone(), &config),
        keys: Keys::new(&key),
        stamps: Mutex::new(Stamps::new()),
        stage,
    });
    let mut paused = relay.stage.paused.subscribe();
    let mut told = None;
    let mut wait = FIRST_WAIT;
    loop {
        // An error would mean that the stage is gone, and `relay` holds it.
        let _ = paused.wait_for(|paused| !paused).await;
        let started = Instant::now();
        let end = tokio::select! {
            end = relay.clone().visit() => end,
            _ = paused.wait_for(|paused| *paused) => continue,
        };
        if let End::Refused(status) = end {
            if let Some(problem) = problem(status).filter(|_| told != Some(status)) {
                tell(problem);
                told = Some(status);
            }
            sleep(WAIT_AFTER_NO).await;
            continue;
        }
        if started.elapsed() > LONGEST_WAIT {
            wait = FIRST_WAIT;
            told = None;
        }
        sleep(wait).await;
        wait = (wait * 2).min(LONGEST_WAIT);
    }
}

fn problem(status: StatusCode) -> Option<&'static str> {
    match status {
        StatusCode::UNAUTHORIZED => Some("This PC isn't paired with CML.tools any more. Pair it again first."),
        StatusCode::SERVICE_UNAVAILABLE => Some("It can't work now, because uploads are switched off on CML.tools."),
        StatusCode::CONFLICT => {
            Some("Another PC uses this link. Untick the Edge screen and tick it again for a new link.")
        }
        StatusCode::NOT_FOUND => Some("The site that you paired with has no Edge screen."),
        _ => None,
    }
}

/// Why a connection ended.
enum End {
    Lost,
    Refused(StatusCode),
}

struct Relay {
    site: Site,
    stage: Arc<Stage>,
    desk: Desk,
    keys: Keys,
    stamps: Mutex<Stamps>,
}

impl Relay {
    /// One connection, from its start to its end.
    async fn visit(self: Arc<Self>) -> End {
        let body = json!({ "room": self.keys.room });
        let mut lines = match self.site.open_lines(ENDPOINT, Some(&body)).await {
            Ok(Ok(lines)) => lines,
            Ok(Err(status)) => return End::Refused(status),
            Err(_) => return End::Lost,
        };
        let Some(ticket) = lines.next().await.and_then(|line| line["ticket"].as_str().map(str::to_owned)) else {
            return End::Lost;
        };
        let (screens, watched) = watch::channel(0);
        tokio::select! {
            () = self.clone().listen(&mut lines, &ticket, &screens) => {}
            _ = self.send_readings(&ticket, watched) => {}
        }
        End::Lost
    }

    /// Hears what the site says, until the connection ends. Answers what the screens ask.
    async fn listen(self: Arc<Self>, lines: &mut Lines, ticket: &str, screens: &watch::Sender<u64>) {
        let mut answers = JoinSet::new();
        while let Some(line) = lines.next().await {
            if let Some(count) = line["screens"].as_u64() {
                screens.send_replace(count);
            }
            while answers.try_join_next().is_some() {}
            let ask = line["ask"].as_str().and_then(|ask| self.take(ask));
            if let Some(ask) = ask.filter(|_| answers.len() < MAX_ASKS) {
                let (relay, ticket) = (self.clone(), ticket.to_owned());
                answers.spawn(async move {
                    let body = relay.desk.answer(ask["path"].as_str().unwrap_or_default(), &ask["body"]).await;
                    // If this fails, the page says that no answer came.
                    let _ = relay.send(&ticket, &json!({ "answer": ask["id"], "body": body })).await;
                });
            }
        }
    }

    /// An ask from the member's own screen. None for anything else, and for one that was taken before or is too old.
    fn take(&self, line: &str) -> Option<Value> {
        let ask: Value = serde_json::from_str(&self.keys.open(line)?).ok()?;
        let mut stamps = self.stamps.lock().unwrap_or_else(PoisonError::into_inner);
        stamps.take(ask["id"].as_str()?, ask["stamp"].as_str()?, Instant::now()).then_some(ask)
    }

    /// Sends readings while a screen is open. Ends when the site doesn't take them.
    async fn send_readings(&self, ticket: &str, mut screens: watch::Receiver<u64>) -> Option<()> {
        loop {
            screens.wait_for(|count| *count > 0).await.ok()?;
            self.show(ticket, &mut screens).await?;
        }
    }

    /// Until the last screen closes. None when the site doesn't take the readings.
    async fn show(&self, ticket: &str, screens: &mut watch::Receiver<u64>) -> Option<()> {
        // Beside the sending, so that no event is missed while a reading is on its way.
        let (heard, mut news) = mpsc::unbounded_channel();
        let mut ears = JoinSet::new();
        ears.spawn(hear(self.stage.live.subscribe(), heard));

        let mut open = *screens.borrow_and_update();
        let mut before: Option<Reading> = None;
        let mut sent = Instant::now();
        let mut time = interval(READING_EVERY);
        time.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            time.tick().await;
            let now = *screens.borrow_and_update();
            if now == 0 {
                return Some(());
            }
            if now > open {
                // The new screen needs all of it. The others can take that too.
                before = None;
            }
            open = now;
            let events: Vec<&str> = std::iter::from_fn(|| news.try_recv().ok()).collect();
            let reading = self.stage.reading();
            if before.as_ref() == Some(&reading) && events.is_empty() && sent.elapsed() < STILL_THERE_EVERY {
                continue;
            }
            let mut line = reading.for_page(before.as_ref(), &events);
            line["stamp"] = json!(self.stamps.lock().unwrap_or_else(PoisonError::into_inner).make(Instant::now()));
            self.send(ticket, &line).await?;
            sent = Instant::now();
            before = Some(reading);
        }
    }

    async fn send(&self, ticket: &str, line: &Value) -> Option<()> {
        let closed = self.keys.close(&line.to_string());
        let sent: Result<StatusCode, SiteError> =
            self.site.send_line(ENDPOINT, &format!("Edge {ticket}"), closed).await;
        sent.is_ok_and(|status| status.is_success()).then_some(())
    }
}

/// The stamps of the last readings, and the asks that came with them.
struct Stamps {
    /// New for each start of the app, so that an ask from before never fits.
    run: String,
    count: u64,
    fresh: VecDeque<(Instant, String)>,
    taken: HashSet<String>,
    taken_in: VecDeque<(Instant, String)>,
}

impl Stamps {
    fn new() -> Self {
        Stamps {
            run: super::new_key(),
            count: 0,
            fresh: VecDeque::new(),
            taken: HashSet::new(),
            taken_in: VecDeque::new(),
        }
    }

    fn make(&mut self, now: Instant) -> String {
        self.forget_old(now);
        self.count += 1;
        let stamp = format!("{}-{}", &self.run[..16], self.count);
        self.fresh.push_back((now, stamp.clone()));
        stamp
    }

    /// True once for each ask with a fresh stamp.
    fn take(&mut self, id: &str, stamp: &str, now: Instant) -> bool {
        self.forget_old(now);
        if !self.fresh.iter().any(|(_, fresh)| fresh == stamp) {
            return false;
        }
        let ask = format!("{id} {stamp}");
        let is_new = self.taken.insert(ask.clone());
        if is_new {
            self.taken_in.push_back((now, ask));
        }
        is_new
    }

    fn forget_old(&mut self, now: Instant) {
        while self.fresh.front().is_some_and(|(made, _)| now.duration_since(*made) > STAMP_GOOD_FOR) {
            self.fresh.pop_front();
        }
        // The stamp of an ask is made before the ask, so an ask that is this old has no fresh stamp any more.
        while self.taken_in.front().is_some_and(|(at, _)| now.duration_since(*at) > STAMP_GOOD_FOR) {
            if let Some((_, ask)) = self.taken_in.pop_front() {
                self.taken.remove(&ask);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ask_counts_once_and_only_for_a_short_time() {
        let now = Instant::now();
        let mut stamps = Stamps::new();
        let stamp = stamps.make(now);
        assert!(!stamps.take("1", "made up", now));
        assert!(stamps.take("1", &stamp, now));
        assert!(!stamps.take("1", &stamp, now), "the same again");
        assert!(stamps.take("2", &stamp, now + STAMP_GOOD_FOR));
        assert!(!stamps.take("2", &stamp, now + STAMP_GOOD_FOR), "still the same");
        let late = now + STAMP_GOOD_FOR + Duration::from_millis(1);
        assert!(!stamps.take("3", &stamp, late), "too old");
        assert!(!Stamps::new().take("3", &stamp, now), "from before the app was started again");
    }
}
