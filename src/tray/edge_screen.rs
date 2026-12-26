//! The Edge screen in the tray menu. What it does is in desktop/edge_screen.rs, and the screen itself is edge/mod.rs.

use windows_sys::Win32::Foundation::HWND;

use super::win32::{ask, copy_to_clipboard, tell};
use super::{icon, with_ui};
use crate::desktop::edge_screen::{self, QUESTION, TITLE};
use crate::{config, edge};

/// Starts to serve the page if the member turned it on.
pub fn start_if_on() {
    with_ui(|ui| {
        let task = edge_screen::start(&ui.runtime, &ui.stage);
        if let Some(old) = std::mem::replace(&mut ui.edge, task) {
            old.abort();
        }
    });
}

pub fn stop() {
    if let Some(Some(task)) = with_ui(|ui| ui.edge.take()) {
        task.abort();
    }
}

pub fn toggle(window: HWND) {
    if config::load().edge_page {
        stop();
        if let Err(e) = edge_screen::turn_off() {
            tell(window, &format!("The Edge screen is off until the app restarts, but that could not be saved: {e}"));
        }
        return;
    }
    if !ask(window, QUESTION) {
        return;
    }
    if let Err(e) = edge_screen::turn_on() {
        tell(window, &format!("Could not turn on the Edge screen: {e}"));
        return;
    }
    start_if_on();
    copy_link(window);
}

pub fn copy_link(window: HWND) {
    let Some(key) = config::load().edge_key else { return };
    if copy_to_clipboard(window, &edge::link(&key)) {
        let text = "Paste it in iCUE as the address of your Edge widget, or open it in a browser on this PC. For the \
            buttons, set Game Telemetry Actions to Yes in the game options.";
        icon::balloon(&format!("{TITLE} link copied"), text);
    } else {
        tell(window, "Another program is using the clipboard. Try again.");
    }
}
