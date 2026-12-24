//! CML Companion
//!
//! Reads Star Citizen's official game telemetry (CIG's Telemetry API, 127.0.0.1:2942) on the
//! player's own PC and, once the member has paired the app with their CML.tools account and
//! turned sharing on, uploads game data to CML.tools: ship, seat, crew role, hull, shields,
//! alive/downed/dead, the rest of the game's telemetry frame (see full.rs), and (only if the member
//! allows it on CML.tools) location names and health. PRIVACY.md lists every field.
//!
//! It never reads game memory, never calls TriggerGameAction, never reads or sends aUEC or
//! CrimeStat, and never asks for the RSI password. The Game Telemetry passphrase only goes to the
//! game on this PC. The tray app saves it encrypted for the Windows account (see secret.rs); the
//! command-line `run` keeps it in memory only.
//!
//! Nothing about the game is sent unless the member's CML.tools settings say so: see `may_send`.
//!
//! On Windows, starting it with no arguments (double-click, or Start with Windows) runs it in the
//! system tray: it pairs this PC, asks for the passphrase, then shares in the background. Right-click
//! the tray icon for status, Pause sharing, blueprint import, Start with Windows, Unpair and Quit.
//!
//! Commands (from a Command Prompt; they work the same as before):
//!   cml-companion pair   [--site https://cml.tools]   link this PC to your CML.tools account
//!   cml-companion run    [--game 127.0.0.1:2942]      read telemetry and upload while you play
//!   cml-companion run --mock <RSI handle>            replay a short scripted flight (no game needed)
//!   cml-companion blueprints [--folder <LIVE folder>] [--any-language]
//!                                                     add the blueprints in your Game.log to CML.tools
//!   cml-companion status                              show settings and what the server allows
//!   cml-companion unpair                              forget this PC's token
//!   cml-companion tray                                (Windows) start the tray app
//!
//! Blueprint import reads Game.log, a text file the game writes for you. It only sends blueprint
//! names, and only when "Let CML Companion add blueprints from my game log" is on in My profile.

// No console window when double-clicked; CLI commands attach to the Command Prompt instead.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod full;
mod gamelog;
mod kills;
mod mock;
#[cfg(windows)]
mod secret;
mod track;
mod update;

#[cfg(windows)]
mod icon_draw;
#[cfg(windows)]
mod tray;
#[cfg(windows)]
mod winconsole;

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use sc_telemetry_client::{stream, ConnectionStatus, Passphrase};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const DEFAULT_SITE: &str = "https://cml.tools";
const DEFAULT_GAME: &str = "127.0.0.1:2942";
const MAX_QUEUE: usize = 2000;
/// After an important change (seat, ship, downed, death...), upload about this soon...
const EARLY_DELAY: Duration = Duration::from_secs(1);
/// ...but never sooner than this after the previous upload.
const MIN_UPLOAD_GAP: Duration = Duration::from_secs(2);

/// The server's `upload_interval_s` (10 during ops, 20 otherwise), kept within 5..300 s.
fn upload_interval(server: &Value) -> u64 {
    server["upload_interval_s"].as_u64().unwrap_or(60).clamp(5, 300)
}

/// When to upload after an important change: about 1 s from now (a seat and its ship name can
/// arrive a frame apart, so they go together), not sooner than 2 s after the last upload, and
/// never later than the upload already planned.
fn early_deadline(now: tokio::time::Instant, last_upload: tokio::time::Instant, planned: tokio::time::Instant) -> tokio::time::Instant {
    (now + EARLY_DELAY).max(last_upload + MIN_UPLOAD_GAP).min(planned)
}

#[derive(Serialize, Deserialize, Default, Clone)]
struct Config {
    site: String,
    token: Option<String>,
    sc_handle: Option<String>,
    /// Folder that holds Game.log (e.g. ...\StarCitizen\LIVE), if not in a usual place.
    #[serde(default)]
    game_folder: Option<String>,
    /// Count blueprint notifications in other game languages (catalog matches only).
    #[serde(default)]
    any_language: bool,
    /// Install updates by themselves (0.5.1). None (not set) means on; the tray menu turns it off.
    #[serde(default)]
    auto_update: Option<bool>,
    /// "Pause sharing" in the tray menu. Kept here so a restart, or an update that restarts the app, stays paused.
    #[serde(default)]
    paused: bool,
}

fn config_path() -> PathBuf {
    let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    base.join("CML Companion").join("config.json")
}

fn load_config() -> Config {
    let mut c: Config = std::fs::read_to_string(config_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    if !update::site_ok(&c.site) {
        // Empty, or an address without https: use the normal site. The token belonged to the other one.
        if !c.site.is_empty() {
            c.token = None;
        }
        c.site = DEFAULT_SITE.to_owned();
    }
    c
}

fn save_config(c: &Config) -> std::io::Result<()> {
    let p = config_path();
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&p, serde_json::to_string_pretty(c).unwrap_or_default())?;
    // The file holds this PC's upload token. On Windows, %APPDATA% is already private to the account.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

/// Changes the settings file starting from what is on disk now, so two tasks can't undo each other's
/// changes (an import that finishes after Unpair must not bring the token back).
fn update_config(change: impl FnOnce(&mut Config)) -> std::io::Result<()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut c = load_config();
    change(&mut c);
    save_config(&c)
}

/// Unpair: removes the token, the handle, the saved passphrase and the unread kill lines from this PC.
fn forget_member() -> std::io::Result<()> {
    #[cfg(windows)]
    secret::forget();
    let _ = std::fs::remove_file(kills::unread_path());
    update_config(|c| {
        c.token = None;
        c.sc_handle = None;
        c.paused = false;
    })
}

/// The only addresses the passphrase may go to: the game on this PC.
fn game_ok(addr: &str) -> bool {
    let u = if addr.contains("://") { addr.to_owned() } else { format!("http://{addr}") };
    reqwest::Url::parse(&u).is_ok_and(|u| update::is_this_pc(&u))
}

fn arg_value(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

fn device_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "PC".to_owned())
        .chars()
        .take(64)
        .collect()
}

