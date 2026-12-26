//! The menu of the tray icon.

use std::ptr::null;

use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::pair_window::Pairing;
use super::win32::{ask, open_page, shorten, tell, wide};
use super::{
    autostart, edge_screen, icon, notify_window, pair_window, panel, passphrase_window, shared, updates, with_ui,
};
use crate::{blueprints, config, secret, VERSION};

/// Longest status line, in characters.
const MAX_LINE: usize = 70;

#[derive(Clone, Copy)]
enum Action {
    Update,
    EnterPassphrase,
    OpenProfile,
    TogglePause,
    ImportBlueprints,
    Pair,
    ToggleAutostart,
    ToggleAutoUpdate,
    ToggleEdgeScreen,
    CopyEdgeLink,
    ForgetPassphrase,
    Unpair,
    Quit,
}

enum Item {
    /// A grey line that can't be chosen.
    Text(String),
    Separator,
    Do(Action, String),
    /// Like `Do`, with a tick when it is on.
    Switch(Action, &'static str, bool),
}

fn items() -> Vec<Item> {
    use Action::{
        CopyEdgeLink, EnterPassphrase, ForgetPassphrase, ImportBlueprints, OpenProfile, Pair, Quit, ToggleAutoUpdate,
        ToggleAutostart, ToggleEdgeScreen, TogglePause, Unpair, Update,
    };
    let is_paired = super::is_paired();
    let (running, paused) = with_ui(|ui| (ui.session.is_some(), ui.paused)).unwrap_or_default();

    let mut items = vec![Item::Text(format!("CML Companion {VERSION}"))];
    items.extend(icon::status_lines().into_iter().map(Item::Text));
    let shared = shared();
    if is_paired && !paused && !shared.last_line.is_empty() {
        items.push(Item::Text(shorten(&shared.last_line, MAX_LINE)));
    }
    items.push(Item::Separator);
    if let Some(version) = shared.update.available_version() {
        items.push(if shared.update.is_downloading() {
            Item::Text(format!("Downloading {version}…"))
        } else {
            Item::Do(Update, format!("Update to {version}…"))
        });
        items.push(Item::Separator);
    }
    if is_paired {
        if !running {
            items.push(Item::Do(EnterPassphrase, "Enter game passphrase…".into()));
        }
        items.push(Item::Do(OpenProfile, "Open my CML.tools profile".into()));
        items.push(Item::Do(TogglePause, if paused { "Resume sharing" } else { "Pause sharing" }.into()));
        items.push(if shared.importing {
            Item::Text("Importing blueprints…".into())
        } else {
            Item::Do(ImportBlueprints, "Import blueprints from game log now".into())
        });
        items.push(Item::Separator);
        let edge_is_on = edge_screen::is_on();
        items.push(Item::Switch(ToggleEdgeScreen, "Edge screen on this PC", edge_is_on));
        if edge_is_on {
            items.push(Item::Do(CopyEdgeLink, "Copy Edge screen link".into()));
        }
    } else {
        items.push(Item::Do(Pair, "Pair this PC…".into()));
    }
    items.push(Item::Separator);
    items.push(Item::Switch(ToggleAutostart, "Start with Windows", autostart::is_on()));
    items.push(Item::Switch(ToggleAutoUpdate, "Install updates automatically", updates::are_automatic()));
    if secret::is_saved() {
        items.push(Item::Do(ForgetPassphrase, "Forget saved passphrase".into()));
    }
    if is_paired {
        items.push(Item::Do(Unpair, "Unpair this PC".into()));
    }
    items.push(Item::Do(Quit, "Quit".into()));
    items
}

pub fn show(window: HWND) {
    if let Some(action) = choose(window, &items()) {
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
        Action::ImportBlueprints => import_blueprints(),
        Action::Pair => pair_window::open(),
        Action::ToggleAutostart => {
            if let Err(e) = autostart::set(!autostart::is_on()) {
                tell(window, &format!("Could not change Start with Windows: {e}"));
            }
        }
        Action::ToggleAutoUpdate => updates::toggle_automatic(window),
        Action::ToggleEdgeScreen => edge_screen::toggle(window),
        Action::CopyEdgeLink => edge_screen::copy_link(window),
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

fn import_blueprints() {
    let Some(runtime) = with_ui(|ui| ui.runtime.clone()) else {
        return;
    };
    if std::mem::replace(&mut shared().importing, true) {
        return;
    }
    runtime.spawn(async {
        let result = blueprints::import(config::load(), None, &|_| {}).await;
        let mut shared = shared();
        shared.importing = false;
        shared.balloon = Some(("Blueprint import".into(), shorten(&result.unwrap_or_else(|e| e), 250)));
        drop(shared);
        notify_window();
    });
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
    if let Err(e) = config::forget_member() {
        tell(window, &format!("Could not save the settings file: {e}"));
        return;
    }
    with_ui(|ui| ui.paused = false);
    {
        let mut shared = shared();
        shared.game = None;
        shared.settings = None;
        shared.settings_error = None;
        shared.last_sent = None;
        shared.last_line.clear();
        shared.pairing = Pairing::Idle;
    }
    icon::update();
    icon::balloon("This PC is unpaired", "Right-click the tray icon and choose Pair this PC to link it again.");
}
