//! The Edge screen (edge/mod.rs) in the tray menu: on, off, and what the member is asked. The tick in that menu is the
//! only switch. While it is off, nothing listens and nothing is prepared for the page.

use std::io;
use std::sync::Arc;

use tokio::runtime::Handle;
use tokio::task::JoinHandle;

use super::{changed, shared};
use crate::config;
use crate::edge::{self, Stage};

/// The title of its messages.
pub const TITLE: &str = "Edge screen";

pub const QUESTION: &str = "Turn on the Edge screen?\n\nThe app then shows a page on this PC, for a touch screen such as a \
    Corsair Xeneon Edge. The page gets everything that the game tells the app: your ship, your health, where you are, your \
    contract and your money.\n\nAll of that stays on this PC. Only the org's op, ships and people come from cml.tools.\n\n\
    The page also has buttons for your ship. Each touch presses one button in the game. Send my spot types one command \
    into the game's chat, and tells you before the first time.";

/// Serves the page, if the member turned it on. It stops, and closes every open page, when the task is aborted.
pub fn start(runtime: &Handle, stage: &Arc<Stage>) -> Option<JoinHandle<()>> {
    let config = config::load();
    let key = config.edge_key_if_on()?.to_owned();
    let stage = stage.clone();
    Some(runtime.spawn(async move {
        match edge::listen().await {
            Ok(listener) => edge::serve(listener, stage, key, config, say_no_https).await,
            Err(problem) => {
                shared().tell(TITLE, &problem);
                changed();
            }
        }
    }))
}

/// A widget or browser that wants https shows an error page, and nothing on it says why.
fn say_no_https() {
    #[cfg(windows)]
    let text =
        "The widget in iCUE is a URL widget, which can't show this page. Add an iFrame widget instead, choose Copy \
        code for iCUE in this menu, and paste it there.";
    #[cfg(target_os = "linux")]
    let text = "The address must start with http, not https. Copy the link again from this menu.";
    shared().tell(TITLE, text);
    changed();
}

/// Notes the member's yes. The link stays the same as before, so it doesn't have to be pasted again.
pub fn turn_on() -> io::Result<()> {
    config::update(|c| {
        c.edge_page = true;
        c.edge_key.get_or_insert_with(edge::new_key);
    })
}

pub fn turn_off() -> io::Result<()> {
    config::update(|c| c.edge_page = false)
}

/// Tells a member who used the Edge screen of an older version why it is off now. Once: any change of the settings file
/// takes the old choice out.
pub fn say_if_off_since_update() {
    let config = config::load();
    if config.edge_page_before && !config.edge_page && config.token.is_some() && config::update(|_| {}).is_ok() {
        let text =
            "It shows more now, such as your health and where you are, so it is off until you say yes. Tick Edge \
            screen on this PC in this menu. Your link stays the same.";
        shared().tell("The Edge screen is new", text);
        changed();
    }
}