fn http() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .user_agent(format!("CML-Companion/{VERSION}"))
        // Never follow a redirect: what the app sends goes to the site it is paired with, or nowhere.
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("http client")
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("tokio runtime")
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    update::clean_old();

    // Windows: no arguments (double-click, Start with Windows) or `tray` runs the tray app.
    #[cfg(windows)]
    if args.len() <= 1 || args[1] == "tray" {
        std::process::exit(tray::main());
    }
    #[cfg(windows)]
    if args[1] == "quit" {
        std::process::exit(if tray::ask_running_to_quit() { 0 } else { 1 });
    }
    #[cfg(windows)]
    let console = winconsole::attach();

    let cmd = args.get(1).map(String::as_str).unwrap_or("help");
    let code = runtime().block_on(async {
        match cmd {
            "pair" => pair(&args).await,
            "run" => run(&args).await,
            "status" => status().await,
            "blueprints" => blueprints(&args).await,
            "unpair" => unpair(),
            "update" => update_cmd(&args).await,
            // Prints the upload bodies the scripted test flight produces, one JSON per line (for server tests).
            "mock-payloads" => mock_payloads(args.get(2).map(String::as_str).unwrap_or("TestPilot")),
            _ => help(),
        }
    });
    #[cfg(windows)]
    console.finish();
    std::process::exit(code);
}

fn help() -> i32 {
    println!("CML Companion {VERSION}\n");
    #[cfg(windows)]
    println!("  Double-click cml-companion.exe (no arguments) to run it in the system tray.\n");
    println!("  cml-companion pair [--site https://cml.tools]   link this PC to your CML.tools account");
    println!("  cml-companion run [--game 127.0.0.1:2942]      read telemetry and upload while you play");
    println!("  cml-companion run --mock <RSI handle>          replay a short test flight, no game needed");
    println!("  cml-companion blueprints [--folder <path>] [--any-language]");
    println!("                                                 add the blueprints in your Game.log to CML.tools");
    println!("  cml-companion status                           show settings and what the server allows");
    println!("  cml-companion unpair                           forget this PC's token");
    println!("  cml-companion quit                             close the running tray app (used by the installer)");
    println!("  cml-companion update [--yes]                   check CML.tools for a newer app (--yes installs it)");
    #[cfg(windows)]
    println!("  cml-companion tray                             start the tray app");
    println!("\nSettings file: {}", config_path().display());
    0
}

/// `update`: says whether the site has a newer app; with --yes downloads, checks and puts it in place.
async fn update_cmd(args: &[String]) -> i32 {
    let cfg = load_config();
    let client = http();
    let l = match update::check(&client, &cfg.site).await {
        Ok(Some(l)) => l,
        Ok(None) => { println!("CML Companion {VERSION} is up to date."); return 0; }
        Err(e) => { eprintln!("Could not check for updates: {e}"); return 1; }
    };
    println!("CML Companion {} is available (you have {VERSION}).", l.version);
    if !l.notes.is_empty() { println!("{}", l.notes); }
    if !args.iter().any(|a| a == "--yes") {
        println!("To download it from {} and install it, run: cml-companion update --yes", cfg.site);
        return 0;
    }
    let exe = match std::env::current_exe() { Ok(p) => p, Err(e) => { eprintln!("Could not find the app file: {e}"); return 1; } };
    let new = match update::download(&client, &cfg.site, &l, &exe).await { Ok(p) => p, Err(e) => { eprintln!("{e}"); return 1; } };
    if let Err(e) = update::swap(&exe, &new) { eprintln!("{e}"); return 1; }
    println!("Updated to {}. Start the app again to use it.", l.version);
    0
}

// ---------------------------------------------------------------------------------------------
// Pairing (used by `pair` and by the tray's pairing window)
// ---------------------------------------------------------------------------------------------

struct PairCode {
    /// 8 letters, e.g. ABCDEFGH.
    code: String,
    secret: String,
    url: String,
}

async fn pair_start(client: &reqwest::Client, cfg: &Config) -> Result<PairCode, String> {
    let start: Value = match client
        .post(format!("{}/api/companion/pair/start", cfg.site))
        .json(&json!({ "device_name": device_name(), "app_version": VERSION }))
        .send()
        .await
    {
        Ok(r) => r.json().await.unwrap_or(Value::Null),
        Err(e) => return Err(format!("Could not reach {}: {e}", cfg.site)),
    };
    let (Some(code), Some(secret)) = (start["code"].as_str(), start["poll_secret"].as_str()) else {
        return Err(format!("The site did not give a pairing code: {start}"));
    };
    if code.len() < 8 || !code.is_char_boundary(4) {
        return Err(format!("The site gave an unexpected pairing code: {code}"));
    }
    // Only follow a pairing link on the same site.
    let url = start["pair_url"]
        .as_str()
        .filter(|u| u.starts_with(&format!("{}/", cfg.site)))
        .map(str::to_owned)
        .unwrap_or_else(|| format!("{}/pair", cfg.site));
    Ok(PairCode { code: code.to_owned(), secret: secret.to_owned(), url })
}

/// Polls until the member types the code on the site. Saves the token. Returns their handle.
async fn pair_wait(client: &reqwest::Client, cfg: &mut Config, pc: &PairCode, cancel: &AtomicBool) -> Result<String, String> {
    for _ in 0..200 {
        tokio::time::sleep(Duration::from_secs(3)).await;
        if cancel.load(Ordering::SeqCst) {
            return Err("Pairing cancelled.".into());
        }
        let r = client
            .post(format!("{}/api/companion/pair/poll", cfg.site))
            .json(&json!({ "code": pc.code, "poll_secret": pc.secret }))
            .send()
            .await;
        let Ok(r) = r else { continue };
        let st = r.status();
        let v: Value = r.json().await.unwrap_or(Value::Null);
        if v["status"] == "paired" {
            cfg.token = v["token"].as_str().map(str::to_owned);
            cfg.sc_handle = v["sc_handle"].as_str().map(str::to_owned);
            let saved = update_config(|c| {
                c.site = cfg.site.clone();
                c.token = cfg.token.clone();
                c.sc_handle = cfg.sc_handle.clone();
            });
            if let Err(e) = saved {
                return Err(format!("Paired, but could not save the settings file: {e}"));
            }
            return Ok(v["handle"].as_str().unwrap_or("?").to_owned());
        }
        if st.as_u16() == 410 || st.as_u16() == 404 {
            return Err("The code expired or was already used. Start pairing again.".into());
        }
    }
    Err("Timed out waiting for the code to be entered.".into())
}

