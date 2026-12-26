//! The Edge screen: a page for a small touch screen on this PC, such as a Corsair Xeneon Edge. It shows the CML.tools side
//! screen with live data of the member's own ship, and has buttons for that ship. Off until the member turns it on in the
//! tray menu.
//!
//! The app serves the page itself, on 127.0.0.1 only, so nobody on another device can reach it. The page (page.js) shows
//! CML.tools in a frame and passes messages between that frame and the app. What keeps the ship safe:
//! - Every request needs the key from the member's own link, and must come from the page itself (`Request::is_ours`).
//!   Another website that is open on this PC has neither.
//! - A button press reaches the game through `Stage::press` and nowhere else: one press, one action. Nothing in the app
//!   presses by itself, and the page only passes a press on just after a real touch.
//! - Only the actions in actions.rs can be pressed, and only while the game offers them.

mod actions;
pub mod http;

use std::net::Ipv4Addr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use sc_telemetry_client::stream::{ActionsReceiver, ChannelReceiver, ContractReceiver, FrameReceiver, StatusReceiver};
use sc_telemetry_client::{trigger_game_action, ClientError, ConnectionStatus};
use sc_telemetry_proto::v1::TriggerGameActionStatus;
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio::time::Instant;

use crate::config::Config;
use crate::privacy::{frame_json, Privacy};
use crate::site::{Site, SiteError};

pub use http::serve;

/// Always the same, because it is part of the link that the member puts in iCUE.
pub const PORT: u16 = 29470;
/// Time between two readings for the page.
const READING_EVERY: Duration = Duration::from_millis(200);
/// Without news a reading goes out this often, so that the page knows that the app is still there.
const STILL_THERE_EVERY: Duration = Duration::from_secs(2);
/// Presses closer together than this are not passed on. Nobody taps this fast. The game itself also refuses repeats.
const PRESS_GAP: Duration = Duration::from_millis(50);
/// Longest hold, for the few actions that can be held.
const MAX_HOLD_MS: u32 = 2000;

/// A new key for the member's link: 32 random bytes in hexadecimal.
pub fn new_key() -> String {
    use std::fmt::Write;
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("the system gives random numbers");
    bytes.iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}

/// What the member puts in iCUE.
pub fn link(key: &str) -> String {
    format!("http://127.0.0.1:{PORT}/#{key}")
}

/// Opens the door for the page: on this PC only.
pub async fn listen() -> Result<TcpListener, String> {
    TcpListener::bind((Ipv4Addr::LOCALHOST, PORT))
        .await
        .map_err(|e| format!("The Edge screen can't start, because another program uses port {PORT}: {e}"))
}

/// The connection to the game, for as long as a session runs.
#[derive(Clone)]
pub struct Live {
    pub frames: FrameReceiver,
    pub status: StatusReceiver,
    pub channel: ChannelReceiver,
    pub actions: ActionsReceiver,
    pub contract: ContractReceiver,
}

/// What the running session shows to the Edge screen. The screen can be on without a session, and the other way round.
pub struct Stage {
    live: watch::Sender<Option<Live>>,
    /// Location and health only go to the page if the member shares them with CML.tools, because the page comes from there.
    privacy: watch::Sender<Privacy>,
    last_press: Mutex<Option<Instant>>,
}

impl Default for Stage {
    fn default() -> Self {
        Stage { live: watch::Sender::new(None), privacy: watch::Sender::default(), last_press: Mutex::default() }
    }
}

impl Stage {
    pub fn enter(&self, live: Live) {
        self.live.send_replace(Some(live));
    }

    pub fn leave(&self) {
        self.live.send_replace(None);
        self.set_privacy(Privacy::default());
    }

    pub fn set_privacy(&self, privacy: Privacy) {
        self.privacy.send_replace(privacy);
    }

    fn live(&self) -> Option<Live> {
        self.live.borrow().clone()
    }

    /// The connection, the newest frame and the actions that the game offers now.
    fn reading(&self) -> Reading {
        let Some(live) = self.live() else {
            return Reading { game: "off", ..Default::default() };
        };
        let game = match &*live.status.borrow() {
            ConnectionStatus::Connected => "connected",
            ConnectionStatus::Unauthenticated => "refused",
            _ => "waiting",
        };
        let privacy = *self.privacy.borrow();
        let frame = live.frames.borrow().as_ref().and_then(|frame| frame_json(frame, privacy));
        let contract = privacy.location.then(|| contract(&live.contract)).flatten();
        let actions = live
            .actions
            .borrow()
            .iter()
            .flat_map(|list| list.iter())
            .filter(|action| actions::allowed(&action.action_name))
            .map(|action| action.action_name.clone())
            .collect();
        Reading { game, frame, contract, actions }
    }

