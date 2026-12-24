//! The .exe is a windowed program, so that a double-click shows no console. When it is started with a command from a
//! Command Prompt or PowerShell, this attaches it to that console, so the command's output still shows there. Output
//! that goes to a file or a pipe is left alone.

use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, GetFileType, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_TYPE_UNKNOWN, OPEN_EXISTING,
};
use windows_sys::Win32::System::Console::{
    AllocConsole, AttachConsole, GetStdHandle, SetStdHandle, ATTACH_PARENT_PROCESS, STD_ERROR_HANDLE, STD_HANDLE,
    STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
};

pub struct Console {
    /// The app opened its own console window, for example when a shortcut has arguments.
    own: bool,
}

/// True when the handle is a file, a pipe or a console.
fn is_usable(handle: HANDLE) -> bool {
    // SAFETY: GetFileType accepts any handle and only says what it is.
    !handle.is_null() && handle != INVALID_HANDLE_VALUE && unsafe { GetFileType(handle) } != FILE_TYPE_UNKNOWN
}

fn is_connected(stream: STD_HANDLE) -> bool {
    // SAFETY: this call only reads a value.
    is_usable(unsafe { GetStdHandle(stream) })
}

/// Connects a stream to the console. `device` is the console's own name for it.
fn connect(stream: STD_HANDLE, device: &str) {
    let device: Vec<u16> = device.encode_utf16().chain(Some(0)).collect();
    let access = GENERIC_READ | GENERIC_WRITE;
    let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
    // SAFETY: the name ends with a 0, and the null arguments are optional. The handle stays open until the app ends.
    unsafe {
        let handle = CreateFileW(device.as_ptr(), access, share, null(), OPEN_EXISTING, 0, null_mut());
        if is_usable(handle) {
            SetStdHandle(stream, handle);
        }
    }
}

/// Call this once, before anything is printed.
pub fn attach() -> Console {
    let redirected = is_connected(STD_OUTPUT_HANDLE);
    // SAFETY: these calls take no pointers. They fail when there is no console to attach to, or no need for a new one.
    let (attached, own) = unsafe {
        let attached = AttachConsole(ATTACH_PARENT_PROCESS) != 0;
        (attached, !attached && !redirected && AllocConsole() != 0)
    };
    if attached || own {
        for (stream, device) in
            [(STD_OUTPUT_HANDLE, "CONOUT$"), (STD_ERROR_HANDLE, "CONOUT$"), (STD_INPUT_HANDLE, "CONIN$")]
        {
            if !is_connected(stream) {
                connect(stream, device);
            }
        }
    }
    if attached && !redirected {
        // The Command Prompt has already drawn its next prompt. Start on a new line.
        println!();
    }
    Console { own }
}

impl Console {
    /// Call this before the app ends. It keeps an own console window open until Enter is pressed.
    pub fn finish(&self) {
        if self.own {
            println!("\nPress Enter to close this window.");
            // Whatever happens here, the app ends next.
            let _ = std::io::stdin().read_line(&mut String::new());
        }
    }
}
