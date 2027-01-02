//! CML Companion reads Star Citizen's official game telemetry on the player's own PC. Once the member has paired the
//! app with their CML.tools account and turned sharing on, it uploads their ship, seat and status, and, only if they
//! allow it, their location, health and CrimeStat. README.md lists everything that it sends.
//!
//! It never reads game memory, never uploads the aUEC balance, and never asks for the RSI password. The Game Telemetry
//! passphrase only goes to the game on this PC. It only presses a game action when the member touches a button on their
//! own Edge screen, which is off until they turn it on. One tap there can also type `/showlocation` in the game's chat.
//!
//! Where to start reading:
//! - `Settings::may_send` in settings.rs says whether the member's settings allow telemetry.
//! - `Session::may_send` in session/mod.rs adds Pause and the age of those settings. `Session::upload` asks it, and sends
//!   the ordinary uploads.
//! - live/mod.rs sends readings in real time while somebody has them open. `Watcher::allowed` asks the same for each one.
//! - edge/mod.rs is the Edge screen. edge/relay.rs is the only place that sends to it, closed with the member's own key, and
//!   `Stage::press` the only place that presses a game action.
//! - chat/typing.rs is the only place that presses keys.
//! - privacy.rs takes out what the member keeps on their PC.
//!
//! Starting the app without arguments (a double-click, the list of apps, or the start at sign-in) runs it in the system
//! tray: tray/ on Windows, linux/ on Linux, and desktop/ for what both share. With a command it works from a Command Prompt
//! or a terminal; see cli.rs.

// No console window after a double-click. Commands attach to the Command Prompt instead (winconsole.rs).
#![cfg_attr(windows, windows_subsystem = "windows")]

mod address;
mod blueprints;
mod chat;
mod cli;
mod config;
mod desktop;
mod edge;
mod gamelog;
mod here;
mod icon_draw;
mod kills;
mod live;
mod mock;
mod pairing;
mod party;
#[cfg(target_os = "linux")]
mod prefixes;
mod priority;
mod privacy;
mod secret;
mod session;
mod settings;
mod site;
mod snapshot;
mod time;
mod tracker;
mod update;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod tray;
#[cfg(windows)]
mod winconsole;

/// The part that talks to the desktop. Both offer `OnlyCopy` and `quit_running_copy`.
#[cfg(target_os = "linux")]
use linux as screen;
#[cfg(windows)]
use tray as screen;

#[cfg(not(any(windows, target_os = "linux")))]
compile_error!("CML Companion runs on Windows and Linux.");

#[cfg(test)]
mod test_site;

use std::process::ExitCode;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();

    #[cfg(windows)]
    match args.first().map(String::as_str) {
        None | Some("tray") => return tray::main(),
        Some(_) => {}
    }
    #[cfg(target_os = "linux")]
    match args.first().map(String::as_str) {
        // Without a desktop, for example over SSH, it shows the help instead.
        None if linux::has_desktop() => return linux::main(false),
        Some("tray") => return linux::main(args.iter().any(|arg| arg == "--background")),
        _ => {}
    }
    if args.first().is_some_and(|command| command == "quit") {
        return if screen::quit_running_copy() { ExitCode::SUCCESS } else { ExitCode::FAILURE };
    }
    #[cfg(windows)]
    let console = winconsole::attach();

    let runtime = runtime();
    let result = runtime.block_on(cli::run(&args));
    // Don't wait for a read of the game logs that is still going on.
    runtime.shutdown_background();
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

/// Two threads are plenty for one frame every 50 ms and an upload every few seconds. The default is one for each core.
fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .on_thread_start(priority::below_normal)
        .enable_all()
        .build()
        .expect("the system can start threads")
}

/// A new, empty folder for one test.
#[cfg(test)]
fn test_folder(name: &str) -> std::path::PathBuf {
    let folder = std::env::temp_dir().join(format!("cml-companion-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}
