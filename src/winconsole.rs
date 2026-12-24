//! The .exe is a windowed program (so double-clicking it shows no console). When it is started
//! with a command from a Command Prompt or PowerShell, this attaches to that console so the
//! command's output still shows there. Output redirected to a file or pipe is left alone.

use windows_sys::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{CreateFileW, GetFileType, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_TYPE_UNKNOWN, OPEN_EXISTING};
use windows_sys::Win32::System::Console::{
    AllocConsole, AttachConsole, GetStdHandle, SetStdHandle, ATTACH_PARENT_PROCESS, STD_ERROR_HANDLE, STD_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
};

pub struct Console {
    /// We made our own console window (started from a shortcut with arguments, say).
    own: bool,
}

fn usable(h: HANDLE) -> bool {
    !h.is_null() && h != INVALID_HANDLE_VALUE && unsafe { GetFileType(h) } != FILE_TYPE_UNKNOWN
}

fn std_ok(which: STD_HANDLE) -> bool {
    usable(unsafe { GetStdHandle(which) })
}

fn open(name: &str) -> HANDLE {
    let w: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
    unsafe {
        CreateFileW(w.as_ptr(), GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE, std::ptr::null(), OPEN_EXISTING, 0, std::ptr::null_mut())
    }
}

/// Call once, before printing anything.
pub fn attach() -> Console {
    let redirected = std_ok(STD_OUTPUT_HANDLE);
    let mut own = false;
    unsafe {
        if AttachConsole(ATTACH_PARENT_PROCESS) == 0 {
            if redirected {
                return Console { own: false };
            }
            if AllocConsole() == 0 {
                return Console { own: false };
            }
            own = true;
        }
    }
    // Fill in only the handles that are not already a file, pipe or console.
    for (which, name) in [(STD_OUTPUT_HANDLE, "CONOUT$"), (STD_ERROR_HANDLE, "CONOUT$"), (STD_INPUT_HANDLE, "CONIN$")] {
        if !std_ok(which) {
            let h = open(name);
            if usable(h) {
                unsafe { SetStdHandle(which, h) };
            }
        }
    }
    if !own && !redirected {
        // The Command Prompt has already drawn its next prompt; start on a fresh line.
        println!();
    }
    Console { own }
}

impl Console {
    /// Call before exiting. Keeps a console window we opened ourselves until Enter is pressed.
    pub fn finish(&self) {
        if self.own {
            println!("\nPress Enter to close this window.");
            let mut s = String::new();
            let _ = std::io::stdin().read_line(&mut s);
        }
    }
}
