//! The commands, for a Command Prompt or a terminal. The tray app doesn't need them.

use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use sc_telemetry_client::Passphrase;
use serde_json::json;
use zeroize::Zeroizing;

use crate::config::{self, Config};
use crate::edge::{self, Stage};
use crate::privacy::Privacy;
use crate::session::{self, Control, End, Game, Note, Sink, GAME_ADDRESS};
use crate::settings::ShareMode;
use crate::site::{http_client, Site};
use crate::tracker::Tracker;
use crate::{address, blueprints, mock, pairing, secret, time, update, VERSION};

#[cfg(windows)]
const HOW_TO_START: &str = "Double-click cml-companion.exe (no arguments) to run it in the system tray.";
#[cfg(target_os = "linux")]
const HOW_TO_START: &str = "\
Start it without arguments, or from your list of apps, to run it in the system tray.

  cml-companion install                           add it to your apps and start it when you sign in
  cml-companion uninstall [--settings]            remove it (--settings also deletes your settings)";

const HELP: &str = "\
  cml-companion pair [--site https://cml.tools]   link this PC to your CML.tools account
  cml-companion run [--game 127.0.0.1:2942]       read telemetry and upload while you play
  cml-companion run --edge                        the same, with your Edge screen on cml.tools while it runs
  cml-companion run --mock <RSI handle>           send a short made-up test flight to your own account
  cml-companion blueprints [--folder <LIVE folder>] [--any-language | --english-only]
                                                  add the blueprints in your Game.log to CML.tools
  cml-companion status                            show settings and what the server allows
  cml-companion unpair                            forget this PC's token (also closes the tray app)
  cml-companion update [--yes]                    check CML.tools for a newer app (--yes installs it)
  cml-companion tray                              start the tray app
  cml-companion quit                              close the running tray app
  cml-companion mock-payloads [<RSI handle>]      print what the test flight would send, without sending it

run takes the game passphrase from CML_TELEMETRY_PASSPHRASE if that is set, and asks for it otherwise.";

/// Runs one command. `args` holds the command and what follows it.
pub async fn run(args: &[String]) -> Result<(), String> {
    let command = args.first().map_or("help", String::as_str);
    match command {
        "pair" => pair(args).await,
        "run" => run_session(args).await,
        "status" => status().await,
        "blueprints" => import_blueprints(args).await,
        "unpair" => unpair(),
        "update" => update_app(args).await,
        #[cfg(target_os = "linux")]
        "install" => crate::linux::install_command(),
        #[cfg(target_os = "linux")]
        "uninstall" => crate::linux::uninstall_command(has(args, "--settings")),
        "mock-payloads" => {
            print_mock_payloads(args.get(1).map_or("TestPilot", String::as_str));
            Ok(())
        }
        "help" | "--help" | "-h" | "/?" => {
            println!(
                "CML Companion {VERSION}\n\n{HOW_TO_START}\n\n{HELP}\n\nSettings file: {}",
                config::path().display()
            );
            Ok(())
        }
        _ => Err(format!("Unknown command: {command}. Run  cml-companion help  for the list.")),
    }
}

/// The value after `name`, e.g. the address after `--site`.
fn value_of<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    let i = args.iter().position(|arg| arg == name)?;
    args.get(i + 1).map(String::as_str)
}

fn has(args: &[String], name: &str) -> bool {
    args.iter().any(|arg| arg == name)
}

fn paired_config() -> Result<Config, String> {
    let config = config::load();
    match config.token {
        Some(_) => Ok(config),
        None => Err("This PC is not paired yet. Run  cml-companion pair  first.".into()),
    }
}

async fn pair(args: &[String]) -> Result<(), String> {
    let mut config = config::load();
    if let Some(site) = value_of(args, "--site") {
        if !address::site_allowed(site) {
            return Err("The site address must start with https://".into());
        }
        site.clone_into(&mut config.site);
    }
    let site = Site::new(&config);
    let code = pairing::start(&site).await?;
    println!("\n  Your pairing code:   {}\n", code.spaced());
    println!("  1. Open {} and sign in with Discord.", code.url);
    println!("  2. Read what is shared, type the code, tick the box and press Pair this PC.");
    println!("  The code works for 10 minutes. Waiting...\n");
    let name = pairing::wait(&site, &code, &AtomicBool::new(false)).await?;
    println!("Paired as {name}. Start sharing with:  cml-companion run");
    Ok(())
}

