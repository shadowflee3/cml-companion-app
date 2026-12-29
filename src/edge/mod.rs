//! The Edge screen: a page for a small touch screen, such as a Corsair Xeneon Edge. It shows everything that the game says
//! about the member and their ship, four times a second, and has buttons for that ship. Off until the member turns it on in
//! the tray menu; while it is off, there is no connection for it and no reading is prepared.
//!
//! The page comes from CML.tools (`/edge`), because iCUE's widget wants https. The files are in src/edge/page. The readings
//! go through CML.tools too, health and location included, but closed: relay.rs is the way, and seal.rs closes each line
//! with a key that is only in the member's own link. What keeps the ship and the readings safe:
//! - The app opens no port for it. It connects to the site that this PC is paired with, and to nothing else.
//! - The site passes lines on that it can't open. It can't make up an ask either, nor use one twice (`Relay::take`).
//! - What goes to CML.tools in the open is in org.rs: the answer to a call for help, a danger report, and "Send my spot".
//!   Each needs a tap of the member's.
//! - A button press reaches the game through `Stage::press` and nowhere else: one press, one action. Nothing in the app
//!   presses by itself, and the page only presses just after a real touch. The same goes for the one command that the app
//!   types into the game's chat (chat/mod.rs).
//! - Only the actions in actions.rs can be pressed, and only while the game offers them.

mod actions;
mod desk;
mod org;
mod relay;
mod seal;

use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use sc_telemetry_client::stream::{ActionsReceiver, ChannelReceiver, ContractReceiver, FrameReceiver, StatusReceiver};
use sc_telemetry_client::{trigger_game_action, ClientError, ConnectionStatus};
use sc_telemetry_proto::v1::{game_event::GameEventType, GameState, TelemetryStreamResponse, TriggerGameActionStatus};
use serde_json::{json, Value};
use tokio::sync::{mpsc, watch};
use tokio::time::Instant;

use crate::chat;
use crate::here::Here;
use crate::privacy::whole_frame;

pub use relay::keep_open;

/// Presses closer together than this are not passed on. Nobody taps this fast. The game itself also refuses repeats.
const PRESS_GAP: Duration = Duration::from_millis(50);
/// Longest hold, for the few actions that can be held.
const MAX_HOLD_MS: u32 = 2000;

/// A new key: 32 random bytes in hexadecimal.
pub fn new_key() -> String {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("the system gives random numbers");
    hexadecimal(&bytes)
}

fn hexadecimal(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}

/// What the member puts in iCUE's URL widget, or opens in a browser.
pub fn link(site: &str, key: &str) -> String {
    format!("{}/edge#{key}", site.trim_end_matches('/'))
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
    /// The member paused sharing. Then the way through CML.tools is closed as well.
    paused: watch::Sender<bool>,
    last_press: Mutex<Option<Instant>>,
}

impl Stage {
    pub fn enter(&self, live: Live) {
        self.live.send_replace(Some(live));
    }

    pub fn leave(&self) {
        self.live.send_replace(None);
    }

    pub fn set_paused(&self, paused: bool) {
        self.paused.send_replace(paused);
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
    /// What the page gets, with the game's events since the reading before. The actions only when they changed.
    fn for_page(&self, before: Option<&Reading>, events: &[&str]) -> Value {
        let mut line = json!({ "game": self.game, "frame": self.frame, "contract": self.contract, "events": events });
        if before.is_none_or(|before| before.actions != self.actions) {
            line["actions"] = json!(self.actions);
        }
        if before.is_none() {
            line["can_type"] = json!(chat::CAN_TYPE);
        }
        line
    }
}

/// Hears the game's events from now on, through every session, until nobody listens. An event is in one frame only, and
/// most frames never become a reading.
async fn hear(mut live: watch::Receiver<Option<Live>>, heard: mpsc::UnboundedSender<&'static str>) {
    loop {
        let frames = live.borrow_and_update().as_ref().map(|live| live.frames.clone());
        if let Some(mut frames) = frames {
            frames.mark_unchanged();
            while frames.changed().await.is_ok() {
                for event in frames.borrow_and_update().iter().flat_map(events_in) {
                    if heard.send(event).is_err() {
                        return;
                    }
                }
            }
            // The session is over.
        }
        if live.changed().await.is_err() {
            return;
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