async fn pair(args: &[String]) -> i32 {
    let mut cfg = load_config();
    if let Some(site) = arg_value(args, "--site") {
        if !update::site_ok(&site) {
            eprintln!("The site address must start with https://");
            return 1;
        }
        cfg.site = site.trim_end_matches('/').to_owned();
    }
    let client = http();
    let pc = match pair_start(&client, &cfg).await {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    println!("\n  Your pairing code:   {}  {}\n", &pc.code[..4], &pc.code[4..]);
    println!("  1. Open {} and sign in with Discord.", pc.url);
    println!("  2. Read what is shared, type the code, tick the box and press Pair this PC.");
    println!("  The code works for 10 minutes. Waiting...\n");
    match pair_wait(&client, &mut cfg, &pc, &AtomicBool::new(false)).await {
        Ok(handle) => {
            println!("Paired as {handle}. Start sharing with:  cml-companion run");
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

fn unpair() -> i32 {
    match forget_member() {
        Ok(()) => {
            println!("This PC's token and saved passphrase are deleted. To remove the PC on the site too, press Unpair on My profile.");
            0
        }
        Err(e) => {
            eprintln!("Could not save: {e}");
            1
        }
    }
}

async fn fetch_server_config(client: &reqwest::Client, cfg: &Config) -> Result<Value, String> {
    let token = cfg.token.as_deref().ok_or("not paired")?;
    let r = client
        .get(format!("{}/api/companion/config", cfg.site))
        .bearer_auth(token)
        .header("x-cml-companion-version", VERSION)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if r.status().as_u16() == 401 {
        return Err("this PC is not paired any more (unpaired on the site?). Run  cml-companion pair".into());
    }
    r.json().await.map_err(|e| e.to_string())
}

async fn status() -> i32 {
    let cfg = load_config();
    println!("CML Companion {VERSION}");
    println!("Site:      {}", cfg.site);
    println!("Paired:    {}", if cfg.token.is_some() { "yes" } else { "no" });
    println!("SC handle: {}", cfg.sc_handle.as_deref().unwrap_or("-"));
    if cfg.token.is_some() {
        match fetch_server_config(&http(), &cfg).await {
            Ok(v) => {
                println!("Server:    uploads {} · sharing {} ({}) · location {} · health {} · live op: {}",
                    if v["uploads_enabled"] == true { "ON" } else { "OFF" },
                    if v["sharing"] == true { "on" } else { "off" },
                    v["share_mode"].as_str().unwrap_or("?"),
                    if v["share_location"] == true { "on" } else { "off" },
                    if v["share_vitals"] == true { "on" } else { "off" },
                    v["live_op"]["name"].as_str().unwrap_or("none"));
                println!("Blueprints from game log: {}", if v["import_blueprints"] == true { "on" } else { "off (turn it on under Items I can craft on My profile)" });
            }
            Err(e) => println!("Server:    {e}"),
        }
    }
    0
}

// ---------------------------------------------------------------------------------------------
// The run loop (used by `run` and by the tray)
// ---------------------------------------------------------------------------------------------

/// The link to the game, as the tray shows it.
#[derive(Clone, Debug, PartialEq)]
pub enum GameLink {
    Waiting(Option<String>),
    Connected,
    Refused,
}

/// What the run loop reports. The CLI prints `Say`/`Warn`; the tray also uses the rest.
pub enum Note {
    Say(String),
    Warn(String),
    Game(GameLink),
    /// The member's settings from CML.tools (`/api/companion/config`), or Null if unreadable.
    Server(Value),
    /// The member's settings could not be read this time (not printed by the CLI).
    ServerError(String),
    /// After an upload attempt: whether something was accepted by the site.
    Sent { ok: bool },
}

pub type Sink = Arc<dyn Fn(Note) + Send + Sync>;

/// Lets the caller stop or pause the loop. Call `wake()` after changing a flag.
#[derive(Default)]
pub struct Control {
    pub stop: AtomicBool,
    pub paused: AtomicBool,
    wake: tokio::sync::Notify,
}

impl Control {
    pub fn new(paused: bool) -> Self {
        let c = Control::default();
        c.paused.store(paused, Ordering::SeqCst);
        c
    }
    pub fn wake(&self) {
        self.wake.notify_one();
    }
    pub fn request_stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
        self.wake();
    }
    pub fn set_paused(&self, p: bool) {
        self.paused.store(p, Ordering::SeqCst);
        self.wake();
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RunEnd {
    /// Stopped by the caller (Ctrl+C, Quit, Unpair).
    Stopped,
    /// The game refused the passphrase.
    Refused,
    /// The scripted mock flight is over.
    MockDone,
    /// The telemetry task went away.
    Lost,
}

pub struct RunOpts {
    pub addr: String,
    pub passphrase: Option<Passphrase>,
    pub mock: bool,
}

async fn run(args: &[String]) -> i32 {
    let cfg = load_config();
    if cfg.token.is_none() {
        eprintln!("This PC is not paired yet. Run  cml-companion pair  first.");
        return 1;
    }
    let mock_handle = arg_value(args, "--mock");

    // The fake game, for testing without Star Citizen.
    #[cfg(feature = "mock")]
    let _mock = match &mock_handle {
        Some(h) => Some(mock::start(h).await),
        None => None,
    };
    #[cfg(not(feature = "mock"))]
    if mock_handle.is_some() {
        eprintln!("This build has no --mock support.");
        return 1;
    }

    let (addr, pass_text) = match &mock_handle {
        #[cfg(feature = "mock")]
        Some(_) => (_mock.as_ref().map(|m| m.addr().to_string()).unwrap_or_default(), "mock".to_owned()),
        _ => {
            let addr = arg_value(args, "--game").unwrap_or_else(|| DEFAULT_GAME.to_owned());
            if !game_ok(&addr) {
                eprintln!("--game must be an address on this PC, such as {DEFAULT_GAME}. The passphrase is never sent anywhere else.");
                return 1;
            }
            let p = std::env::var("CML_TELEMETRY_PASSPHRASE").ok().unwrap_or_else(ask_passphrase_cli);
            (addr, p)
        }
    };
    let passphrase = match Passphrase::parse(&pass_text) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("That passphrase is not valid: {e}");
            return 1;
        }
    };
    drop(pass_text);

    let ctl = Arc::new(Control::new(false));
    let c2 = ctl.clone();
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            c2.request_stop();
        }
    });
    let sink: Sink = Arc::new(|n| match n {
        Note::Say(s) => println!("{s}"),
        Note::Warn(s) => eprintln!("{s}"),
        _ => {}
    });
    let _ = run_loop(cfg, RunOpts { addr, passphrase, mock: mock_handle.is_some() }, ctl, sink).await;
    0
}

#[cfg(not(windows))]
fn ask_passphrase_cli() -> String {
    println!("Paste the Game Telemetry passphrase from Star Citizen");
    println!("(Options > Comms, FOIP, VR & Head Tracking). It is kept in memory only.");
    rpassword::prompt_password("Passphrase: ").unwrap_or_default()
}

/// On Windows the Command Prompt keeps reading the keyboard while this (windowed) program runs,
/// so the passphrase is asked for in a small window instead of on the console.
#[cfg(windows)]
fn ask_passphrase_cli() -> String {
    println!("Paste the Game Telemetry passphrase in the window that opened. It is kept in memory only.");
    tray::ask_passphrase_blocking().unwrap_or_default()
}