fn unpair() -> Result<(), String> {
    // A running copy holds the token in memory.
    if !crate::screen::quit_running_copy() {
        return Err(
            "CML Companion is still running. Quit it from the tray menu, or stop  cml-companion run  first.".into()
        );
    }
    secret::forget();
    config::forget_member().map_err(|e| format!("Could not save: {e}"))?;
    println!("This PC's token and saved passphrase are deleted.");
    println!("To remove the PC on the site too, press Unpair on My profile.");
    Ok(())
}

async fn status() -> Result<(), String> {
    let config = config::load();
    println!("CML Companion {VERSION}");
    println!("Site:       {}", config.site);
    println!("Paired:     {}", if config.token.is_some() { "yes" } else { "no" });
    println!("SC handle:  {}", config.sc_handle.as_deref().unwrap_or("-"));
    println!("Paused:     {}", if config.paused { "yes" } else { "no" });
    if config.token.is_none() {
        return Ok(());
    }
    let settings = Site::new(&config).settings().await.map_err(|e| format!("Could not read your settings: {e}."))?;
    let on = |on| if on { "on" } else { "off" };
    let mode = match settings.share_mode {
        ShareMode::Always => "whenever you are in game",
        ShareMode::DuringOps => "only during ops",
        ShareMode::Unknown => "unknown",
    };
    println!("Uploads:    {} on the server", on(settings.uploads_enabled));
    println!("Sharing:    {} ({mode})", on(settings.sharing));
    println!("Location:   {}", on(settings.share_location));
    println!("Health:     {}", on(settings.share_vitals));
    println!("CrimeStat:  {}", on(settings.share_crime_stat));
    println!("Kill feed:  {}", on(settings.import_kills));
    println!("Blueprints: {}", on(settings.import_blueprints));
    println!("Live op:    {}", settings.live_op.as_deref().unwrap_or("none"));
    let summary =
        if config.paused { "Sharing is paused on this PC. No game data is sent." } else { settings.summary() };
    println!("\n{summary}");
    Ok(())
}

async fn import_blueprints(args: &[String]) -> Result<(), String> {
    let mut config = paired_config()?;
    if has(args, "--any-language") {
        config.any_language = true;
    } else if has(args, "--english-only") {
        config.any_language = false;
    }
    let result = blueprints::import(config, value_of(args, "--folder"), &|line| println!("{line}")).await?;
    println!("{result}");
    Ok(())
}

/// Says whether the site has a newer app. With `--yes` it downloads, checks and installs it.
async fn update_app(args: &[String]) -> Result<(), String> {
    let site = config::load().site;
    let client = http_client();
    let latest = update::check(&client, &site).await.map_err(|e| format!("Could not check for updates: {e}"))?;
    let Some(latest) = latest else {
        println!("CML Companion {VERSION} is up to date.");
        return Ok(());
    };
    println!("CML Companion {} is available (you have {VERSION}).", latest.version);
    if !latest.notes.is_empty() {
        println!("{}", latest.notes);
    }
    if !has(args, "--yes") {
        println!("To download it from {site} and install it, run: cml-companion update --yes");
        return Ok(());
    }
    let exe = std::env::current_exe().map_err(|e| format!("Could not find the app file: {e}"))?;
    let new = update::download(&client, &site, &latest, &exe).await?;
    update::install(&latest, &exe, &new)?;
    println!("Updated to {}. Start the app again to use it.", latest.version);
    Ok(())
}

