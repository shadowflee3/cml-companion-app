//! When the app looks for updates, and what the member sees of them. The checks on a download are in update.rs.
//!
//! With automatic updates on (the default), a newer version is installed while the app isn't connected to Star Citizen.
//! With them off, the app only says that there is one.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use tokio::runtime::Handle;

use super::{changed, shared, shorten};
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

pub struct Ready {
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

/// "Install updates automatically" in the menu. Err holds a text for the member.
pub fn toggle_automatic() -> Result<(), String> {
    let on = !are_automatic();
    config::update(|c| c.auto_update = Some(on)).map_err(|e| format!("Could not save the setting: {e}"))?;
    if on {
        let text = "New versions from CML.tools install by themselves while the app isn't connected to Star Citizen.";
        shared().tell("Automatic updates on", text);
    } else {
        let text = "The app will only tell you when a new version is out. Choose Update in this menu to install it.";
        shared().tell("Automatic updates off", text);
    }
    changed();
    Ok(())
}

fn started_by_update() -> bool {
    std::env::var_os(AFTER_UPDATE).is_some()
}

/// The version before, if an update just started this one.
pub fn updated_from() -> Option<String> {
    std::env::var(UPDATED_FROM).ok()
}

/// Makes sure that only one copy runs. `try_claim` gives None while another one does. After an update the old copy is
/// still closing, so this waits for it.
pub fn claim_only_copy<T>(try_claim: impl Fn() -> Option<T>) -> Option<T> {
    let first_try = try_claim();
    if first_try.is_some() || !started_by_update() {
        return first_try;
    }
    (0..40).find_map(|_| {
        std::thread::sleep(Duration::from_millis(500));
        try_claim()
    })
}

pub fn start_checking(runtime: &Handle) {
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
            shared.tell(title, &format!("Choose Update to {} in the menu of the app.", release.version));
        }
        (in_game, start)
    };
    changed();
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
                shared.tell("Update didn't finish", &e);
            }
        }
    }
    drop(shared);
    changed();
}

/// The question before "Update to ..." in the menu. None when there is no newer version.
pub fn question() -> Option<String> {
    let shared = shared();
    let release = shared.update.available.as_ref()?;
    let site = config::load().site;
    let mut question = format!("Download CML Companion {} from {site} and restart the app with it?", release.version);
    if !release.notes.is_empty() {
        question = question + "\n\n" + &shorten(&release.notes, 400);
    }
    Some(question)
}

/// After a yes to `question`.
pub fn download_now(runtime: &Handle) {
    let site = config::load().site;
    let mut shared = shared();
    let Some(release) = shared.update.available.clone() else {
        return;
    };
    // An automatic download can have started while the question was open.
    if !std::mem::replace(&mut shared.update.downloading, true) {
        runtime.spawn(download(site, release, false));
    }
}

/// A downloaded version that may be put in place now. None when there is none, or when it has to wait: the game may have
/// started during the download, or the member is using a window of this app (`busy`).
pub fn take_ready(busy: bool) -> Option<Ready> {
    let wait = busy || !are_automatic();
    let mut shared = shared();
    let in_game = shared.game == Some(GameLink::Connected);
    shared.update.ready.take_if(|ready| !(ready.automatic && (wait || in_game)))
}

/// Starts the app from `exe`. That copy waits until this one is gone.
pub fn after_this_copy(exe: &Path) -> Command {
    let mut command = Command::new(exe);
    command.env(AFTER_UPDATE, "1");
    command
}

/// Puts the new version in place and starts it. After Ok, this copy has to quit.
pub fn replace_and_start(ready: &Ready) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("this program's path is unknown: {e}"))?;
    update::install(&ready.release, &exe, &ready.file)?;
    let started = after_this_copy(&exe).env(UPDATED_FROM, VERSION).spawn();
    started.map(drop).map_err(|e| format!("The new version is in place. Start CML Companion again to use it. ({e})"))
}
