//! The menu of the tray icon.

use std::ptr::null;

use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::win32::{ask, open_page, tell, wide};
use super::{autostart, edge_screen, icon, pair_window, panel, passphrase_window, updates, with_ui};
use crate::desktop::menu::{self, Action, Facts, Item};
use crate::desktop::{self, shared};
use crate::{config, secret};

fn facts() -> Facts {
    let (running, paused) = with_ui(|ui| (ui.session.is_some(), ui.paused)).unwrap_or_default();
    Facts { running, paused, autostart: autostart::is_on(), passphrase_saved: secret::is_saved() }
}

pub fn show(window: HWND) {
    if let Some(action) = choose(window, &menu::items(facts())) {
        run(action, window);
    }
}

/// Shows the menu at the mouse and waits. None when the member clicked elsewhere.
fn choose(window: HWND, items: &[Item]) -> Option<Action> {
    // SAFETY: each text ends with a 0 and lives until AppendMenuW returns; Windows keeps its own copy. The menu is
    // destroyed at the end.
    let chosen = unsafe {
        let menu = CreatePopupMenu();
        for (i, item) in items.iter().enumerate() {
            let (flags, text) = match item {
                Item::Text(text) => (MF_STRING | MF_GRAYED, text.as_str()),
                Item::Separator => (MF_SEPARATOR, ""),
                Item::Do(_, text) => (MF_STRING, text.as_str()),
                Item::Switch(_, text, on) => (MF_STRING | if *on { MF_CHECKED } else { 0 }, *text),
            };
            // A single & would underline the next letter.
            let text = wide(&text.replace('&', "&&"));
            AppendMenuW(menu, flags, i + 1, text.as_ptr());
        }
        let mut mouse = POINT { x: 0, y: 0 };
        GetCursorPos(&raw mut mouse);
        // Without these two calls around it, the menu doesn't close when the member clicks elsewhere:
        // https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-trackpopupmenu#remarks
        SetForegroundWindow(window);
        let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
        let chosen = TrackPopupMenu(menu, flags, mouse.x, mouse.y, 0, window, null());
        PostMessageW(window, WM_NULL, 0, 0);
        DestroyMenu(menu);
        chosen
    };
    // 0 means that nothing was chosen.
    let index = usize::try_from(chosen).ok()?.checked_sub(1)?;
    match items.get(index)? {
        Item::Do(action, _) | Item::Switch(action, ..) => Some(*action),
        Item::Text(_) | Item::Separator => None,
    }
}

fn run(action: Action, window: HWND) {
    match action {
        Action::Update => updates::ask_and_install(window),
        Action::EnterPassphrase => passphrase_window::open(""),
        Action::OpenProfile => open_page(&format!("{}/profile", config::load().site)),
        Action::TogglePause => toggle_pause(window),
        Action::ImportBlueprints => {
            if let Some(runtime) = with_ui(|ui| ui.runtime.clone()) {
                desktop::import_blueprints(&runtime);
            }
        }
        Action::Pair => pair_window::open(),
        Action::ToggleAutostart => {
            if let Err(e) = autostart::set(!autostart::is_on()) {
                tell(window, &format!("Could not change Start with Windows: {e}"));
            }
        }
        Action::ToggleAutoUpdate => updates::toggle_automatic(window),
        Action::ToggleEdgeScreen => edge_screen::toggle(window),
        Action::EdgeCode => edge_screen::copy_code(window),
        Action::EdgeLink => edge_screen::copy_link(window),
        Action::ForgetPassphrase => {
            secret::forget();
            let text = "Sharing keeps going until you quit. Next time the app asks for the passphrase again.";
            icon::balloon("Saved passphrase forgotten", text);
        }
        Action::Unpair => unpair(window),
        Action::Quit => super::quit(),
    }
}

fn toggle_pause(window: HWND) {
    let Some((paused, control)) = with_ui(|ui| {
        ui.paused = !ui.paused;
        (ui.paused, ui.session.as_ref().map(|session| session.control.clone()))
    }) else {
        return;
    };
    if let Some(control) = control {
        control.set_paused(paused);
    }
    icon::update();
    if let Err(e) = config::update(|c| c.paused = paused) {
        tell(window, &format!("This works until the app restarts, but it could not be saved: {e}"));
    }
}

fn unpair(window: HWND) {
    let question = "Forget this PC's pairing with CML.tools?\n\nSharing stops now, and the saved game passphrase is \
        deleted. To remove this PC on the site as well, press Unpair on My profile.";
    if !ask(window, question) {
        return;
    }
    if let Some(session) = with_ui(|ui| ui.session.take()).flatten() {
        // Paused first, so that nothing more is sent.
        session.control.set_paused(true);
        session.control.stop();
    }
    edge_screen::stop();
    pair_window::cancel();
    panel::close();
    secret::forget();
    if let Err(e) = config::forget_member() {
        tell(window, &format!("Could not save the settings file: {e}"));
        return;
    }
    with_ui(|ui| ui.paused = false);
    shared().forget_member();
    icon::update();
    icon::balloon("This PC is unpaired", "Right-click the tray icon and choose Pair this PC to link it again.");
}
