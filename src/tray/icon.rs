//! The tray icon, its tooltip, and the messages that pop up from it.

use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer, HICON, SM_CXSMICON};

use super::win32::{copy_wide, make_icon, shorten};
use super::{is_paired, shared, with_ui, WM_TRAY};
use crate::icon_draw::{ACCENT_ATTN, ACCENT_IDLE, ACCENT_ON};
use crate::session::GameLink;
use crate::settings::{Settings, ShareMode};
use crate::site::SiteError;

const ICON_ID: u32 = 1;
const TIMER_ID: usize = 1;
/// After Windows starts, the taskbar may not be there yet. Then this tries again every 2 seconds, for 2 minutes.
const RETRY_MS: u32 = 2000;
const MAX_RETRIES: u32 = 60;
/// Longest tooltip that Windows shows, in characters.
const MAX_TOOLTIP: usize = 127;

pub struct State {
    sharing: HICON,
    idle: HICON,
    needs_you: HICON,
    added: bool,
    retries: u32,
}

impl State {
    pub fn new() -> Self {
        let icon = |accent| make_icon(SM_CXSMICON, accent);
        State {
            sharing: icon(ACCENT_ON),
            idle: icon(ACCENT_IDLE),
            needs_you: icon(ACCENT_ATTN),
            added: false,
            retries: 0,
        }
    }
}

/// Sends one instruction about the icon to Windows. `fill` adds what the instruction needs.
fn notify(instruction: NOTIFY_ICON_MESSAGE, fill: impl FnOnce(&mut NOTIFYICONDATAW)) -> bool {
    let Some(window) = with_ui(|ui| ui.window) else {
        return false;
    };
    // SAFETY: NOTIFYICONDATAW is plain data, for which all zeros is a valid value. Its size is filled in.
    unsafe {
        let mut data: NOTIFYICONDATAW = std::mem::zeroed();
        data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = window;
        data.uID = ICON_ID;
        fill(&mut data);
        Shell_NotifyIconW(instruction, &raw const data) != 0
    }
}

fn set(instruction: NOTIFY_ICON_MESSAGE) -> bool {
    let (Some(icon), tooltip) = (icon_now(), tooltip()) else {
        return false;
    };
    notify(instruction, |data| {
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        data.uCallbackMessage = WM_TRAY;
        data.hIcon = icon;
        copy_wide(&mut data.szTip, &tooltip);
    })
}

/// Puts the icon in the tray. When that fails, a timer tries again.
pub fn add() {
    let added = set(NIM_ADD);
    let window = with_ui(|ui| {
        ui.icon.added = added;
        ui.icon.retries = 0;
        ui.window
    });
    if let (false, Some(window)) = (added, window) {
        // SAFETY: without a function pointer, the timer only sends WM_TIMER to the window.
        unsafe { SetTimer(window, TIMER_ID, RETRY_MS, None) };
    }
}

/// The timer from `add`.
pub fn try_again() {
    let added = with_ui(|ui| ui.icon.added).unwrap_or(true) || set(NIM_ADD);
    let done = with_ui(|ui| {
        ui.icon.added = added;
        ui.icon.retries += 1;
        (added || ui.icon.retries > MAX_RETRIES).then_some(ui.window)
    });
    if let Some(Some(window)) = done {
        // SAFETY: a timer that doesn't exist only makes this call fail.
        unsafe { KillTimer(window, TIMER_ID) };
    }
}

/// Shows the current state in the icon and the tooltip.
pub fn update() {
    if with_ui(|ui| ui.icon.added) == Some(true) {
        set(NIM_MODIFY);
    }
}

pub fn remove() {
    if with_ui(|ui| std::mem::replace(&mut ui.icon.added, false)) == Some(true) {
        notify(NIM_DELETE, |_| {});
    }
}

/// Shows a message next to the tray icon.
pub fn balloon(title: &str, text: &str) {
    notify(NIM_MODIFY, |data| {
        data.uFlags = NIF_INFO;
        data.dwInfoFlags = NIIF_INFO;
        copy_wide(&mut data.szInfoTitle, title);
        copy_wide(&mut data.szInfo, text);
    });
}

fn icon_now() -> Option<HICON> {
    let (sharing, needs_you) = {
        let shared = shared();
        let refused = shared.game == Some(GameLink::Refused) || shared.settings_error == Some(SiteError::NotPaired);
        let connected = shared.game == Some(GameLink::Connected);
        (connected && shared.settings.as_ref().is_some_and(Settings::may_send), refused)
    };
    with_ui(|ui| {
        if needs_you || ui.session.is_none() {
            ui.icon.needs_you
        } else if sharing && !ui.paused {
            ui.icon.sharing
        } else {
            ui.icon.idle
        }
    })
}

/// The first and the last status line.
fn tooltip() -> String {
    let lines = status_lines();
    let mut text = super::APP_NAME.to_owned();
    for (i, line) in lines.iter().enumerate() {
        if i == 0 || i == lines.len() - 1 {
            text = text + "\n" + line;
        }
    }
    shorten(&text, MAX_TOOLTIP)
}

/// What the app is doing, line by line. The menu shows all of it.
pub fn status_lines() -> Vec<String> {
    if !is_paired() {
        return vec!["Not paired with CML.tools".into()];
    }
    let (running, paused) = with_ui(|ui| (ui.session.is_some(), ui.paused)).unwrap_or_default();
    let shared = shared();
    let game = match shared.game {
        Some(GameLink::Refused) => "The game refused the passphrase",
        _ if !running => "Not reading the game (passphrase needed)",
        Some(GameLink::Connected) => "Connected to game",
        _ => "Waiting for game",
    };
    let mut lines = vec![game.to_owned()];
    if paused {
        lines.push("Sharing paused on this PC".into());
    }
    match (&shared.settings, &shared.settings_error) {
        (Some(settings), _) => {
            if !settings.uploads_enabled {
                lines.push("Uploads are switched off on the server".into());
            }
            if !paused {
                lines.push(sharing_line(settings).into());
            }
        }
        (None, Some(error)) => lines.push(format!("CML.tools: {}", shorten(&error.to_string(), 60))),
        (None, None) => lines.push("CML.tools settings not read yet".into()),
    }
    lines.push(shared.last_sent.as_ref().map_or("Nothing sent yet".into(), |time| format!("Last sent {time}")));
    lines
}

fn sharing_line(settings: &Settings) -> &'static str {
    match (settings.sharing, settings.share_mode, &settings.live_op) {
        (false, _, _) => "Sharing off",
        (true, ShareMode::Always, _) => "Sharing on",
        (true, ShareMode::DuringOps, Some(_)) => "Sharing on (live ops only, one is live)",
        (true, ShareMode::DuringOps, None) => "Sharing on (live ops only, none is live)",
        (true, ShareMode::Unknown, _) => "Sharing setting not understood, nothing is sent",
    }
}
