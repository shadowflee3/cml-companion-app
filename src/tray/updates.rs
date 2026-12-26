//! What updates show and change on Windows. The rest is in desktop/updates.rs.

use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{ERROR_SUCCESS, HWND};
use windows_sys::Win32::System::Registry::{RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ};

use super::win32::{ask, tell, wide};
use super::{icon, panel, with_ui};
use crate::desktop::updates;
use crate::VERSION;

/// Where the setup file (installer/cml-companion.nsi) tells Windows about the app.
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\CMLCompanion";

pub fn toggle_automatic(window: HWND) {
    if let Err(problem) = updates::toggle_automatic() {
        tell(window, &problem);
    }
}

pub fn say_if_just_updated() {
    if let Some(old) = updates::updated_from() {
        show_version_in_windows_settings();
        let title = format!("CML Companion updated to {VERSION}");
        icon::balloon(&title, &format!("It was {old}. Sharing carries on as before."));
    }
}

/// The setup file wrote its own version to the list of installed apps. Without a setup there is no entry to change.
fn show_version_in_windows_settings() {
    let (key, name, version) = (wide(UNINSTALL_KEY), wide("DisplayVersion"), wide(VERSION));
    let bytes = size_of_val(version.as_slice()) as u32;
    // SAFETY: all three texts end with a 0. `bytes` is the size of the version with that 0. The first call only reads
    // whether the value is there.
    unsafe {
        let entry = RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            null_mut(),
            null_mut(),
        );
        if entry == ERROR_SUCCESS {
            // If it can't be written, only the version shown in Windows stays old.
            RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), REG_SZ, version.as_ptr().cast(), bytes);
        }
    }
}

/// "Update to ..." in the menu.
pub fn ask_and_install(window: HWND) {
    let Some(runtime) = with_ui(|ui| ui.runtime.clone()) else {
        return;
    };
    if updates::question().is_some_and(|question| ask(window, &question)) {
        updates::download_now(&runtime);
    }
}

/// Puts a downloaded version in place, starts it, and quits. False when there is none, or when it has to wait.
pub fn install_if_ready() -> bool {
    let Some(ready) = updates::take_ready(panel::current().is_some()) else {
        return false;
    };
    if let Err(problem) = updates::replace_and_start(&ready) {
        icon::balloon("Update didn't finish", &problem);
        return false;
    }
    super::quit();
    true
}