/// Reads telemetry and uploads until stopped. Everything the CLI used to print goes to `out`.
async fn run_loop(cfg: Config, opts: RunOpts, ctl: Arc<Control>, out: Sink) -> RunEnd {
    let client = http();
    let say = |s: String| out(Note::Say(s));
    let (senders, mut rx) = stream::channels();
    let task = stream::spawn(
        stream::Dial {
            addr: opts.addr.clone(),
            passphrase: opts.passphrase,
            after_rejection: false,
            // Retry quickly for a while: the tray often starts before the game does.
            fast_until: Some(tokio::time::Instant::now() + Duration::from_secs(120)),
        },
        senders,
    );
    say(format!("Reading telemetry from {}. Press Ctrl+C to stop.", opts.addr));
    out(Note::Game(GameLink::Waiting(None)));

    let mut server = fetch_server_config(&client, &cfg).await.unwrap_or(Value::Null);
    say(report_server(&server));
    out(Note::Server(server.clone()));
    let mut tracker = track::Tracker::new();
    let mut queue: Vec<Value> = Vec::new();
    let mut interval_s = upload_interval(&server);
    let mut next_upload = tokio::time::Instant::now() + Duration::from_secs(5);
    let mut last_upload = tokio::time::Instant::now();
    let mut next_config = tokio::time::Instant::now() + Duration::from_secs(60);
    let mut last_status = ConnectionStatus::disconnected();
    let mut last_notice = String::new();
    let mut last_report = report_server(&server);
    let mut bp = BlueprintWatch::new(&cfg);
    let mut next_bp = tokio::time::Instant::now() + Duration::from_secs(10);
    // 0.5.1: kills and deaths from Game.log, when the member turned it on (see kills.rs).
    let mut kw = kills::KillWatch::new(cfg.game_folder.as_deref());
    // Only deaths logged from now on: what is already in the log is from before the app was sharing.
    kw.skip();
    let mut next_kill = tokio::time::Instant::now() + Duration::from_secs(15);
    let mut was_paused = ctl.paused.load(Ordering::SeqCst);
    if was_paused {
        say("Sharing is paused on this PC. Nothing is sent.".into());
    }

    let end = loop {
        let paused = ctl.paused.load(Ordering::SeqCst);
        // The one gate for telemetry and kills: closed means they are not queued and not sent.
        let open = !paused && may_send(&server);
        tokio::select! {
            changed = rx.frames.changed() => {
                if changed.is_err() { break RunEnd::Lost; }
                let frame = rx.frames.borrow_and_update().clone();
                // While paused, frames are read and dropped: nothing is kept for later.
                if let (Some(f), false) = (frame, paused) {
                    let share_loc = server["share_location"] == true;
                    let share_vit = server["share_vitals"] == true;
                    // With sharing off, the newest state is kept in memory only, so that it is right when sharing starts.
                    for e in tracker.absorb(&f, share_loc) {
                        if open && queue.len() < MAX_QUEUE { queue.push(e); }
                    }
                    tracker.set_privacy(share_loc, share_vit);
                    // Seat, ship, downed, death, respawn, EVA or a big hull drop: send soon.
                    if open && tracker.wants_early_upload() {
                        next_upload = early_deadline(tokio::time::Instant::now(), last_upload, next_upload);
                    }
                }
            }
            changed = rx.status.changed() => {
                if changed.is_err() { break RunEnd::Lost; }
                let st = rx.status.borrow_and_update().clone();
                if st != last_status {
                    match &st {
                        ConnectionStatus::Connected => { say("Connected to the game.".into()); out(Note::Game(GameLink::Connected)); }
                        ConnectionStatus::Unauthenticated => {
                            out(Note::Warn("The game refused the passphrase. Copy it again from the game options and restart.".into()));
                            out(Note::Game(GameLink::Refused));
                            break RunEnd::Refused;
                        }
                        ConnectionStatus::Disconnected { last_error: Some(e) } => {
                            say(format!("Waiting for the game ({e})."));
                            out(Note::Game(GameLink::Waiting(Some(e.clone()))));
                        }
                        _ => out(Note::Game(GameLink::Waiting(None))),
                    }
                    last_status = st;
                }
            }
            _ = tokio::time::sleep_until(next_upload) => {
                next_upload = tokio::time::Instant::now() + Duration::from_secs(interval_s);
                if open {
                    last_upload = tokio::time::Instant::now();
                    let Answer { notice, ok, refused } = upload(&client, &cfg, &mut tracker, &mut queue).await;
                    // The site said no (sharing switched off, op over): read the settings again now, not in a minute.
                    if refused { next_config = tokio::time::Instant::now(); }
                    if !notice.is_empty() && notice != last_notice { say(notice.clone()); }
                    if !notice.is_empty() { out(Note::Sent { ok }); }
                    last_notice = notice;
                }
            }
            _ = tokio::time::sleep_until(next_config) => {
                match fetch_server_config(&client, &cfg).await {
                    Ok(v) => {
                        let was = may_send(&server);
                        server = v;
                        let report = report_server(&server);
                        if report != last_report { say(report.clone()); }
                        last_report = report;
                        if !may_send(&server) {
                            queue.clear();
                        } else if !was {
                            // Sharing starts now: time and places from before it are not sent.
                            tracker.sharing_starts();
                            kw.skip();
                        }
                        tracker.set_privacy(server["share_location"] == true, server["share_vitals"] == true);
                        if server["share_location"] != true { drop_locations(&mut queue); }
                        interval_s = upload_interval(&server);
                        // A shorter interval (an op just started) takes effect now, not after the old one.
                        next_upload = next_upload.min(last_upload + Duration::from_secs(interval_s));
                        out(Note::Server(server.clone()));
                    }
                    Err(e) => {
                        // Unpaired on the site: stop sending. Any other error keeps the settings read last.
                        if e.contains("not paired") {
                            server = Value::Null;
                            queue.clear();
                        }
                        out(Note::ServerError(e));
                    }
                }
                // While nothing may be sent, look more often, so sharing starts soon after an op does.
                next_config = tokio::time::Instant::now() + Duration::from_secs(if may_send(&server) { 60 } else { 20 });
            }
            _ = tokio::time::sleep_until(next_bp), if !opts.mock => {
                next_bp = tokio::time::Instant::now() + Duration::from_secs(60);
                if !paused && server["import_blueprints"] == true {
                    let n = bp.poll(&client, &cfg).await;
                    if !n.is_empty() { say(n); }
                }
            }
            _ = tokio::time::sleep_until(next_kill), if !opts.mock => {
                next_kill = tokio::time::Instant::now() + Duration::from_secs(15);
                if open && server["import_kills"] == true {
                    for e in kw.poll(server["share_location"] == true) {
                        if queue.len() < MAX_QUEUE { queue.push(e); }
                    }
                } else {
                    kw.skip();
                }
            }
            _ = ctl.wake.notified() => {
                if ctl.stop.load(Ordering::SeqCst) {
                    // Count the current seat time, unless sharing is paused or off (then nothing more is sent).
                    if !ctl.paused.load(Ordering::SeqCst) && may_send(&server) {
                        tracker.finish(&mut queue);
                        let _ = upload(&client, &cfg, &mut tracker, &mut queue).await;
                    }
                    say("Stopped.".into());
                    break RunEnd::Stopped;
                }
                let now_paused = ctl.paused.load(Ordering::SeqCst);
                if now_paused && !was_paused {
                    queue.clear();
                    say("Sharing paused on this PC. Nothing is sent until you resume.".into());
                } else if !now_paused && was_paused {
                    // Start fresh: nothing from the paused time is sent later.
                    tracker = track::Tracker::new();
                    bp.skip_new_lines();
                    kw.skip();
                    next_upload = tokio::time::Instant::now() + Duration::from_secs(5);
                    say("Sharing resumed.".into());
                }
                was_paused = now_paused;
            }
        }
        // In mock mode, stop once the scripted flight is over and uploaded.
        if opts.mock && tracker.mock_done() && queue.is_empty() {
            if open {
                tracker.finish(&mut queue);
                let a = upload(&client, &cfg, &mut tracker, &mut queue).await;
                if !a.notice.is_empty() { say(a.notice); out(Note::Sent { ok: a.ok }); }
            }
            say("Test flight finished.".into());
            break RunEnd::MockDone;
        }
    };
    task.abort();
    end
}

