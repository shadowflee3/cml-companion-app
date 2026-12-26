//! The window that links this PC to a CML.tools account.

use std::sync::atomic::Ordering;

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{IDCANCEL, IDOK};

use super::panel::{self, Kind, STATUS};
use super::win32::{self, Look};
use super::with_ui;
use crate::desktop::pair::{self, short_page, Pairing};
use crate::desktop::{shared, shorten};

const INTRO: i32 = 100;
const CODE: i32 = 101;

pub fn open() {
    let Some(window) = panel::open(Kind::Pair, "CML Companion - Pair this PC", 250) else {
        return;
    };
    let page = short_page();
    let intro = format!(
        "Link this PC to your CML.tools account:\r\n\
        1. Press Open {page} and sign in with Discord.\r\n\
        2. Type the code below, tick the box and press Pair this PC."
    );
    panel::add_text(window, &intro, 14, 62, INTRO);
    let code = panel::add_centred_text(window, "…", 84, 56, CODE);
    win32::set_font(code, Look::get().big_font);
    panel::add_centred_text(window, "", 146, 48, STATUS);
    panel::add_button(window, &format!("Open {page}"), (184, 208, 160, 28), IDOK);
    panel::add_button(window, "Close", (352, 208, 72, 28), IDCANCEL);
    start();
    panel::show(window, IDOK);
}

/// Asks for a code and waits for the member, in the background.
fn start() {
    cancel();
    with_ui(|ui| ui.stop_pairing = Some(pair::start(&ui.runtime)));
    refresh();
}

pub fn cancel() {
    if let Some(stop) = with_ui(|ui| ui.stop_pairing.take()).flatten() {
        stop.store(true, Ordering::SeqCst);
    }
}

/// Shows how far pairing is, if the window is open.
pub fn refresh() {
    let Some(window) = panel::current_of(Kind::Pair) else {
        return;
    };
    let open = format!("Open {}", short_page());
    let waiting = "Waiting for you to enter the code on CML.tools. The code works for 10 minutes.";
    let (code, status, button, enabled) = match shared().pairing.clone() {
        Pairing::Idle | Pairing::Starting => ("…".into(), "Asking the site for a pairing code…".into(), open, false),
        Pairing::Code { spaced, .. } => (spaced, waiting.into(), open, true),
        Pairing::Paired(name) => ("Paired".into(), format!("Paired as {name}."), "Continue".into(), true),
        Pairing::Failed(e) => ("-".into(), shorten(&e, 160), "Try again".into(), true),
    };
    win32::set_text(window, CODE, &code);
    win32::set_text(window, STATUS, &status);
    win32::set_text(window, IDOK, &button);
    win32::enable(window, IDOK, enabled);
}

pub fn on_button(window: HWND, id: i32) {
    let pairing = shared().pairing.clone();
    match (id, pairing) {
        (IDOK, Pairing::Code { url, .. }) => win32::open_page(&url),
        (IDOK, Pairing::Failed(_)) => start(),
        (IDOK, Pairing::Paired(_)) => {
            shared().pairing = Pairing::Idle;
            win32::destroy(window);
            super::show_what_is_needed();
        }
        (IDCANCEL, Pairing::Paired(_)) => win32::destroy(window),
        (IDCANCEL, _) => {
            cancel();
            shared().pairing = Pairing::Idle;
            win32::destroy(window);
        }
        _ => {}
    }
}
