//! What the pairing window and the passphrase window have in common. Only one of them is open at a time.

use std::cell::Cell;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{GetSysColorBrush, SetBkMode, SetTextColor, COLOR_BTNFACE, HDC, TRANSPARENT};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::win32::{self, Area, Look};
use super::{pair_window, passphrase_window};

const CLASS: &str = "CMLCompanionPanel";
/// Room between the edge and the controls, in 96-DPI units.
const MARGIN: i32 = 16;
const WIDTH: i32 = 440;
/// Text style. "No prefix" shows an & as it is, instead of underlining the next letter.
const SS_LEFT: u32 = 0;
const SS_CENTER: u32 = 1;
const SS_NOPREFIX: u32 = 0x80;
/// The line for errors and progress.
pub const STATUS: i32 = 102;
/// Dark red, as Windows writes colours: 0x00BBGGRR.
const ERROR_COLOR: u32 = 0x0000_00B0;

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Pair,
    Passphrase,
}

#[derive(Clone, Copy)]
struct Open {
    window: HWND,
    kind: Kind,
    /// Close ends the message loop. Used when the `run` command asks for the passphrase.
    ends_loop: bool,
}

thread_local!(static OPEN: Cell<Option<Open>> = const { Cell::new(None) });

/// The window that is open now.
pub fn current() -> Option<HWND> {
    OPEN.get().map(|open| open.window)
}

pub fn current_of(kind: Kind) -> Option<HWND> {
    OPEN.get().filter(|open| open.kind == kind).map(|open| open.window)
}

pub fn close() {
    if let Some(window) = current() {
        win32::destroy(window);
    }
}

/// Makes the closing of the open window end the message loop. False when none is open.
pub fn end_loop_on_close() -> bool {
    let open = OPEN.get().map(|open| Open { ends_loop: true, ..open });
    OPEN.set(open);
    open.is_some()
}

pub fn register_class() {
    win32::register_class(CLASS, Some(procedure));
}

/// Opens an empty window in the middle of the screen. `height` is in 96-DPI units.
pub fn open(kind: Kind, title: &str, height: i32) -> Option<HWND> {
    close();
    let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
    let ex_style = WS_EX_APPWINDOW | WS_EX_CONTROLPARENT;
    let window = win32::create_window(CLASS, title, style, ex_style, centred(height, style, ex_style));
    if window.is_null() {
        return None;
    }
    OPEN.set(Some(Open { window, kind, ends_loop: false }));
    Some(window)
}

/// The place on the screen for a window with this height inside its frame.
fn centred(height: i32, style: WINDOW_STYLE, ex_style: WINDOW_EX_STYLE) -> Area {
    let look = Look::get();
    let mut frame = RECT { left: 0, top: 0, right: look.scale(WIDTH), bottom: look.scale(height) };
    let mut screen = RECT { left: 0, top: 0, right: 1024, bottom: 768 };
    // SAFETY: both calls only write to the RECT they are given.
    unsafe {
        AdjustWindowRectEx(&raw mut frame, style, 0, ex_style);
        SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut screen).cast(), 0);
    }
    let (w, h) = (frame.right - frame.left, frame.bottom - frame.top);
    let x = screen.left + (screen.right - screen.left - w).max(0) / 2;
    let y = screen.top + (screen.bottom - screen.top - h).max(0) / 2;
    (x, y, w, h)
}

/// Adds text over the whole width of the window.
pub fn add_text(window: HWND, text: &str, top: i32, height: i32, id: i32) {
    let area = (MARGIN, top, WIDTH - 2 * MARGIN, height);
    win32::add_control(window, "STATIC", text, SS_LEFT | SS_NOPREFIX, area, id);
}

/// Like `add_text`, but in the middle. Gives the control.
pub fn add_centred_text(window: HWND, text: &str, top: i32, height: i32, id: i32) -> HWND {
    let area = (MARGIN, top, WIDTH - 2 * MARGIN, height);
    win32::add_control(window, "STATIC", text, SS_CENTER | SS_NOPREFIX, area, id)
}

/// Adds a button. The one with `IDOK` is the one that Enter presses.
pub fn add_button(window: HWND, text: &str, area: Area, id: i32) {
    let style = if id == IDOK { BS_DEFPUSHBUTTON } else { BS_PUSHBUTTON };
    win32::add_control(window, "BUTTON", text, style as u32 | WS_TABSTOP, area, id);
}

/// Shows the finished window.
pub fn show(window: HWND, focus: i32) {
    // SAFETY: a window handle that is no longer valid only makes these calls fail.
    unsafe {
        ShowWindow(window, SW_SHOWNORMAL);
        SetForegroundWindow(window);
    }
    win32::focus(window, focus);
}

/// Windows calls this for every message to one of the two windows.
unsafe extern "system" fn procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let open = OPEN.get().filter(|open| open.window == window);
    let kind = open.map(|open| open.kind);
    match message {
        WM_COMMAND => {
            // The low half is the control, the high half is what happened to it.
            let (id, event) = ((wparam & 0xffff) as i32, (wparam >> 16 & 0xffff) as u32);
            if event == BN_CLICKED {
                match kind {
                    Some(Kind::Pair) => pair_window::on_button(window, id),
                    Some(Kind::Passphrase) => passphrase_window::on_button(window, id),
                    None => {}
                }
            }
            0
        }
        // Enter presses the button that is named here.
        DM_GETDEFID => (DC_HASDEFID << 16 | IDOK as u32) as LRESULT,
        WM_CTLCOLORSTATIC => {
            let context = wparam as HDC;
            // SAFETY: Windows passes a valid device context and control with this message.
            unsafe {
                if kind == Some(Kind::Passphrase) && GetDlgCtrlID(lparam as HWND) == STATUS {
                    SetTextColor(context, ERROR_COLOR);
                }
                SetBkMode(context, TRANSPARENT as i32);
                GetSysColorBrush(COLOR_BTNFACE) as LRESULT
            }
        }
        // The X in the corner does the same as the Close or Cancel button.
        WM_CLOSE => {
            match kind {
                Some(Kind::Pair) => pair_window::on_button(window, IDCANCEL),
                _ => win32::destroy(window),
            }
            0
        }
        WM_DESTROY => {
            if let Some(open) = open {
                OPEN.set(None);
                if open.ends_loop {
                    // SAFETY: this only leaves a message for this thread.
                    unsafe { PostQuitMessage(0) };
                }
            }
            0
        }
        // SAFETY: these are the arguments that Windows passed.
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}
