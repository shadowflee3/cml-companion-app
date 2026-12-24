//! CML Companion reads Star Citizen's official game telemetry on the player's own PC. Once the member has paired the
//! app with their CML.tools account and turned sharing on, it uploads their ship, seat and status, and, only if they
//! allow it, their location and health. PRIVACY.md lists everything.
//!
//! It never reads game memory, never controls the game, never sends aUEC or CrimeStat, and never asks for the RSI
//! password. The Game Telemetry passphrase only goes to the game on this PC.
//!
//! Where to start reading:
//! - `Settings::may_send` in settings.rs says whether the member's settings allow telemetry.
//! - `Session::may_send` in session/mod.rs adds Pause and the age of those settings. `Session::upload` asks it, and is the
//!   only place that sends telemetry.
//! - privacy.rs takes out what the member keeps on their PC.
//!
//! On Windows, starting the app without arguments (a double-click, or Start with Windows) runs it in the system tray.
//! With a command it works from a Command Prompt; see cli.rs.

// No console window after a double-click. Commands attach to the Command Prompt instead (winconsole.rs).
#![cfg_attr(windows, windows_subsystem = "windows")]

mod address;
mod blueprints;
mod cli;
mod config;
mod gamelog;
mod kills;
mod mock;
mod pairing;
mod privacy;
mod session;
mod settings;
mod site;
mod snapshot;
mod time;
mod tracker;
mod update;

#[cfg(windows)]
mod icon_draw;
#[cfg(windows)]
mod secret;
#[cfg(windows)]
mod tray;
#[cfg(windows)]
mod winconsole;

#[cfg(test)]
mod test_site;

use std::process::ExitCode;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    update::remove_leftovers();

    #[cfg(windows)]
    match args.first().map(String::as_str) {
        None | Some("tray") => return tray::main(),
        Some("quit") => return if tray::quit_running_copy() { ExitCode::SUCCESS } else { ExitCode::FAILURE },
        Some(_) => {}
    }
    #[cfg(windows)]
    let console = winconsole::attach();

    let result = runtime().block_on(cli::run(&args));
    if let Err(message) = &result {
        eprintln!("{message}");
    }
    #[cfg(windows)]
    console.finish();
    if result.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Runtime::new().expect("the system can start threads")
}

/// A new, empty folder for one test.
#[cfg(test)]
fn test_folder(name: &str) -> std::path::PathBuf {
    let folder = std::env::temp_dir().join(format!("cml-companion-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}
