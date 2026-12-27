//! The Edge screen: a page for a small touch screen on this PC, such as a Corsair Xeneon Edge. It shows everything that
//! the game says about the member and their ship, five times a second, and has buttons for that ship. Off until the member
//! turns it on in the tray menu; while it is off, nothing listens and no reading is prepared for it.
//!
//! The app serves the page itself (src/edge/page), on 127.0.0.1 only, so nobody on another device can reach it. The page
//! shows readings that never leave the PC, health and location too, so it gets them from the app and nowhere else. Only
//! the org's op, ships and people come from CML.tools; the app asks for those (org.rs) and passes the answer on.
//! What keeps the ship and the readings safe:
//! - Every request for data needs the key from the member's own link, and must come from the page itself
//!   (`Request::is_ours`). Another website that is open on this PC has neither.
//! - The page can't load or send anything elsewhere (`page::POLICY`). What goes to CML.tools this way is in org.rs: the
//!   answer to a call for help, a danger report, and "Send my spot". Each needs a tap of the member's.
//! - A button press reaches the game through `Stage::press` and nowhere else: one press, one action. Nothing in the app
//!   presses by itself, and the page only presses just after a real touch. The same goes for the one command that the app
//!   types into the game's chat (chat/mod.rs).
//! - Only the actions in actions.rs can be pressed, and only while the game offers them.

mod actions;
pub mod http;
mod org;
mod page;

use std::net::Ipv4Addr;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use sc_telemetry_client::stream::{ActionsReceiver, ChannelReceiver, ContractReceiver, FrameReceiver, StatusReceiver};
use sc_telemetry_client::{trigger_game_action, ClientError, ConnectionStatus};
use sc_telemetry_proto::v1::{game_event::GameEventType, GameState, TelemetryStreamResponse, TriggerGameActionStatus};
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio::time::{timeout_at, Instant};

use crate::chat;
use crate::here::Here;
use crate::privacy::whole_frame;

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

/// What goes into iCUE's iFrame widget. iCUE's URL widget can't show the page: it wants https.
#[cfg(any(windows, all(test, feature = "mock")))]
pub fn icue_code(key: &str) -> String {
    format!(r#"<iframe src="{}" width="100%" height="100%" frameborder="0"></iframe>"#, link(key))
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
#[derive(Default)]
pub struct Stage {
    live: watch::Sender<Option<Live>>,
    last_press: Mutex<Option<Instant>>,
}

impl Stage {
    pub fn enter(&self, live: Live) {
        self.live.send_replace(Some(live));
    }

    pub fn leave(&self) {
        self.live.send_replace(None);
    }

    fn live(&self) -> Option<Live> {
        self.live.borrow().clone()
    }

    /// Where the member is now. None without the game.
    pub fn here(&self) -> Option<Here> {
        self.live()?.frames.borrow().as_ref().map(Here::of)
    }

    /// Why a command can't be typed into the game now, if there is a reason. In a menu, Enter would press its button.
    fn chat_problem(&self) -> Option<&'static str> {
        let frame = self.live().and_then(|live| live.frames.borrow().clone());
        match frame.and_then(|frame| frame.game) {
            None => Some("not_connected"),
            Some(game) if game.state() != GameState::InGame => Some("not_in_game"),
            Some(game) if game.menu_open => Some("menu_open"),
            Some(_) => None,
        }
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
        let frame = live.frames.borrow().as_ref().and_then(whole_frame);
        let contract = contract(&live.contract);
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
        "giver": details.giver_name,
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
    /// One line of JSON, with the game's events since the line before. The actions only when they changed.
    fn line(&self, before: Option<&Reading>, events: &[&str]) -> String {
        let mut line = json!({ "game": self.game, "frame": self.frame, "contract": self.contract, "events": events });
        if before.is_none_or(|before| before.actions != self.actions) {
            line["actions"] = json!(self.actions);
        }
        if before.is_none() {
            line["can_type"] = json!(chat::CAN_TYPE);
        }
        line.to_string() + "\n"
    }
}

/// Hears the game's events for one open page. An event is in one frame only, and most frames never become a reading.
struct Listener {
    live: watch::Receiver<Option<Live>>,
    frames: Option<FrameReceiver>,
}

impl Listener {
    /// Hears what happens from now on.
    fn new(stage: &Stage) -> Self {
        let mut listener = Listener { live: stage.live.subscribe(), frames: None };
        listener.follow_session();
        listener
    }

    fn follow_session(&mut self) {
        self.frames = self.live.borrow_and_update().as_ref().map(|live| live.frames.clone());
        if let Some(frames) = &mut self.frames {
            frames.mark_unchanged();
        }
    }

    /// Listens for this long.
    async fn events(&mut self, time: Duration) -> Vec<&'static str> {
        let end = Instant::now() + time;
        let mut heard = Vec::new();
        loop {
            if self.live.has_changed().unwrap_or(false) {
                self.follow_session();
            }
            let Some(frames) = &mut self.frames else {
                tokio::time::sleep_until(end).await;
                return heard;
            };
            match timeout_at(end, frames.changed()).await {
                Ok(Ok(())) => heard.extend(frames.borrow_and_update().iter().flat_map(events_in)),
                // The session is over.
                Ok(Err(_)) => self.frames = None,
                Err(_) => return heard,
            }
        }
    }

    /// Waits until there is something new for the page since `before`, or until it is time to say that the app is still
    /// there. Gives the reading, and the events until then.
    async fn next_reading(&mut self, stage: &Stage, before: &Reading) -> (Reading, Vec<&'static str>) {
        let started = Instant::now();
        loop {
            let events = self.events(READING_EVERY).await;
            let reading = stage.reading();
            if reading != *before || !events.is_empty() || started.elapsed() >= STILL_THERE_EVERY {
                return (reading, events);
            }
        }
    }
}

/// The names that the game gives to what happened, such as `GAME_EVENT_TYPE_ACTOR_DOWNED`.
fn events_in(frame: &TelemetryStreamResponse) -> impl Iterator<Item = &'static str> + use<'_> {
    let events = frame.events.iter().flat_map(|events| &events.events);
    events.map(|event| event.r#type()).filter(|kind| *kind != GameEventType::Unspecified).map(|kind| kind.as_str_name())
}

#[cfg(test)]
#[cfg(feature = "mock")]
mod tests;
