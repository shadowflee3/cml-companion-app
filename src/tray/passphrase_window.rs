//! The window that asks for the game's telemetry passphrase.

use std::cell::RefCell;

use sc_telemetry_client::Passphrase;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{ES_AUTOHSCROLL, ES_PASSWORD, IDCANCEL, IDOK, WS_TABSTOP};
use zeroize::Zeroizing;

use super::panel::{self, Kind, STATUS};
use super::{shared, start_session, win32};
use crate::secret;

const INTRO: i32 = 100;
const EDIT: i32 = 103;
const PASTE: i32 = 104;
const HINT: i32 = 105;

thread_local!(static ANSWER: RefCell<Option<Answer>> = const { RefCell::new(None) });

/// Where the passphrase goes: to the `run` command that asked for it, instead of into a new session.
enum Answer {
    Wanted,
    Given(Zeroizing<String>),
}

/// Opens the window. `error` says why it is asked for again.
pub fn open(error: &str) {
    let Some(window) = panel::open(Kind::Passphrase, "CML Companion - Game Telemetry passphrase", 212) else {
        return;
    };
    let intro = if ANSWER.with_borrow(Option::is_some) {
        "Paste your Game Telemetry passphrase to start sharing. This command keeps it in memory only. It is never sent \
            to CML.tools."
    } else {
        "Paste your Game Telemetry passphrase to start sharing. It is saved on this PC, encrypted for your Windows \
            account, and never sent to CML.tools. If you make a new one in the game, the app asks again."
    };
    panel::add_text(window, intro, 14, 48, INTRO);
    let hint = "In Star Citizen: Options > Comms, FOIP, VR & Head Tracking > Game Telemetry Passphrase";
    panel::add_text(window, hint, 64, 34, HINT);
    let edit = (ES_PASSWORD | ES_AUTOHSCROLL) as u32 | WS_TABSTOP;
    win32::add_control(window, "EDIT", "", edit, (16, 104, 318, 26), EDIT);
    panel::add_button(window, "Paste", (344, 103, 80, 28), PASTE);
    panel::add_text(window, error, 138, 32, STATUS);
    panel::add_button(window, "Start sharing", (214, 172, 120, 28), IDOK);
    panel::add_button(window, "Cancel", (344, 172, 80, 28), IDCANCEL);
    panel::show(window, EDIT);
}

/// For the `run` command: shows the window and waits. None when the member closed it.
pub fn ask() -> Option<Zeroizing<String>> {
    panel::register_class();
    ANSWER.set(Some(Answer::Wanted));
    open("");
    if panel::end_loop_on_close() {
        super::message_loop();
    }
    match ANSWER.take() {
        Some(Answer::Given(passphrase)) => Some(passphrase),
        _ => None,
    }
}

pub fn on_button(window: HWND, id: i32) {
    match id {
        IDOK => submit(window),
        PASTE => win32::paste_into(window, EDIT),
        IDCANCEL => win32::destroy(window),
        _ => {}
    }
}

fn submit(window: HWND) {
    let text = Zeroizing::new(win32::text_of(window, EDIT));
    let text = Zeroizing::new(String::from_utf16_lossy(&text));
    let problem = match Passphrase::parse(&text) {
        Ok(Some(passphrase)) => {
            win32::set_text(window, EDIT, "");
            if ANSWER.with_borrow(Option::is_some) {
                ANSWER.set(Some(Answer::Given(text)));
                win32::destroy(window);
                return;
            }
            if secret::save(&text).is_err() {
                let line = "It works for now, but you'll be asked again next time.";
                shared().balloon = Some(("Passphrase not saved".into(), line.into()));
            }
            win32::destroy(window);
            start_session(Some(passphrase));
            return;
        }
        Ok(None) => "Paste the passphrase from the game first.".to_owned(),
        Err(e) => format!("That passphrase is not valid: {e}"),
    };
    win32::set_text(window, STATUS, &problem);
    win32::focus(window, EDIT);
}
