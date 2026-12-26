//! The Edge screen in the tray menu: on, off, and its link. The screen itself is edge/mod.rs.

use windows_sys::Win32::Foundation::HWND;

use super::win32::{ask, copy_to_clipboard, tell};
use super::{icon, notify_window, shared, with_ui};
use crate::{config, edge};

pub fn is_on() -> bool {
    config::load().edge_screen
}

/// Starts to serve the page if the member turned it on.
pub fn start_if_on() {
    let config = config::load();
    let (true, Some(_), Some(key)) = (config.edge_screen, &config.token, config.edge_key.clone()) else {
        return;
    };
    with_ui(|ui| {
        let stage = ui.stage.clone();
        let task = ui.runtime.spawn(async move {
            match edge::listen().await {
                Ok(listener) => edge::serve(listener, stage, key, config).await,
                Err(problem) => {
                    shared().balloon = Some(("Edge screen".into(), problem));
                    notify_window();
                }
            }
        });
        if let Some(old) = ui.edge.replace(task) {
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
    if is_on() {
        stop();
        if let Err(e) = config::update(|c| c.edge_screen = false) {
            tell(window, &format!("The Edge screen is off until the app restarts, but that could not be saved: {e}"));
        }
        return;
    }
    let question = "Turn on the Edge screen?\n\nIt is a page for a touch screen on this PC, such as a Corsair Xeneon \
        Edge. It shows your org and your own ship, and has buttons for your own ship.\n\nThe buttons only work on this \
        PC. Each one presses one action in the game, and only when you touch it.";
    if !ask(window, question) {
        return;
    }
    let saved = config::update(|c| {
        c.edge_screen = true;
        c.edge_key.get_or_insert_with(edge::new_key);
    });
    if let Err(e) = saved {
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
        icon::balloon("Edge screen link copied", text);
    } else {
        tell(window, "Another program is using the clipboard. Try again.");
    }
}