/// Whether the member's CML.tools settings allow sending telemetry right now: uploads are on for the site, the
/// member's sharing is on, and an op is live if they chose "only during ops". False when the settings could not
/// be read. The site checks the same things again.
fn may_send(server: &Value) -> bool {
    server["uploads_enabled"] == true
        && server["sharing"] == true
        && (server["share_mode"] == "always" || (server["share_mode"] == "ops" && server["live_op"].is_object()))
}

/// Takes places out of events that wait to be sent, for a member who just switched location off.
fn drop_locations(queue: &mut Vec<Value>) {
    queue.retain(|e| e["kind"] != "location_change");
    for e in queue {
        if let Some(o) = e.as_object_mut() { o.remove("location"); }
    }
}

fn report_server(v: &Value) -> String {
    if v.is_null() {
        "Could not read your CML.tools settings yet; will retry.".into()
    } else if v["uploads_enabled"] != true {
        "Uploads are switched off on the CML.tools server. Nothing is sent until an admin turns them on.".into()
    } else if v["sharing"] != true {
        "Sharing is off on your CML.tools profile. Nothing is sent.".into()
    } else if v["share_mode"] == "ops" && !v["live_op"].is_object() {
        "Sharing during live ops only. No op is live, so nothing is sent.".into()
    } else if v["share_mode"] == "ops" {
        "Sharing during live ops only. An op is live now.".into()
    } else {
        "Sharing whenever you are in game.".into()
    }
}

struct Answer {
    /// One line for the console; empty when there was nothing to send.
    notice: String,
    /// The site accepted something.
    ok: bool,
    /// The site refused because of the member's settings or because no op is live.
    refused: bool,
}

/// Sends queued events and the newest snapshot. Only call it when `may_send` is true.
async fn upload(client: &reqwest::Client, cfg: &Config, tracker: &mut track::Tracker, queue: &mut Vec<Value>) -> Answer {
    let none = || Answer { notice: String::new(), ok: false, refused: false };
    tracker.mark_uploaded();
    let snapshot = tracker.snapshot();
    if queue.is_empty() && snapshot.is_none() {
        return none();
    }
    let Some(player) = tracker.player_name() else { return none() };
    let sent = queue.len();
    let body = json!({ "player_name": player, "events": &queue[..], "snapshot": snapshot });
    let r = client
        .post(format!("{}/api/companion/ingest", cfg.site))
        .bearer_auth(cfg.token.as_deref().unwrap_or_default())
        .header("x-cml-companion-version", VERSION)
        .json(&body)
        .send()
        .await;
    match r {
        Ok(resp) => {
            let code = resp.status().as_u16();
            let v: Value = resp.json().await.unwrap_or(Value::Null);
            // Whatever the answer, these events have been offered once: drop them, never hoard them.
            queue.drain(..sent);
            let refused = matches!(code, 401 | 403 | 503) || v["reason"] == "no_live_op";
            let (notice, ok) = match code {
                200 if v["reason"] == "no_live_op" => ("No live op right now; sharing is set to ops only.".into(), false),
                200 => (format!("Uploaded {} event(s){}.", v["stored"].as_u64().unwrap_or(0), if v["snapshot"] == true { " and a snapshot" } else { "" }), true),
                503 => ("Uploads are switched off on the CML.tools server. It refused the last upload.".into(), false),
                403 => (format!("CML.tools refused the upload: {}", v["message"].as_str().unwrap_or("sharing is off")), false),
                409 => (format!("CML.tools refused the upload: {}", v["message"].as_str().unwrap_or("handle check failed")), false),
                401 => ("This PC is not paired any more. Run  cml-companion pair".into(), false),
                _ => (format!("Upload refused ({code})."), false),
            };
            Answer { notice, ok, refused }
        }
        // Network trouble: keep the queue and try again next time.
        Err(e) => Answer { notice: format!("Could not reach {} ({e}); will retry.", cfg.site), ok: false, refused: false },
    }
}

fn mock_payloads(handle: &str) -> i32 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
    // Start the flight 60 s ago so every timestamp is in the past.
    let frames = mock::frames(handle, now - 60_000);
    let mut t = track::Tracker::new();
    t.set_privacy(true, true);
    let mut batch = Vec::new();
    for (i, f) in frames.iter().enumerate() {
        batch.extend(t.absorb(f, true));
        if i % 10 == 9 || i + 1 == frames.len() {
            let body = json!({ "player_name": t.player_name(), "events": batch, "snapshot": t.snapshot() });
            println!("{body}");
            batch = Vec::new();
        }
    }
    0
}

// ---------------------------------------------------------------------------------------------
// Blueprint import from Game.log
// ---------------------------------------------------------------------------------------------

