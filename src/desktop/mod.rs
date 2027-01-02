//! What the tray app does in the same way on Windows and on Linux: the session, pairing, updates, the status lines and
//! the choices in the menu. How that looks on the screen is in tray/ for Windows and in linux/ for Linux.
//!
//! The background tasks write what happened to `Shared` and then call `changed`, which wakes up the part that draws.

pub mod edge_screen;
pub mod menu;
pub mod pair;
pub mod status;
pub mod updates;

use std::sync::{Arc, LazyLock, Mutex, MutexGuard, OnceLock, PoisonError};

use sc_telemetry_client::Passphrase;
use tokio::runtime::Handle;

use self::pair::Pairing;
use crate::edge::Stage;
use crate::session::{self, Control, End, Game, GameLink, Note, Sink, GAME_ADDRESS};
use crate::settings::Settings;
use crate::site::SiteError;
use crate::{blueprints, config, time};

pub const APP_NAME: &str = "CML Companion";
/// Longest text in a message that pops up, in characters.
const MAX_MESSAGE: usize = 250;

#[derive(Default)]
pub struct Shared {
    /// None while no session runs.
    pub game: Option<GameLink>,
    pub settings: Option<Settings>,
    /// Why the settings could not be read the last time.
    pub settings_error: Option<SiteError>,
    pub last_sent: Option<String>,
    pub last_line: String,
    /// Set when a session ends: its control, and why.
    pub ended: Option<(Arc<Control>, End)>,
    pub pairing: Pairing,
    /// A message to show: title and text.
    pub balloon: Option<(String, String)>,
    pub importing: bool,
    pub update: updates::State,
}

impl Shared {
    /// After Unpair: nothing of the member is shown any more.
    pub fn forget_member(&mut self) {
        self.game = None;
        self.settings = None;
        self.settings_error = None;
        self.last_sent = None;
        self.last_line.clear();
        self.pairing = Pairing::Idle;
    }

    pub fn tell(&mut self, title: impl Into<String>, text: &str) {
        self.balloon = Some((title.into(), shorten(text, MAX_MESSAGE)));
    }
}

pub fn shared() -> MutexGuard<'static, Shared> {
    static SHARED: LazyLock<Mutex<Shared>> = LazyLock::new(Mutex::default);
    SHARED.lock().unwrap_or_else(PoisonError::into_inner)
}

static ON_CHANGE: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

/// Sets what `changed` does. For the start of the app, once.
pub fn on_change(wake: impl Fn() + Send + Sync + 'static) {
    // A second call would be a mistake in this program. The first one stays.
    let _ = ON_CHANGE.set(Box::new(wake));
}

/// Tells the part that draws that something in `Shared` changed. Don't hold `shared()` meanwhile.
pub fn changed() {
    if let Some(wake) = ON_CHANGE.get() {
        wake();
    }
}

pub fn is_paired() -> bool {
    config::load().token.is_some()
}

/// The text cut to at most `max` characters.
pub fn shorten(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    text.chars().take(max.saturating_sub(1)).chain(Some('…')).collect()
}

pub struct Session {
    pub control: Arc<Control>,
    pub task: tokio::task::JoinHandle<()>,
}

/// Starts to read the game and to upload, in the background. When it ends, `Shared::ended` says why.
pub fn start_session(runtime: &Handle, passphrase: Option<Passphrase>, paused: bool, stage: Arc<Stage>) -> Session {
    let control = Arc::new(Control::new(paused, stage));
    let game = Game { address: GAME_ADDRESS.to_owned(), passphrase, mock: false };
    shared().game = Some(GameLink::Waiting);
    let task_control = control.clone();
    let task = runtime.spawn(async move {
        let out: Sink = Arc::new(|note| {
            take_note(note);
            changed();
        });
        let end = session::run(config::load(), game, task_control.clone(), out).await;
        let mut shared = shared();
        shared.game = (end == End::Refused).then_some(GameLink::Refused);
        shared.ended = Some((task_control, end));
        drop(shared);
        changed();
    });
    Session { control, task }
}

fn take_note(note: Note) {
    let mut shared = shared();
    match note {
        Note::Say(line) => shared.last_line = line,
        Note::Game(link) => shared.game = Some(link),
        Note::Settings(Ok(settings)) => {
            shared.settings = Some(settings);
            shared.settings_error = None;
        }
        Note::Settings(Err(error)) => {
            if error == SiteError::NotPaired {
                shared.settings = None;
            }
            shared.settings_error = Some(error);
        }
        Note::SettingsTooOld => shared.settings = None,
        Note::Sent => shared.last_sent = Some(time::local_clock()),
        Note::Danger(danger) => shared.tell(format!("{} on your game server", danger.what), &danger.about()),
        Note::Warning(warning) => shared.tell(warning.title, &warning.text),
    }
}

/// "Import blueprints from game log now" in the menu.
pub fn import_blueprints(runtime: &Handle) {
    if std::mem::replace(&mut shared().importing, true) {
        return;
    }
    runtime.spawn(async {
        let result = blueprints::import(config::load(), None, &|_| {}).await;
        let mut shared = shared();
        shared.importing = false;
        shared.tell("Blueprint import", &result.unwrap_or_else(|e| e));
        drop(shared);
        changed();
    });
}
