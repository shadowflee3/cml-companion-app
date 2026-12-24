//! When the app looks for updates, and what the member sees of them. The checks on a download are in update.rs.
//!
//! With automatic updates on (the default), a newer version is installed while the app isn't connected to Star Citizen.
//! With them off, the app only says that there is one.

use std::path::PathBuf;
use std::ptr::null_mut;
use std::time::Duration;

use windows_sys::Win32::Foundation::{ERROR_SUCCESS, HWND};
use windows_sys::Win32::System::Registry::{RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ};

use super::win32::{ask, shorten, tell, wide};
use super::{icon, notify_window, panel, shared, with_ui};
use crate::session::GameLink;
use crate::site::http_client;
use crate::update::{self, Release};
use crate::{config, VERSION};

const FIRST_CHECK: Duration = Duration::from_secs(20);
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
/// After a failed check, and while an update waits for the game to close.
const CHECK_AGAIN: Duration = Duration::from_secs(5 * 60);

/// Set for the new version when an update starts it. These names must stay the same between versions.
const AFTER_UPDATE: &str = "CML_AFTER_UPDATE";
const UPDATED_FROM: &str = "CML_UPDATED_FROM";
/// Where the setup file (installer/cml-companion.nsi) tells Windows about the app.
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\CMLCompanion";

#[derive(Default)]
pub struct State {
    /// A newer version on the site.
    available: Option<Release>,
    /// The version that the member was told about, so that a message doesn't come back every 6 hours.
    told: Option<String>,
    downloading: bool,
    /// Downloaded and checked: ready to put in place.
    ready: Option<Ready>,
}

struct Ready {
    release: Release,
    file: PathBuf,
    /// Not asked for by the member, so it waits for a good moment.
    automatic: bool,
}

impl State {
    pub fn available_version(&self) -> Option<&str> {
        self.available.as_ref().map(|release| release.version.as_str())
    }

    pub fn is_downloading(&self) -> bool {
        self.downloading
    }

    /// True the first time for each version.
    fn tell_once(&mut self, version: &str) -> bool {
        self.told.replace(version.to_owned()).as_deref() != Some(version)
    }
}

pub fn are_automatic() -> bool {
    config::load().auto_update.unwrap_or(true)
}

pub fn toggle_automatic(window: HWND) {
    let on = !are_automatic();
    if let Err(e) = config::update(|c| c.auto_update = Some(on)) {
        tell(window, &format!("Could not save the setting: {e}"));
    } else if on {
        let text = "New versions from CML.tools install by themselves while the app isn't connected to Star Citizen.";
        icon::balloon("Automatic updates on", text);
    } else {
        let text = "The app will only tell you when a new version is out. Choose Update in this menu to install it.";
        icon::balloon("Automatic updates off", text);
    }
}

pub fn started_by_update() -> bool {
    std::env::var_os(AFTER_UPDATE).is_some()
}

pub fn say_if_just_updated() {
    if let Ok(old) = std::env::var(UPDATED_FROM) {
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

pub fn start_checking(runtime: &tokio::runtime::Runtime) {
    runtime.spawn(async {
        tokio::time::sleep(FIRST_CHECK).await;
        loop {
            let wait = check().await;
            tokio::time::sleep(wait).await;
        }
    });
}

/// Looks for a newer version once, and installs it or tells about it. Gives the time until the next look.
async fn check() -> Duration {
    let site = config::load().site;
    let release = match update::check(&http_client(), &site).await {
        Ok(Some(release)) => release,
        Ok(None) => return CHECK_EVERY,
        // Nothing is said about it: the next one may work.
        Err(_) => return CHECK_AGAIN,
    };
    let automatic = are_automatic();
    let (in_game, start) = {
        let mut shared = shared();
        let in_game = shared.game == Some(GameLink::Connected);
        let state = &mut shared.update;
        state.available = Some(release.clone());
        let start = automatic && !in_game && !state.downloading && state.ready.is_none();
        state.downloading |= start;
        if !automatic && state.tell_once(&release.version) {
            let title = format!("CML Companion {} is available", release.version);
            let text = format!("Right-click the tray icon and choose Update to {}.", release.version);
            shared.balloon = Some((title, text));
        }
        (in_game, start)
    };
    notify_window();
    if start {
        download(site, release, true).await;
    }
    if automatic && in_game {
        CHECK_AGAIN
    } else {
        CHECK_EVERY
    }
}

/// Downloads and checks a version. `State::downloading` must be set already.
async fn download(site: String, release: Release, automatic: bool) {
    let result = match std::env::current_exe() {
        Ok(exe) => update::download(&http_client(), &site, &release, &exe).await,
        Err(e) => Err(format!("this program's path is unknown: {e}")),
    };
    let mut shared = shared();
    shared.update.downloading = false;
    match result {
        Ok(file) => shared.update.ready = Some(Ready { release, file, automatic }),
        Err(e) => {
            // Said once for each version if the member didn't ask for the update.
            if shared.update.tell_once(&release.version) || !automatic {
                shared.balloon = Some(("Update didn't finish".into(), shorten(&e, 250)));
            }
        }
    }
    drop(shared);
    notify_window();
}

/// "Update to ..." in the menu.
pub fn ask_and_install(window: HWND) {
    let Some(runtime) = with_ui(|ui| ui.runtime.clone()) else {
        return;
    };
    let Some(release) = shared().update.available.clone() else {
        return;
    };
    let site = config::load().site;
    let mut question = format!("Download CML Companion {} from {site} and restart the app with it?", release.version);
    if !release.notes.is_empty() {
        question = question + "\n\n" + &shorten(&release.notes, 400);
    }
    // An automatic download can have started while the question was open.
    if ask(window, &question) && !std::mem::replace(&mut shared().update.downloading, true) {
        runtime.spawn(download(site, release, false));
    }
}

/// Puts a downloaded version in place, starts it, and quits. False when there is none, or when it has to wait: the game
/// may have started during the download, or the member is using a window of this app.
pub fn install_if_ready() -> bool {
    let busy = panel::current().is_some() || !are_automatic();
    let ready = {
        let mut shared = shared();
        let in_game = shared.game == Some(GameLink::Connected);
        shared.update.ready.take_if(|ready| !(ready.automatic && (busy || in_game)))
    };
    let Some(ready) = ready else {
        return false;
    };
    if let Err(e) = replace_and_start(&ready) {
        icon::balloon("Update didn't finish", &shorten(&e, 250));
        return false;
    }
    super::quit();
    true
}

fn replace_and_start(ready: &Ready) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("this program's path is unknown: {e}"))?;
    update::install(&ready.release, &exe, &ready.file)?;
    let started = std::process::Command::new(&exe).env(AFTER_UPDATE, "1").env(UPDATED_FROM, VERSION).spawn();
    started.map(drop).map_err(|e| format!("The new version is in place. Start CML Companion again to use it. ({e})"))
}
