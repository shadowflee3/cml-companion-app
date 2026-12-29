//! The Edge screen (edge/mod.rs) in the tray menu: on, off, and what the member is asked. The tick in that menu is the
//! only switch. While it is off, there is no connection for the page and nothing is prepared for it.

use std::io;
use std::sync::Arc;

use tokio::runtime::Handle;
use tokio::task::JoinHandle;

use super::{changed, shared};
use crate::config;
use crate::edge::{self, Stage};

/// The title of its messages.
pub const TITLE: &str = "Edge screen";

pub const QUESTION: &str = "Turn on the Edge screen?\n\nYou get a link to a page of your own, for a touch screen such as a \
    Corsair Xeneon Edge. The page gets everything that the game tells the app: your ship, your health, where you are, your \
    contract and your money.\n\nIt goes through cml.tools, locked with a key that is only in your link. The site can't \
    read it and doesn't keep it. Whoever has the link can see it and press your buttons, so keep the link to \
    yourself.\n\nThe page also has buttons for your ship. Each touch presses one button in the game. Send my spot types \
    one command into the game's chat, and tells you before the first time.";

/// Keeps the way to the page open, if the member turned it on. It ends, and closes every open page, when the task is
/// aborted.
pub fn start(runtime: &Handle, stage: &Arc<Stage>) -> Option<JoinHandle<()>> {
    let config = config::load();
    let key = config.edge_key_if_on()?.to_owned();
    stage.set_paused(config.paused);
    Some(runtime.spawn(edge::keep_open(stage.clone(), key, config, |problem| {
        shared().tell(TITLE, problem);
        changed();
    })))
}

/// The member's link. None while the screen is off.
pub fn link() -> Option<String> {
    let config = config::load();
    config.edge_key_if_on().map(|key| edge::link(&config.site, key))
}

/// Notes the member's yes. The link is a new one each time, so an old one that somebody else got is of no use.
pub fn turn_on() -> io::Result<()> {
    config::update(|c| {
        c.edge_relay = true;
        c.edge_key = Some(edge::new_key());
    })
}

pub fn turn_off() -> io::Result<()> {
    config::update(|c| {
        c.edge_relay = false;
        c.edge_key = None;
    })
}

/// Tells a member who used the Edge screen of an older version why it is off now. Once: any change of the settings file
/// takes the old choice out.
pub fn say_if_off_since_update() {
    let config = config::load();
    let was_on = config.edge_screen_before || config.edge_page_before;
    if was_on && !config.edge_relay && config.token.is_some() && config::update(|_| {}).is_ok() {
        let text =
            "It goes through cml.tools now, locked, and has a new link. So it is off until you say yes: tick Edge \
            screen through cml.tools in this menu, and put the new link in a URL widget in iCUE.";
        shared().tell("The Edge screen is new", text);
        changed();
    }
}