/// GET /api/companion/blueprints: whether import is on, and the catalog names (lower case).
async fn fetch_catalog(client: &reqwest::Client, cfg: &Config) -> Result<(bool, HashSet<String>), String> {
    let r = client
        .get(format!("{}/api/companion/blueprints", cfg.site))
        .bearer_auth(cfg.token.as_deref().unwrap_or_default())
        .header("x-cml-companion-version", VERSION)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if r.status().as_u16() == 401 {
        return Err("this PC is not paired any more. Run  cml-companion pair".into());
    }
    if r.status().as_u16() == 404 {
        return Err("this CML.tools site does not have blueprint import yet".into());
    }
    let v: Value = r.json().await.map_err(|e| e.to_string())?;
    let names = v["names"].as_array().map(|a| a.iter().filter_map(|n| n.as_str()).map(|s| s.to_lowercase()).collect()).unwrap_or_default();
    Ok((v["import_blueprints"] == true, names))
}

/// POST the names in batches. Returns (added, already had).
async fn send_blueprints(client: &reqwest::Client, cfg: &Config, found: &[gamelog::Found]) -> Result<(u64, u64), String> {
    let (mut added, mut already) = (0, 0);
    for chunk in found.chunks(500) {
        let items: Vec<Value> = chunk.iter().map(|f| json!({ "name": f.name, "en": f.en })).collect();
        let r = client
            .post(format!("{}/api/companion/blueprints", cfg.site))
            .bearer_auth(cfg.token.as_deref().unwrap_or_default())
            .header("x-cml-companion-version", VERSION)
            .json(&json!({ "items": items }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let code = r.status().as_u16();
        let v: Value = r.json().await.unwrap_or(Value::Null);
        match code {
            200 => {
                added += v["added"].as_u64().unwrap_or(0);
                already += v["already"].as_u64().unwrap_or(0);
            }
            403 => return Err("blueprint import is off on your CML.tools profile".into()),
            401 => return Err("this PC is not paired any more. Run  cml-companion pair".into()),
            _ => return Err(format!("the site refused the blueprints ({code})")),
        }
    }
    Ok((added, already))
}

/// One full read of Game.log and logbackups, sent to CML.tools. `say` gets progress lines.
/// Ok holds the closing message; Err a message for why nothing was sent.
async fn import_blueprints(client: &reqwest::Client, cfg: &mut Config, say: &(dyn Fn(String) + Sync)) -> Result<String, String> {
    if cfg.token.is_none() {
        return Err("This PC is not paired yet. Run  cml-companion pair  first.".into());
    }
    let (on, catalog) = fetch_catalog(client, cfg).await.map_err(|e| format!("Could not check your settings: {e}"))?;
    if !on {
        return Err("Blueprint import is off. On CML.tools, open My profile, go to Items I can craft,\n\
            tick \"Let CML Companion add blueprints from my game log\" and press Save. Then try again.".into());
    }
    let Some(folder) = gamelog::find_folder(cfg.game_folder.as_deref()) else {
        return Err("Could not find Game.log. Run this again with the folder that holds it, for example:\n  \
            cml-companion blueprints --folder \"C:\\Program Files\\Roberts Space Industries\\StarCitizen\\LIVE\"".into());
    };
    cfg.game_folder = Some(folder.display().to_string());
    let _ = update_config(|c| {
        c.game_folder = cfg.game_folder.clone();
        c.any_language = cfg.any_language;
    });
    let logs = gamelog::all_logs(&folder);
    say(format!("Reading {} log file(s) in {}", logs.len(), folder.display()));
    let (mut found, mut seen) = (Vec::new(), HashSet::new());
    for p in &logs {
        gamelog::scan_text(&gamelog::read_lossy(p), &catalog, cfg.any_language, &mut found, &mut seen);
    }
    if found.is_empty() {
        let mut m = String::from("No \"Received Blueprint\" messages found. Blueprints you start with are not in the log; add those by hand on My profile.");
        if !cfg.any_language {
            m.push_str("\nIf your game is not in English, run  cml-companion blueprints --any-language");
        }
        return Ok(m);
    }
    for f in &found {
        say(format!("  {}", f.name));
    }
    let (added, already) = send_blueprints(client, cfg, &found).await.map_err(|e| format!("Not sent: {e}"))?;
    Ok(format!("Found {} blueprint(s): {added} added to CML.tools, {already} already on your list.", found.len()))
}

async fn blueprints(args: &[String]) -> i32 {
    let mut cfg = load_config();
    if let Some(f) = arg_value(args, "--folder") {
        cfg.game_folder = Some(f);
    }
    if args.iter().any(|a| a == "--any-language") {
        cfg.any_language = true;
    }
    match import_blueprints(&http(), &mut cfg, &|s| println!("{s}")).await {
        Ok(m) => {
            println!("{m}");
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

/// While running: one full read of the saved logs, then only new Game.log lines.
struct BlueprintWatch {
    folder: Option<PathBuf>,
    tail: Option<gamelog::Tail>,
    catalog: Option<HashSet<String>>,
    seen: HashSet<String>,
    /// Found but not yet accepted by the site (kept for the next try).
    pending: Vec<gamelog::Found>,
    any_language: bool,
    warned: bool,
}

impl BlueprintWatch {
    fn new(cfg: &Config) -> Self {
        BlueprintWatch { folder: gamelog::find_folder(cfg.game_folder.as_deref()), tail: None, catalog: None, seen: HashSet::new(), pending: Vec::new(), any_language: cfg.any_language, warned: false }
    }

    /// After a pause: lines the game wrote while paused are skipped, not sent.
    fn skip_new_lines(&mut self) {
        if let Some(t) = self.tail.as_mut() {
            t.skip_to_end();
        }
        self.pending.clear();
    }

    async fn poll(&mut self, client: &reqwest::Client, cfg: &Config) -> String {
        let Some(folder) = self.folder.clone() else {
            if self.warned { return String::new() }
            self.warned = true;
            return "Blueprint import: Game.log not found. Run  cml-companion blueprints --folder <your LIVE folder>  once.".into();
        };
        if self.catalog.is_none() {
            match fetch_catalog(client, cfg).await {
                Ok((true, c)) => self.catalog = Some(c),
                Ok((false, _)) => return String::new(),
                Err(e) => return format!("Blueprint import: {e}"),
            }
        }
        let catalog = self.catalog.clone().unwrap_or_default();
        let mut found = Vec::new();
        match &mut self.tail {
            None => {
                for p in gamelog::all_logs(&folder) {
                    if p.ends_with("Game.log") { continue; }
                    gamelog::scan_text(&gamelog::read_lossy(&p), &catalog, self.any_language, &mut found, &mut self.seen);
                }
                let mut t = gamelog::Tail::new(folder.join("Game.log"));
                gamelog::scan_text(&t.new_text(), &catalog, self.any_language, &mut found, &mut self.seen);
                self.tail = Some(t);
            }
            Some(t) => gamelog::scan_text(&t.new_text(), &catalog, self.any_language, &mut found, &mut self.seen),
        }
        self.pending.extend(found);
        if self.pending.is_empty() {
            return String::new();
        }
        match send_blueprints(client, cfg, &self.pending).await {
            Ok((added, _)) => {
                let names = self.pending.iter().map(|f| f.name.as_str()).collect::<Vec<_>>().join(", ");
                self.pending.clear();
                if added > 0 { format!("Blueprints: {added} new one(s) added to CML.tools ({names}).") } else { String::new() }
            }
            // Keep them and try again next time.
            Err(e) => format!("Blueprints not sent yet: {e}"),
        }
    }
}

#[cfg(test)]
mod run_tests {
    use super::*;

    #[test]
    fn control_flags() {
        let c = Control::new(true);
        assert!(c.paused.load(Ordering::SeqCst));
        c.set_paused(false);
        assert!(!c.paused.load(Ordering::SeqCst));
        c.request_stop();
        assert!(c.stop.load(Ordering::SeqCst));
    }

    #[test]
    fn report_server_lines() {
        assert!(report_server(&Value::Null).contains("will retry"));
        assert!(report_server(&json!({"uploads_enabled": false})).contains("switched off"));
        assert!(report_server(&json!({"uploads_enabled": true, "sharing": false})).contains("Sharing is off"));
        assert!(report_server(&json!({"uploads_enabled": true, "sharing": true, "share_mode": "ops"})).contains("live ops"));
    }

    #[test]
    fn interval_is_clamped() {
        assert_eq!(upload_interval(&json!({ "upload_interval_s": 10 })), 10);
        assert_eq!(upload_interval(&json!({ "upload_interval_s": 20 })), 20);
        assert_eq!(upload_interval(&json!({ "upload_interval_s": 1 })), 5);
        assert_eq!(upload_interval(&json!({ "upload_interval_s": 9999 })), 300);
        assert_eq!(upload_interval(&Value::Null), 60);
    }

    #[test]
    fn early_upload_timing() {
        let now = tokio::time::Instant::now();
        let planned = now + Duration::from_secs(20);
        // Last upload long ago: about 1 s from now.
        assert_eq!(early_deadline(now, now - Duration::from_secs(30), planned), now + EARLY_DELAY);
        // Just uploaded: wait for the 2 s gap.
        assert_eq!(early_deadline(now, now, planned), now + MIN_UPLOAD_GAP);
        // Never later than the upload already planned.
        let soon = now + Duration::from_millis(300);
        assert_eq!(early_deadline(now, now - Duration::from_secs(30), soon), soon);
    }

    /// A stand-in for CML.tools: answers the companion API and records every ingest body.
    async fn fake_site(interval_s: u64) -> (String, Arc<std::sync::Mutex<Vec<Value>>>) {
        fake_site_with(json!({ "uploads_enabled": true, "sharing": true, "share_mode": "always", "upload_interval_s": interval_s, "import_blueprints": false })).await
    }

    async fn fake_site_with(config: Value) -> (String, Arc<std::sync::Mutex<Vec<Value>>>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let site = format!("http://{}", listener.local_addr().unwrap());
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let rec = seen.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else { return };
                let (rec, config) = (rec.clone(), config.clone());
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let mut chunk = [0u8; 8192];
                    let (head, body) = loop {
                        let n = sock.read(&mut chunk).await.unwrap_or(0);
                        if n == 0 { return; }
                        buf.extend_from_slice(&chunk[..n]);
                        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                            let head = String::from_utf8_lossy(&buf[..i]).to_string();
                            let len = head.lines().find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0))).unwrap_or(0);
                            while buf.len() < i + 4 + len {
                                let n = sock.read(&mut chunk).await.unwrap_or(0);
                                if n == 0 { break; }
                                buf.extend_from_slice(&chunk[..n]);
                            }
                            break (head, buf[i + 4..].to_vec());
                        }
                    };
                    let path = head.split_whitespace().nth(1).unwrap_or("").to_owned();
                    let reply = match path.as_str() {
                        "/api/companion/config" => config,
                        "/api/companion/ingest" => {
                            let v: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
                            let n = v["events"].as_array().map(|a| a.len()).unwrap_or(0);
                            rec.lock().unwrap().push(v);
                            json!({ "stored": n, "snapshot": true })
                        }
                        _ => json!({}),
                    }
                    .to_string();
                    let resp = format!("HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}", reply.len());
                    let _ = sock.write_all(resp.as_bytes()).await;
                });
            }
        });
        (site, seen)
    }

    /// Pause stops uploads (and nothing from the paused time is sent later); resume starts
    /// fresh; stop while paused sends nothing more.
    #[cfg(feature = "mock")]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn run_loop_pause_resume_stop() {
        let (site, seen) = fake_site(5).await;
        let game = mock::start("TestPilot").await;
        let cfg = Config { site, token: Some("t".into()), ..Default::default() };
        let opts = RunOpts { addr: game.addr().to_string(), passphrase: Passphrase::parse("mock").unwrap(), mock: false };
        // Start paused: the first seconds of the flight must never be sent.
        let ctl = Arc::new(Control::new(true));
        let notes = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let n2 = notes.clone();
        let sink: Sink = Arc::new(move |n| if let Note::Say(s) = n { n2.lock().unwrap().push(s) });
        let task = tokio::spawn(run_loop(cfg, opts, ctl.clone(), sink));

        tokio::time::sleep(Duration::from_secs(6)).await;
        assert!(seen.lock().unwrap().is_empty(), "uploaded while paused");
        ctl.set_paused(false);
        tokio::time::sleep(Duration::from_millis(6500)).await;
        let after_resume = seen.lock().unwrap().len();
        assert!(after_resume >= 1, "nothing uploaded after resume");
        ctl.set_paused(true);
        tokio::time::sleep(Duration::from_millis(5500)).await;
        ctl.request_stop();
        let end = tokio::time::timeout(Duration::from_secs(10), task).await.expect("loop did not stop").unwrap();
        assert_eq!(end, RunEnd::Stopped);
        let bodies = seen.lock().unwrap().clone();
        assert_eq!(bodies.len(), after_resume, "uploaded while paused or on a paused stop");
        // Resumed with a fresh tracker: the first upload's events all belong to the new run, and
        // the flight's opening events (spawn at Orison, seconds 1.5-2) were not sent.
        let first_ids: Vec<&str> = bodies[0]["events"].as_array().unwrap().iter().filter_map(|e| e["id"].as_str()).collect();
        let run_prefix = first_ids.first().map(|i| i.split('-').next().unwrap()).unwrap_or("");
        assert!(first_ids.iter().all(|i| i.starts_with(run_prefix)));
        assert!(!bodies.iter().flat_map(|b| b["events"].as_array().cloned().unwrap_or_default()).any(|e| e["kind"] == "spawn"));
        let said = notes.lock().unwrap().join("\n");
        assert!(said.contains("resumed") && said.contains("paused") && said.contains("Stopped."), "{said}");
    }

    /// With a 300 s interval, the only uploads after the first are the early ones that seat,
    /// ship, hull, downed, death and respawn changes trigger, each at least 2 s apart.
    #[cfg(feature = "mock")]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn run_loop_sends_soon_after_important_changes() {
        let (site, seen) = fake_site(300).await;
        let game = mock::start("TestPilot").await;
        let cfg = Config { site, token: Some("t".into()), ..Default::default() };
        let opts = RunOpts { addr: game.addr().to_string(), passphrase: Passphrase::parse("mock").unwrap(), mock: true };
        let ctl = Arc::new(Control::new(false));
        let sink: Sink = Arc::new(|_| {});
        let started = std::time::Instant::now();
        let end = tokio::time::timeout(Duration::from_secs(60), run_loop(cfg, opts, ctl, sink)).await.expect("loop did not finish");
        assert_eq!(end, RunEnd::MockDone);
        assert!(started.elapsed() < Duration::from_secs(45));
        let bodies = seen.lock().unwrap().clone();
        assert!(bodies.len() >= 6, "expected early uploads, got {}", bodies.len());
        let kinds: Vec<String> = bodies.iter().flat_map(|b| b["events"].as_array().cloned().unwrap_or_default()).filter_map(|e| e["kind"].as_str().map(str::to_owned)).collect();
        for k in ["spawn", "enter_seat", "ship_change", "leave_seat", "downed", "dead", "respawn"] {
            assert!(kinds.iter().any(|x| x == k), "missing {k} in {kinds:?}");
        }
        // Every snapshot after spawn says alive/downed/dead, never unknown.
        for b in &bodies {
            if let Some(st) = b["snapshot"]["state"].as_str() { assert_ne!(st, "unknown"); }
        }
        // Each event is sent once: no event id repeats across uploads.
        let ids: Vec<String> = bodies.iter().flat_map(|b| b["events"].as_array().cloned().unwrap_or_default()).filter_map(|e| e["id"].as_str().map(str::to_owned)).collect();
        let uniq: HashSet<&String> = ids.iter().collect();
        assert_eq!(uniq.len(), ids.len());
    }

    #[test]
    fn nothing_may_be_sent_unless_the_settings_say_so() {
        let on = json!({ "uploads_enabled": true, "sharing": true, "share_mode": "always", "live_op": null });
        assert!(may_send(&on));
        let with = |k: &str, v: Value| { let mut c = on.clone(); c[k] = v; c };
        assert!(!may_send(&Value::Null), "settings not read");
        assert!(!may_send(&json!({})));
        assert!(!may_send(&with("uploads_enabled", json!(false))));
        assert!(!may_send(&with("sharing", json!(false))));
        assert!(!may_send(&with("share_mode", json!("ops"))), "ops only, no op live");
        assert!(!may_send(&with("share_mode", Value::Null)));
        let mut op = with("share_mode", json!("ops"));
        op["live_op"] = json!({ "id": "1", "name": "Op" });
        assert!(may_send(&op));
    }

    /// The whole scripted flight with sharing off, with no op live, or with uploads off: the site must
    /// not receive a single upload, not even one it would throw away.
    #[cfg(feature = "mock")]
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn sharing_off_sends_nothing_at_all() {
        let base = json!({ "uploads_enabled": true, "sharing": true, "share_mode": "always", "upload_interval_s": 5 });
        let mut runs = Vec::new();
        for (k, v) in [("sharing", json!(false)), ("share_mode", json!("ops")), ("uploads_enabled", json!(false))] {
            let mut c = base.clone();
            c[k] = v;
            runs.push(tokio::spawn(async move {
                let (site, seen) = fake_site_with(c).await;
                let game = mock::start("TestPilot").await;
                let cfg = Config { site, token: Some("t".into()), ..Default::default() };
                let opts = RunOpts { addr: game.addr().to_string(), passphrase: Passphrase::parse("mock").unwrap(), mock: true };
                let sink: Sink = Arc::new(|_| {});
                let end = tokio::time::timeout(Duration::from_secs(60), run_loop(cfg, opts, Arc::new(Control::new(false)), sink)).await.expect("loop did not finish");
                assert_eq!(end, RunEnd::MockDone);
                assert!(seen.lock().unwrap().is_empty(), "uploaded with {k} off");
            }));
        }
        for r in runs { r.await.unwrap(); }
    }

    #[test]
    fn places_leave_the_queue_when_location_is_switched_off() {
        let mut q = vec![
            json!({ "kind": "location_change", "location": "Stanton > Orison" }),
            json!({ "kind": "kill_log", "location": "Zone", "detail": {} }),
            json!({ "kind": "enter_seat", "ship_name": "Cutlass" }),
        ];
        drop_locations(&mut q);
        assert_eq!(q.len(), 2);
        assert!(!json!(q).to_string().contains("location"));
    }

    #[test]
    fn the_passphrase_only_goes_to_this_pc() {
        for ok in ["127.0.0.1:2942", "localhost:2942", "http://127.0.0.1:2942", "[::1]:2942"] { assert!(game_ok(ok), "{ok}"); }
        for bad in ["192.0.2.5:2942", "example.com:2942", "http://localhost.example.com:2942", "127.0.0.1@example.com:2942", "", "ftp://127.0.0.1"] { assert!(!game_ok(bad), "{bad}"); }
    }

    /// A redirect answer is not followed, so neither the token nor the data can be sent on to another address.
    #[tokio::test]
    async fn redirects_are_not_followed() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let (other, seen) = fake_site(5).await;
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let site = format!("http://{}", l.local_addr().unwrap());
        tokio::spawn(async move {
            let (mut s, _) = l.accept().await.unwrap();
            let _ = s.read(&mut [0u8; 8192]).await;
            let _ = s.write_all(format!("HTTP/1.1 307 Temporary Redirect\r\nlocation: {other}/api/companion/ingest\r\ncontent-length: 0\r\nconnection: close\r\n\r\n").as_bytes()).await;
        });
        let r = http().post(format!("{site}/api/companion/ingest")).bearer_auth("t").json(&json!({ "events": [] })).send().await.unwrap();
        assert_eq!(r.status().as_u16(), 307);
        assert!(seen.lock().unwrap().is_empty());
    }

    #[test]
    fn pause_is_kept_in_the_settings_file() {
        let c = Config { paused: true, ..Default::default() };
        let back: Config = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
        assert!(back.paused);
        let old: Config = serde_json::from_str(r#"{"site":"https://cml.tools","token":null,"sc_handle":null}"#).unwrap();
        assert!(!old.paused, "a settings file from an older version still loads");
    }
}
