//! Types `/showlocation` into the game's chat: Enter, paste, Enter. This is the only place in the app that presses keys.
//!
//! The keys go to whatever window is in front. So before each one the app checks that this is the game, and otherwise it
//! stops. The command is pasted, not typed letter by letter, so that no letter can steer a ship when the chat didn't open.

use std::ptr::{null, null_mut};
use std::thread::sleep;
use std::time::{Duration, Instant};

use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::{CloseHandle, HWND, INVALID_HANDLE_VALUE, LPARAM};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, GetClipboardData, GetClipboardSequenceNumber, OpenClipboard,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows_sys::Win32::System::Ole::CF_UNICODETEXT;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::{Spot, MAX_ANSWER};
use crate::tray::win32::{copy_to_clipboard, wide};

const GAME: &str = "StarCitizen.exe";
const COMMAND: &str = "/showlocation";
/// How long the game gets to come to the front.
const COMES_TO_FRONT: Duration = Duration::from_secs(1);
/// How long the member gets to let go of the keys. A held Shift or W would change what the app presses.
const LETS_GO: Duration = Duration::from_secs(2);
/// How long a key stays down, and the time after it. The game looks at the keys once for each picture that it draws.
const KEY_TIME: Duration = Duration::from_millis(50);
/// How long the chat takes to open, and to take in the text.
const CHAT_TIME: Duration = Duration::from_millis(250);
/// How long the game gets for its answer.
const ANSWERS: Duration = Duration::from_secs(3);
const LOOK_EVERY: Duration = Duration::from_millis(20);

pub fn ask() -> Result<Spot, &'static str> {
    let game = game_window().ok_or("no_window")?;
    if !is_in_front(game) {
        bring_to_front(game);
        wait_until(COMES_TO_FRONT, || is_in_front(game)).ok_or("not_in_front")?;
    }
    wait_until(LETS_GO, || !is_key_down()).ok_or("keys_held")?;
    if !copy(COMMAND) {
        return Err("clipboard_busy");
    }
    // SAFETY: this call only reads a number.
    let command = unsafe { GetClipboardSequenceNumber() };
    press(game, &[VK_RETURN])?;
    sleep(CHAT_TIME);
    press(game, &[VK_CONTROL, VK_V])?;
    sleep(CHAT_TIME);
    press(game, &[VK_RETURN])?;

    let mut answer = None;
    wait_until(ANSWERS, || {
        // SAFETY: this call only reads a number.
        if unsafe { GetClipboardSequenceNumber() } != command {
            answer = clipboard_text().as_deref().and_then(Spot::read);
        }
        answer.is_some()
    });
    answer.ok_or("no_spot")
}

fn wait_until(longest: Duration, mut is_so: impl FnMut() -> bool) -> Option<()> {
    let start = Instant::now();
    while !is_so() {
        if start.elapsed() >= longest {
            return None;
        }
        sleep(LOOK_EVERY);
    }
    Some(())
}

// ---- The game's window ----

fn game_window() -> Option<HWND> {
    struct Search {
        process: u32,
        found: HWND,
    }
    unsafe extern "system" fn look(window: HWND, search: LPARAM) -> BOOL {
        // SAFETY: `search` is the one below, which lives until EnumWindows returns. Nothing else uses it meanwhile.
        let search = unsafe { &mut *(search as *mut Search) };
        let mut process = 0;
        // SAFETY: `process` lives until the call returns. The window is one that Windows just named.
        let is_shown = unsafe {
            GetWindowThreadProcessId(window, &raw mut process);
            IsWindowVisible(window) != 0
        };
        if process == search.process && is_shown {
            search.found = window;
        }
        // 0 ends the search.
        search.found.is_null().into()
    }
    let mut search = Search { process: game_process()?, found: null_mut() };
    // SAFETY: `look` gets a pointer to `search`, which lives until the call returns.
    unsafe { EnumWindows(Some(look), &raw mut search as LPARAM) };
    (!search.found.is_null()).then_some(search.found)
}

/// Finds the game in the list of running programs, by its name. The app doesn't open the game or look into it.
fn game_process() -> Option<u32> {
    // SAFETY: the list is closed below. The entry says how large it is, as the calls need, and lives until they return.
    unsafe {
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if list == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut has_entry = Process32FirstW(list, &raw mut entry) != 0;
        while has_entry && !is_game(&entry.szExeFile) {
            has_entry = Process32NextW(list, &raw mut entry) != 0;
        }
        CloseHandle(list);
        has_entry.then_some(entry.th32ProcessID)
    }
}