async fn run_session(args: &[String]) -> Result<(), String> {
    let config = paired_config()?;
    if config.paused {
        return Err("Sharing is paused on this PC. Choose Resume sharing in the tray menu first.".into());
    }
    // One copy at a time: this one could not know about Pause or Unpair in the tray menu.
    let Some(_only_copy) = crate::screen::OnlyCopy::claim() else {
        return Err("CML Companion is running already. Quit it from the tray menu first.".into());
    };
    let stage = Arc::new(Stage::default());
    let _edge = if has(args, "--edge") { Some(start_edge(&config, &stage)) } else { None };
    let control = Arc::new(Control::new(false, stage));
    let stop = control.clone();
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            stop.stop();
        }
    });
    let out: Sink = Arc::new(|note| match note {
        Note::Say(line) => println!("{line}"),
        Note::Danger(danger) => println!("{} on your game server. {}", danger.what, danger.about()),
        Note::Warning(warning) => println!("{} {}", warning.title, warning.text),
        _ => {}
    });
    let end = if let Some(handle) = value_of(args, "--mock") {
        run_mock(handle, config, control, out).await?
    } else {
        let address = value_of(args, "--game").unwrap_or(GAME_ADDRESS).to_owned();
        if !address::game_allowed(&address) {
            return Err(format!(
                "--game must be an address on this PC, such as {GAME_ADDRESS}. The passphrase goes nowhere else."
            ));
        }
        let passphrase = std::env::var("CML_TELEMETRY_PASSPHRASE").map_or_else(|_| ask_passphrase(), Zeroizing::new);
        let passphrase = Passphrase::parse(&passphrase).map_err(|e| format!("That passphrase is not valid: {e}"))?;
        println!("Reading telemetry from {address}. Press Ctrl+C to stop.");
        session::run(config, Game { address, passphrase, mock: false }, control, out).await
    };
    match end {
        End::Stopped | End::TestFlightDone => Ok(()),
        End::Refused => Err("The game refused the passphrase. Copy it again from the game options and restart.".into()),
        End::Lost => Err("Reading the game stopped unexpectedly. Start again.".into()),
    }
}

/// Keeps the way to the Edge screen open until the result is dropped. Uses the member's own link, or a new one if they have
/// none.
fn start_edge(config: &Config, stage: &Arc<Stage>) -> tokio::task::JoinSet<()> {
    let key = config.edge_key.clone().unwrap_or_else(edge::new_key);
    println!("Your Edge screen: {}", edge::link(&config.site, &key));
    println!("Whoever has this link can see your readings and press your buttons, so keep it to yourself.");
    let mut task = tokio::task::JoinSet::new();
    task.spawn(edge::keep_open(stage.clone(), key, config.clone(), |problem| println!("Edge screen: {problem}")));
    task
}

/// Starts a small game stand-in on this PC, which plays the scripted test flight.
#[cfg(feature = "mock")]
async fn run_mock(handle: &str, config: Config, control: Arc<Control>, out: Sink) -> Result<End, String> {
    let server = mock::start(handle).await;
    let passphrase = Passphrase::parse(mock::PASSPHRASE).map_err(|e| e.to_string())?;
    let game = Game { address: server.addr().to_string(), passphrase, mock: true };
    Ok(session::run(config, game, control, out).await)
}

#[cfg(not(feature = "mock"))]
#[allow(clippy::unused_async)]
async fn run_mock(_: &str, _: Config, _: Arc<Control>, _: Sink) -> Result<End, String> {
    Err("This build has no --mock support.".into())
}

#[cfg(target_os = "linux")]
fn ask_passphrase() -> Zeroizing<String> {
    println!("Paste the Game Telemetry passphrase from Star Citizen");
    println!("(Options > Comms, FOIP, VR & Head Tracking). It is kept in memory only.");
    rpassword::prompt_password("Passphrase: ").unwrap_or_default().into()
}

/// The Command Prompt keeps reading the keyboard while this windowed program runs, so the passphrase is asked for in a
/// small window.
#[cfg(windows)]
fn ask_passphrase() -> Zeroizing<String> {
    println!("Paste the Game Telemetry passphrase in the window that opened. It is kept in memory only.");
    crate::tray::ask_passphrase().unwrap_or_default()
}

/// Prints the telemetry uploads of the test flight, one JSON per line, with location and health on. Handy to see what is
/// sent, and to test a server.
fn print_mock_payloads(handle: &str) {
    const FRAMES_PER_UPLOAD: usize = 10;
    // The flight starts a minute ago, so that all of it is in the past.
    let frames = mock::frames(handle, time::now_ms() - 60_000);
    let mut tracker = Tracker::new();
    tracker.set_privacy(Privacy { location: true, vitals: true, crime_stat: true });
    for part in frames.chunks(FRAMES_PER_UPLOAD) {
        let events: Vec<_> = part.iter().flat_map(|frame| tracker.absorb(frame)).collect();
        println!(
            "{}",
            json!({ "player_name": tracker.player_name(), "events": events, "snapshot": tracker.snapshot() })
        );
    }
}
