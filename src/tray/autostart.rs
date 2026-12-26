//! "Start with Windows": one entry in the member's own `Run` list in the registry.

use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR};
use windows_sys::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ,
};

use super::win32::wide;
use crate::desktop::APP_NAME;

const RUN_LIST: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

/// What the entry holds: the path of this program in quotes.
fn command() -> Option<String> {
    std::env::current_exe().ok().map(|exe| format!("\"{}\"", exe.display()))
}

/// Whether Windows starts this program, from where it is now.
pub fn is_on() -> bool {
    let (list, name) = (wide(RUN_LIST), wide(APP_NAME));
    let mut buffer = [0u16; 2048];
    let mut bytes = size_of_val(&buffer) as u32;
    // SAFETY: both names end with a 0. `bytes` is the size of the buffer.
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            list.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            buffer.as_mut_ptr().cast(),
            &raw mut bytes,
        )
    };
    let entry = buffer.split(|&unit| unit == 0).next().unwrap_or_default();
    let entry = String::from_utf16_lossy(entry);
    result == ERROR_SUCCESS && command().is_some_and(|command| entry.eq_ignore_ascii_case(&command))
}

pub fn set(on: bool) -> Result<(), String> {
    let (list, name) = (wide(RUN_LIST), wide(APP_NAME));
    let result = if on {
        let command = wide(&command().ok_or("this program's path is unknown")?);
        let bytes = size_of_val(command.as_slice()) as u32;
        // SAFETY: both names and the command end with a 0. `bytes` is the size of the command with that 0.
        unsafe {
            RegSetKeyValueW(HKEY_CURRENT_USER, list.as_ptr(), name.as_ptr(), REG_SZ, command.as_ptr().cast(), bytes)
        }
    } else {
        // SAFETY: both names end with a 0.
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, list.as_ptr(), name.as_ptr()) }
    };
    done(result, on)
}

fn done(result: WIN32_ERROR, on: bool) -> Result<(), String> {
    match result {
        ERROR_SUCCESS => Ok(()),
        // It was off already.
        ERROR_FILE_NOT_FOUND if !on => Ok(()),
        code => Err(std::io::Error::from_raw_os_error(code as i32).to_string()),
    }
}
