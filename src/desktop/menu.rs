//! The choices in the menu. Both systems show the same ones, in the same order.

use super::{shared, shorten, status, updates};
use crate::{config, VERSION};

/// Longest status line, in characters.
const MAX_LINE: usize = 70;
#[cfg(windows)]
const AUTOSTART: &str = "Start with Windows";
#[cfg(target_os = "linux")]
const AUTOSTART: &str = "Start when I sign in";
/// There is no iCUE for Linux, so there is only a link there. The app's window shows it, with a Copy button.
#[cfg(windows)]
const EDGE_LINK: &str = "Copy link for a browser";
#[cfg(target_os = "linux")]
const EDGE_LINK: &str = "Show Edge screen link";

#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(target_os = "linux", derive(serde::Serialize, serde::Deserialize), serde(rename_all = "snake_case"))]
pub enum Action {
    Update,
    EnterPassphrase,
    OpenProfile,
    TogglePause,
    ImportBlueprints,
    Pair,
    ToggleEdgeScreen,
    #[cfg(windows)]
    EdgeCode,
    EdgeLink,
    /// Copy the app to its place and add it to the desktop's list of apps. On Windows the setup file does this.
    #[cfg(target_os = "linux")]
    Install,
    ToggleAutostart,
    ToggleAutoUpdate,
    ForgetPassphrase,
    Unpair,
    Quit,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    /// A grey line that can't be chosen.
    Text(String),
    Separator,
    Do(Action, String),
    /// Like `Do`, with a tick when it is on.
    Switch(Action, &'static str, bool),
}

/// What the menu needs to know besides the settings file and `Shared`.
#[derive(Clone, Copy)]
pub struct Facts {
    /// There is a session.
    pub running: bool,
    pub paused: bool,
    pub autostart: bool,
    pub passphrase_saved: bool,
    /// The app runs from the place where Install puts it.
    #[cfg(target_os = "linux")]
    pub installed: bool,
}

pub fn items(facts: Facts) -> Vec<Item> {
    let config = config::load();
    let is_paired = config.token.is_some();

    let mut items = vec![Item::Text(format!("CML Companion {VERSION}"))];
    items.extend(status::lines(facts.running, facts.paused).into_iter().map(Item::Text));
    let shared = shared();
    if is_paired && !facts.paused && !shared.last_line.is_empty() {
        items.push(Item::Text(shorten(&shared.last_line, MAX_LINE)));
    }
    items.push(Item::Separator);
    if let Some(version) = shared.update.available_version() {
        items.push(if shared.update.is_downloading() {
            Item::Text(format!("Downloading {version}…"))
        } else {
            Item::Do(Action::Update, format!("Update to {version}…"))
        });
        items.push(Item::Separator);
    }
    if is_paired {
        if !facts.running {
            items.push(Item::Do(Action::EnterPassphrase, "Enter game passphrase…".into()));
        }
        items.push(Item::Do(Action::OpenProfile, "Open my CML.tools profile".into()));
        items.push(Item::Do(Action::TogglePause, if facts.paused { "Resume sharing" } else { "Pause sharing" }.into()));
        items.push(if shared.importing {
            Item::Text("Importing blueprints…".into())
        } else {
            Item::Do(Action::ImportBlueprints, "Import blueprints from game log now".into())
        });
        items.push(Item::Separator);
        items.push(Item::Switch(Action::ToggleEdgeScreen, "Edge screen on this PC", config.edge_page));
        if config.edge_page {
            #[cfg(windows)]
            items.push(Item::Do(Action::EdgeCode, "Copy code for iCUE".into()));
            items.push(Item::Do(Action::EdgeLink, EDGE_LINK.into()));
        }
    } else {
        items.push(Item::Do(Action::Pair, "Pair this PC…".into()));
    }
    items.push(Item::Separator);
    #[cfg(target_os = "linux")]
    if !facts.installed {
        items.push(Item::Do(Action::Install, "Add to my apps".into()));
    }
    items.push(Item::Switch(Action::ToggleAutostart, AUTOSTART, facts.autostart));
    items.push(Item::Switch(Action::ToggleAutoUpdate, "Install updates automatically", updates::are_automatic()));
    if facts.passphrase_saved {
        items.push(Item::Do(Action::ForgetPassphrase, "Forget saved passphrase".into()));
    }
    if is_paired {
        items.push(Item::Do(Action::Unpair, "Unpair this PC".into()));
    }
    items.push(Item::Do(Action::Quit, "Quit".into()));
    items
}
