//! The tray icon, its tooltip, and the messages that pop up from it.

use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer, HICON, SM_CXSMICON};

use super::win32::{copy_wide, make_icon};
use super::{with_ui, WM_TRAY};
use crate::desktop::status::{self, Mood};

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
        let icon = |mood: Mood| make_icon(SM_CXSMICON, mood.color());
        State {
            sharing: icon(Mood::Sharing),
            idle: icon(Mood::Idle),
            needs_you: icon(Mood::NeedsYou),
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
    let Some(icon) = icon_now() else {
        return false;
    };
    let (running, paused) = session_now();
    let tooltip = status::tooltip(running, paused, MAX_TOOLTIP);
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

/// Whether there is a session, and whether the member paused it.
fn session_now() -> (bool, bool) {
    with_ui(|ui| (ui.session.is_some(), ui.paused)).unwrap_or_default()
}

fn icon_now() -> Option<HICON> {
    let (running, paused) = session_now();
    let mood = status::mood(running, paused);
    with_ui(|ui| match mood {
        Mood::Sharing => ui.icon.sharing,
        Mood::Idle => ui.icon.idle,
        Mood::NeedsYou => ui.icon.needs_you,
    })
}