fn is_game(file: &[u16]) -> bool {
    let end = file.iter().position(|unit| *unit == 0).unwrap_or(file.len());
    String::from_utf16_lossy(&file[..end]).eq_ignore_ascii_case(GAME)
}

fn is_in_front(window: HWND) -> bool {
    // SAFETY: this call only reads.
    unsafe { GetForegroundWindow() == window }
}

fn bring_to_front(window: HWND) {
    // Windows only lets the program that got the last input do this. The tap went to another program, so this is a
    // movement of the mouse by nothing.
    send(&[INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT::default() } }]);
    // SAFETY: a window that is gone only makes these calls fail.
    unsafe {
        if IsIconic(window) != 0 {
            ShowWindow(window, SW_RESTORE);
        }
        SetForegroundWindow(window);
    }
}

// ---- The keys ----

/// Whether any key of the keyboard is down. The numbers below 8 are the buttons of the mouse.
fn is_key_down() -> bool {
    // SAFETY: this call only reads the state of a key. The highest bit says that it is down.
    (0x08..0xff).any(|key| unsafe { GetAsyncKeyState(key) } < 0)
}

/// Presses these keys together, if the game is in front.
fn press(game: HWND, keys: &[VIRTUAL_KEY]) -> Result<(), &'static str> {
    if !is_in_front(game) {
        return Err("not_in_front");
    }
    // The V key is in another place on some keyboards.
    // SAFETY: these calls only read. A window that is gone gives the layout of this thread.
    let layout = unsafe { GetKeyboardLayout(GetWindowThreadProcessId(game, null_mut())) };
    let input = |key: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS| {
        // SAFETY: this call only looks something up.
        let place = unsafe { MapVirtualKeyExW(key.into(), MAPVK_VK_TO_VSC, layout) } as u16;
        // By its place on the keyboard, because that is what games look at.
        let key = KEYBDINPUT { wVk: key, wScan: place, dwFlags: flags | KEYEVENTF_SCANCODE, ..Default::default() };
        INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: key } }
    };
    let down: Vec<_> = keys.iter().map(|key| input(*key, 0)).collect();
    let up: Vec<_> = keys.iter().rev().map(|key| input(*key, KEYEVENTF_KEYUP)).collect();
    send(&down);
    sleep(KEY_TIME);
    send(&up);
    sleep(KEY_TIME);
    Ok(())
}

fn send(inputs: &[INPUT]) {
    // SAFETY: the count and the size fit the list, which lives until the call returns.
    unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), size_of::<INPUT>() as i32) };
}

// ---- The clipboard ----

/// Only a window can put something on the clipboard. This one is never shown, and goes at once: the game's own copy would
/// wait for it.
fn copy(text: &str) -> bool {
    let kind = wide("STATIC");
    // SAFETY: the name ends with a 0 and lives until the call returns. The other arguments may be null.
    let window = unsafe {
        CreateWindowExW(0, kind.as_ptr(), null(), 0, 0, 0, 0, 0, HWND_MESSAGE, null_mut(), null_mut(), null())
    };
    if window.is_null() {
        return false;
    }
    let mut is_copied = false;
    // Another program can have the clipboard for a moment.
    wait_until(Duration::from_millis(500), || {
        is_copied = copy_to_clipboard(window, text);
        is_copied
    });
    // SAFETY: the window belongs to this thread. The text stays on the clipboard.
    unsafe { DestroyWindow(window) };
    is_copied
}

/// The text on the clipboard. None when there is none, when it is longer than the game's answer, or when another program
/// has the clipboard just now.
fn clipboard_text() -> Option<String> {
    // SAFETY: the block belongs to the clipboard and is only read, up to its own size, while the clipboard is open. It is
    // unlocked and the clipboard closed on every way out.
    unsafe {
        if OpenClipboard(null_mut()) == 0 {
            return None;
        }
        let block = GetClipboardData(CF_UNICODETEXT.into());
        let place = if block.is_null() { null_mut() } else { GlobalLock(block).cast::<u16>() };
        let mut text = None;
        if !place.is_null() {
            let units = std::slice::from_raw_parts(place, GlobalSize(block) / size_of::<u16>());
            let end = units.iter().take(MAX_ANSWER + 1).position(|unit| *unit == 0);
            text = end.map(|end| String::from_utf16_lossy(&units[..end]));
            GlobalUnlock(block);
        }
        CloseClipboard();
        text
    }
}