    /// Presses one game action, because the member touched its button. Gives the word that the page shows a text for.
    async fn press(&self, action: &str, hold_ms: Option<u32>) -> &'static str {
        if !actions::allowed(action) {
            return "not_allowed";
        }
        let Some((live, link)) = self.live().and_then(|live| {
            let link = live.channel.borrow().clone()?;
            Some((live, link))
        }) else {
            return "not_connected";
        };
        let offered = live.actions.borrow().clone().unwrap_or_default();
        if offered.is_empty() {
            return "actions_off";
        }
        let Some(offer) = offered.iter().find(|offer| offer.action_name == action) else {
            return "not_offered";
        };
        if !self.may_press_now() {
            return "rate_limited";
        }
        let hold = hold_ms.filter(|_| offer.holdable).map(|ms| ms.min(MAX_HOLD_MS));
        match trigger_game_action(&link, action, hold).await {
            Ok(status) => word_for(status),
            Err(ClientError::Rpc(status)) if switched_off(status.code() as i32) => "actions_off",
            Err(_) => "failed",
        }
    }

    fn may_press_now(&self) -> bool {
        let mut last = self.last_press.lock().unwrap_or_else(PoisonError::into_inner);
        let free = last.is_none_or(|last| last.elapsed() >= PRESS_GAP);
        if free {
            *last = Some(Instant::now());
        }
        free
    }
}

/// Whether this gRPC code says that the game doesn't take actions from apps: permission denied, failed precondition or
/// unimplemented.
fn switched_off(code: i32) -> bool {
    matches!(code, 7 | 9 | 12)
}

fn word_for(status: TriggerGameActionStatus) -> &'static str {
    match status {
        TriggerGameActionStatus::Ok => "ok",
        TriggerGameActionStatus::UnknownAction => "not_offered",
        TriggerGameActionStatus::MapInactive => "not_now",
        TriggerGameActionStatus::RateLimited => "rate_limited",
        TriggerGameActionStatus::Filtered => "blocked",
        TriggerGameActionStatus::HoldNotAllowed
        | TriggerGameActionStatus::Failed
        | TriggerGameActionStatus::Unspecified => "failed",
    }
}

/// The game sends the contract once. The SDK keeps it.
fn contract(contract: &ContractReceiver) -> Option<Value> {
    let kept = contract.borrow();
    let details = kept.current()?.details.as_ref()?;
    Some(json!({
        "title": details.title,
        "objective": details.current_objective.as_ref().map(|o| &o.text),
        "done": details.objectives_completed,
        "total": details.objectives_total,
        "ends_ms": details.ends_at_unix_ms,
    }))
}

#[derive(Default, PartialEq, Clone)]
struct Reading {
    game: &'static str,
    frame: Option<Value>,
    contract: Option<Value>,
    actions: Vec<String>,
}

impl Reading {
    /// One line of JSON. The actions only when they changed.
    fn line(&self, before: Option<&Reading>) -> String {
        let mut line = json!({ "game": self.game, "frame": self.frame, "contract": self.contract });
        if before.is_none_or(|before| before.actions != self.actions) {
            line["actions"] = json!(self.actions);
        }
        line.to_string() + "\n"
    }
}

/// The address of the page on CML.tools, with a view key that the site makes for this PC. The key only shows what the
/// member may see there; it can't control anything. It is kept in memory, and is new after each start of the app.
struct View {
    site: Site,
    port: u16,
    url: tokio::sync::Mutex<Option<String>>,
}

impl View {
    fn new(config: &Config, port: u16) -> Self {
        View { site: Site::new(config), port, url: tokio::sync::Mutex::default() }
    }

    fn site_address(&self) -> &str {
        &self.site.address
    }

    /// Gives the address, or a text for the member. `refused` is the end of a key that the site didn't take any more. If
    /// that is still the one kept here, a new one is made. If not, another page has already asked.
    async fn url(&self, refused: Option<&str>) -> Result<String, &'static str> {
        let mut url = self.url.lock().await;
        if let Some(url) = url.as_ref().filter(|url| refused.is_none_or(|end| !url.ends_with(end))) {
            return Ok(url.clone());
        }
        match self.site.side_key().await {
            Ok(Ok(key)) => {
                let fresh = format!("{}/side?app={}#{key}", self.site.address, self.port);
                *url = Some(fresh.clone());
                Ok(fresh)
            }
            Ok(Err(reason)) => Err(match reason.as_str() {
                "off" => {
                    "You turned this screen off on CML.tools. Turn it on again on My profile, under App and sharing."
                }
                "not-allowed" => {
                    "Your Discord role can't see the org's telemetry, so CML.tools doesn't show this screen."
                }
                _ => "CML.tools can't show this screen yet. Trying again.",
            }),
            Err(SiteError::NotPaired) => Err("This PC isn't paired with CML.tools. Pair it from the tray menu first."),
            Err(SiteError::Other(_)) => Err("Can't reach CML.tools. Trying again."),
        }
    }
}

/// Waits until there is something new for the page since `before`, or until it is time to say that the app is still there.
async fn next_reading(stage: &Stage, before: &Reading) -> Reading {
    let started = Instant::now();
    loop {
        tokio::time::sleep(READING_EVERY).await;
        let reading = stage.reading();
        if reading != *before || started.elapsed() >= STILL_THERE_EVERY {
            return reading;
        }
    }
}

/// Everything that the answer to a request needs.
struct Desk {
    stage: Arc<Stage>,
    view: View,
    key: String,
    port: u16,
}

#[cfg(test)]
#[cfg(feature = "mock")]
mod tests;
