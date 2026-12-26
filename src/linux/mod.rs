//! The tray app on Linux: what runs after a click on CML Companion in the list of apps.
//!
//! The menu of the tray icon shows the status and the choices, as on Windows. A page in the browser (window.rs) takes the
//! place of the windows: it shows the pairing code, asks for the passphrase, and has everything from the menu too, so the
//! app also works on a desktop without a tray.
//!
//! One loop owns the state of the app (`App`). Clicks and news from the background reach it as an `Event`.

mod autostart;
mod desk;
mod install;
mod only_copy;
mod tray;
mod window;

use std::path::{Path, PathBuf};
use std::process::{ExitCode, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use sc_telemetry_client::Passphrase;
use serde_json::{json, Value};
use tokio::signal::unix::{signal, SignalKind};
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};
use zeroize::Zeroizing;

pub use self::desk::is_there as has_desktop;
use self::only_copy::Word;
pub use self::only_copy::{quit_running_copy, OnlyCopy};
use self::tray::{Look, TrayIcon};
use self::window::Window;
use crate::desktop::menu::{self, Action, Facts, Item};
use crate::desktop::pair::{self, Pairing};
use crate::desktop::{self, is_paired, shared, status, updates, Session};
use crate::edge::{self, Stage};
use crate::session::End;
use crate::{config, secret, update, VERSION};

/// How long Quit waits for the last upload.
const LAST_UPLOAD_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_TOOLTIP: usize = 127;

/// What the app's loop reacts to.
pub enum Event {
    /// Something in `Shared` changed, or the tray came or went.
    Changed,
    /// A click on the tray icon. The text lets a window come to the front.
    Open(Option<String>),
    /// A second start of the app.
    Told(Word),
    Do(Action, Origin),
    /// Yes or no to the question in the window.
    Answer(bool),
    Passphrase(Zeroizing<String>),
    /// The keyring answered.
    Loaded(Option<Zeroizing<String>>),
    Saved(Result<(), String>),
}

/// Where a choice came from. The window is open already then, or has to be opened.
pub enum Origin {
    Tray(Option<String>),
    Window,
}

/// What the window shows above the menu.
enum Panel {
    Nothing,
    Pair,
    /// With the reason why it is asked for again, or an empty text.
    Passphrase(String),
    /// A question before this is done.
    Question(Action, String),
    EdgeLink,
}

// ---- Start and end ----

/// `background` is for the start at sign-in: then no window opens by itself.
pub fn main(background: bool) -> ExitCode {
    let Some(_only_copy) = OnlyCopy::claim() else {
        // Let the running copy show itself, and leave quietly.
        if background || only_copy::tell_running_copy(Word::Show) {
            return ExitCode::SUCCESS;
        }
        eprintln!("CML Companion is running in a terminal. Stop it there first (Ctrl+C).");
        return ExitCode::FAILURE;
    };
    update::remove_leftovers();
    let runtime = crate::runtime();
    let result = runtime.block_on(run(background));
    // Don't wait for a read of the game logs, or for a keyring that is still locked.
    runtime.shutdown_background();
    if let Err(e) = result {
        eprintln!("CML Companion could not start: {e}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

async fn run(background: bool) -> std::io::Result<()> {
    let (events, mut received) = unbounded_channel();
    let wake = events.clone();
    desktop::on_change(move || {
        // The app is closing when nobody listens any more.
        let _ = wake.send(Event::Changed);
    });
    if let Err(e) = only_copy::listen(events.clone()) {
        eprintln!("A second start won't be able to show this window: {e}");
    }
    let mut app = App::start(events).await?;
    app.show_what_is_needed(background || updates::updated_from().is_some());
    if let Some(old) = updates::updated_from() {
        app.tell(
            &format!("CML Companion updated to {VERSION}"),
            &format!("It was {old}. Sharing carries on as before."),
        );
    }
    updates::start_checking(&app.runtime);

    // The desktop sends one of these at sign-out, and a terminal sends one after Ctrl+C.
    let (mut end, mut interrupt) = (signal(SignalKind::terminate())?, signal(SignalKind::interrupt())?);
    loop {
        app.refresh().await;
        if app.quits {
            break;
        }
        tokio::select! {
            Some(event) = received.recv() => app.on_event(event),
            _ = end.recv() => app.quits = true,
            _ = interrupt.recv() => app.quits = true,
        }
    }
    app.end().await;
    Ok(())
}

struct App {
    runtime: tokio::runtime::Handle,
    events: UnboundedSender<Event>,
    /// Where this program is.
    exe: PathBuf,
    tray: TrayIcon,
    window: Window,
    panel: Panel,
    /// The last message, for the window.
    message: Option<(String, String)>,
    session: Option<Session>,
    paused: bool,
    /// The keyring has the passphrase, as far as this app knows.
    passphrase_saved: bool,
    /// The keyring was asked for it and hasn't answered yet.
    asking_keyring: bool,
    /// Started at sign-in: don't open windows before the member does something.
    quiet: bool,
    /// The "running" message was shown.
    introduced: bool,
    stop_pairing: Option<Arc<AtomicBool>>,
    /// What the session shows to the Edge screen.
    stage: Arc<Stage>,
    /// Serves the Edge screen while it is on.
    edge: Option<tokio::task::JoinHandle<()>>,
    quits: bool,
}

impl App {
    async fn start(events: UnboundedSender<Event>) -> std::io::Result<Self> {
        let window = Window::serve(events.clone()).await?;
        let paused = config::load().paused;
        let exe = std::env::current_exe()?;
        let look = Look { mood: status::mood(false, paused), tooltip: String::new(), items: Vec::new() };
        let mut app = App {
            runtime: tokio::runtime::Handle::current(),
            tray: TrayIcon::add(look, events.clone()).await,
            events,
            exe,
            window,
            panel: Panel::Nothing,
            message: None,
            session: None,
            paused,
            passphrase_saved: false,
            asking_keyring: false,
            quiet: false,
            introduced: false,
            stop_pairing: None,
            stage: Arc::default(),
            edge: None,
            quits: false,
        };
        app.start_edge_if_on();
        Ok(app)
    }

    async fn end(mut self) {
        self.stop_edge();
        self.stop_pairing();
        only_copy::stop_listening();
        self.tray.remove().await;
        if let Some(session) = self.session {
            session.control.stop();
            // The session sends the last seat time. A slow network doesn't get to hold up Quit.
            let _ = tokio::time::timeout(LAST_UPLOAD_TIMEOUT, session.task).await;
        }
    }

    // ---- What the member sees ----

    /// Shows what the background tasks wrote to `Shared`, and what the last event changed. Installs a waiting update.
    async fn refresh(&mut self) {
        if self.quits || self.install_update_if_ready() {
            return;
        }
        let ended = shared().ended.take();
        // A session that was stopped on purpose is not in `session` any more.
        if let Some((control, end)) = ended {
            if self.session.take_if(|session| Arc::ptr_eq(&session.control, &control)).is_some() {
                self.after_session(end);
            }
        }
        let balloon = shared().balloon.take();
        if let Some((title, text)) = balloon {
            self.tell(&title, &text);
        }
        let running = self.session.is_some();
        let look = Look {
            mood: status::mood(running, self.paused),
            tooltip: status::tooltip(running, self.paused, MAX_TOOLTIP),
            items: menu::items(Facts {
                running,
                paused: self.paused,
                autostart: autostart::is_on(&self.exe),
                passphrase_saved: self.passphrase_saved,
                installed: install::is_installed(&self.exe),
            }),
        };
        self.window.show(&self.view(&look));
        self.tray.update(look).await;
    }

    /// What the window shows. window.js draws it.
    fn view(&self, look: &Look) -> Value {
        let items: Vec<Value> = look
            .items
            .iter()
            .map(|item| match item {
                Item::Text(text) => json!({ "text": text }),
                Item::Separator => json!({}),
                Item::Do(action, text) => json!({ "do": action, "text": text }),
                Item::Switch(action, text, on) => json!({ "do": action, "text": text, "on": on }),
            })
            .collect();
        let message = self.message.as_ref().map(|(title, text)| json!({ "title": title, "text": text }));
        json!({
            "mood": match look.mood {
                status::Mood::Sharing => "sharing",
                status::Mood::Idle => "idle",
                status::Mood::NeedsYou => "needs_you",
            },
            "items": items,
            "panel": self.panel_view(),
            "message": message,
            "tray": self.tray.is_shown(),
        })
    }

    fn panel_view(&self) -> Value {
        match &self.panel {
            Panel::Nothing => Value::Null,
            Panel::Pair => {
                let mut view = json!({ "kind": "pair", "page": pair::short_page() });
                match shared().pairing.clone() {
                    Pairing::Idle | Pairing::Starting => {}
                    Pairing::Code { spaced, url } => {
                        view["code"] = json!(spaced);
                        view["url"] = json!(url);
                    }
                    Pairing::Paired(name) => view["paired"] = json!(name),
                    Pairing::Failed(problem) => view["problem"] = json!(problem),
                }
                view
            }
            Panel::Passphrase(problem) => json!({ "kind": "passphrase", "problem": problem }),
            Panel::Question(action, text) => {
                let yes = match action {
                    Action::ToggleEdgeScreen => "Turn it on",
                    Action::Unpair => "Unpair",
                    _ => "Download and restart",
                };
                json!({ "kind": "question", "text": text, "yes": yes })
            }
            Panel::EdgeLink => json!({ "kind": "edge", "link": config::load().edge_key.map(|key| edge::link(&key)) }),
        }
    }

    /// Shows a message on the desktop and in the window.
    fn tell(&mut self, title: &str, text: &str) {
        desk::notify(title.to_owned(), text.to_owned());
        self.message = Some((title.to_owned(), text.to_owned()));
    }

    fn open_window(&self, from: Origin) {
        if let Origin::Tray(token) = from {
            self.window.open(token);
        }
    }

    fn show(&mut self, panel: Panel, from: Origin) {
        self.panel = panel;
        self.open_window(from);
    }

    /// Asks for what is missing, or starts the session.
    fn show_what_is_needed(&mut self, quiet: bool) {
        self.quiet = quiet;
        if !is_paired() {
            self.pair();
            self.needs_you("Pair this PC with CML.tools to start.");
        } else if self.session.is_none() && !self.asking_keyring {
            self.asking_keyring = true;
            self.ask_keyring(|| Event::Loaded(secret::load()));
        }
    }

    /// Opens the window, or only says that it is needed if the app started by itself at sign-in.
    fn needs_you(&mut self, what: &str) {
        if self.quiet {
            self.tell(
                "CML Companion needs you",
                &format!("{what} Open CML Companion from the tray or from your apps."),
            );
        } else {
            self.open_window(Origin::Tray(None));
        }
    }

    /// Runs this beside the loop, because the keyring may wait for the member.
    fn ask_keyring(&self, work: impl FnOnce() -> Event + Send + 'static) {
        let events = self.events.clone();
        self.runtime.spawn_blocking(move || events.send(work()));
    }

    // ---- What happens ----

    fn on_event(&mut self, event: Event) {
        match event {
            Event::Changed => {}
            Event::Open(token) => {
                self.quiet = false;
                self.open_window(Origin::Tray(token));
                self.fill_panel();
            }
            Event::Told(Word::Show) => {
                self.quiet = false;
                self.open_window(Origin::Tray(None));
                self.fill_panel();
            }
            Event::Told(Word::Quit) => self.quits = true,
            Event::Do(action, from) => {
                self.quiet = false;
                self.message = None;
                self.act(action, from);
            }
            Event::Answer(yes) => self.answer(yes),
            Event::Passphrase(text) => self.take_passphrase(text),
            Event::Loaded(saved) => {
                self.asking_keyring = false;
                self.passphrase_saved = saved.is_some();
                match saved.map(|text| Passphrase::parse(&text)) {
                    Some(Ok(passphrase)) if self.session.is_none() && is_paired() => self.start_session(passphrase),
                    Some(Ok(_)) => {}
                    // None saved, or one that can't be right.
                    _ if self.session.is_none() && is_paired() => {
                        self.panel = Panel::Passphrase(String::new());
                        self.needs_you("Enter the game's telemetry passphrase to start.");
                    }
                    _ => {}
                }
            }
            Event::Saved(Ok(())) => self.passphrase_saved = true,
            Event::Saved(Err(reason)) => {
                let text = format!("It works for now, but you'll be asked again next time: {reason}.");
                self.tell("Passphrase not saved", &text);
            }
        }
    }

    /// When the member opens the window, it shows first what they have to do, if there is something.
    fn fill_panel(&mut self) {
        if matches!(self.panel, Panel::Nothing) {
            if !is_paired() {
                self.pair();
            } else if self.session.is_none() && !self.asking_keyring {
                self.panel = Panel::Passphrase(String::new());
            }
        }
    }

    fn act(&mut self, action: Action, from: Origin) {
        match action {
            Action::Update => {
                if let Some(question) = updates::question() {
                    self.show(Panel::Question(action, question), from);
                }
            }
            Action::EnterPassphrase => self.show(Panel::Passphrase(String::new()), from),
            Action::OpenProfile => {
                let token = if let Origin::Tray(token) = from { token } else { None };
                if !desk::open_page(&format!("{}/profile", config::load().site), token) {
                    self.tell("No browser found", "Open your CML.tools profile in a browser yourself.");
                }
            }
            Action::TogglePause => self.toggle_pause(),
            Action::ImportBlueprints => desktop::import_blueprints(&self.runtime),
            Action::Pair => {
                self.pair();
                self.open_window(from);
            }
            Action::ToggleEdgeScreen if config::load().edge_screen => {
                self.stop_edge();
                if let Err(e) = config::update(|c| c.edge_screen = false) {
                    let text = format!("It is off until the app restarts, but that could not be saved: {e}");
                    self.tell("Edge screen", &text);
                }
                if matches!(self.panel, Panel::EdgeLink) {
                    self.panel = Panel::Nothing;
                }
            }
            Action::ToggleEdgeScreen => {
                let question = "Turn on the Edge screen?\n\nIt is a page for a second screen on this PC, such as a \
                    small touch screen. It shows your org and your own ship, and has buttons for your own ship.\n\nThe \
                    buttons only work on this PC. Each one presses one action in the game, and only when you touch it.";
                self.show(Panel::Question(action, question.into()), from);
            }
            Action::EdgeLink => self.show(Panel::EdgeLink, from),
            Action::Install => self.install(),
            Action::ToggleAutostart => {
                if let Err(e) = autostart::set(!autostart::is_on(&self.exe), &self.exe) {
                    self.tell("Start when I sign in", &format!("Could not change it: {e}"));
                }
            }
            Action::ToggleAutoUpdate => {
                if let Err(problem) = updates::toggle_automatic() {
                    self.tell("Automatic updates", &problem);
                }
            }
            Action::ForgetPassphrase => {
                self.forget_passphrase();
                let text = "Sharing keeps going until you quit. Next time the app asks for the passphrase again.";
                self.tell("Saved passphrase forgotten", text);
            }
            Action::Unpair => {
                let question = "Forget this PC's pairing with CML.tools?\n\nSharing stops now, and the saved game \
                    passphrase is deleted. To remove this PC on the site as well, press Unpair on My profile.";
                self.show(Panel::Question(action, question.into()), from);
            }
            Action::Quit => self.quits = true,
        }
    }

    /// Yes or no in the window. No also closes the other panels.
    fn answer(&mut self, yes: bool) {
        match (std::mem::replace(&mut self.panel, Panel::Nothing), yes) {
            (Panel::Question(Action::Update, _), true) => updates::download_now(&self.runtime),
            (Panel::Question(Action::ToggleEdgeScreen, _), true) => self.turn_on_edge(),
            (Panel::Question(Action::Unpair, _), true) => self.unpair(),
            (Panel::Pair, yes) => {
                let pairing = std::mem::take(&mut shared().pairing);
                match pairing {
                    // "Continue"
                    Pairing::Paired(_) => self.show_what_is_needed(false),
                    // "Try again"
                    Pairing::Failed(_) if yes => self.pair(),
                    _ => self.stop_pairing(),
                }
            }
            _ => {}
        }
    }

    fn pair(&mut self) {
        self.stop_pairing();
        self.stop_pairing = Some(pair::start(&self.runtime));
        self.panel = Panel::Pair;
    }

    fn stop_pairing(&mut self) {
        if let Some(stop) = self.stop_pairing.take() {
            stop.store(true, Ordering::SeqCst);
        }
    }

    fn take_passphrase(&mut self, text: Zeroizing<String>) {
        if self.session.is_some() || !is_paired() {
            return;
        }
        match Passphrase::parse(&text) {
            Ok(Some(passphrase)) => {
                self.panel = Panel::Nothing;
                self.ask_keyring(move || Event::Saved(secret::save(&text)));
                self.start_session(Some(passphrase));
            }
            Ok(None) => self.panel = Panel::Passphrase("Paste the passphrase from the game first.".into()),
            Err(e) => self.panel = Panel::Passphrase(format!("That passphrase is not valid: {e}")),
        }
    }

    fn forget_passphrase(&mut self) {
        self.passphrase_saved = false;
        self.runtime.spawn_blocking(secret::forget);
    }

    // ---- The session ----

    fn start_session(&mut self, passphrase: Option<Passphrase>) {
        self.session = Some(desktop::start_session(&self.runtime, passphrase, self.paused, self.stage.clone()));
        if std::mem::replace(&mut self.introduced, true) {
            return;
        }
        // Without a tray nothing would show that the app runs.
        if !self.tray.is_shown() {
            self.needs_you("It is running.");
            return;
        }
        if self.paused {
            let text = "You paused sharing, so no game data is sent. Right-click the tray icon to resume.";
            self.tell("CML Companion is running, sharing is paused", text);
        } else {
            let text = "Right-click its icon for status, Pause sharing and more.";
            self.tell("CML Companion is running in the tray", text);
        }
    }

    fn after_session(&mut self, end: End) {
        match end {
            End::Refused => {
                // The member made a new passphrase in the game.
                self.forget_passphrase();
                let text = "The game refused that passphrase. Copy it again from the game options and try again.";
                self.panel = Panel::Passphrase(text.into());
                self.needs_you("The game refused the saved passphrase.");
            }
            End::Lost => {
                self.panel = Panel::Passphrase(String::new());
                self.tell("CML Companion stopped reading the game", "Enter the game passphrase to start again.");
            }
            End::Stopped | End::TestFlightDone => {}
        }
    }

    fn toggle_pause(&mut self) {
        let paused = !self.paused;
        self.paused = paused;
        if let Some(session) = &self.session {
            session.control.set_paused(paused);
        }
        if let Err(e) = config::update(|c| c.paused = paused) {
            self.tell("Pause", &format!("This works until the app restarts, but it could not be saved: {e}"));
        }
    }

    fn unpair(&mut self) {
        if let Some(session) = self.session.take() {
            // Paused first, so that nothing more is sent.
            session.control.set_paused(true);
            session.control.stop();
        }
        self.stop_edge();
        self.stop_pairing();
        self.paused = false;
        self.introduced = false;
        shared().forget_member();
        self.forget_passphrase();
        match config::forget_member() {
            Ok(()) => self.tell("This PC is unpaired", "Choose Pair this PC in the menu to link it again."),
            Err(e) => self.tell("Unpair", &format!("Could not save the settings file: {e}")),
        }
    }

    // ---- The Edge screen (edge/mod.rs) ----

    /// Starts to serve the page if the member turned it on.
    fn start_edge_if_on(&mut self) {
        let config = config::load();
        let (true, Some(_), Some(key)) = (config.edge_screen, &config.token, config.edge_key.clone()) else {
            return;
        };
        self.stop_edge();
        let stage = self.stage.clone();
        self.edge = Some(self.runtime.spawn(async move {
            match edge::listen().await {
                Ok(listener) => edge::serve(listener, stage, key, config).await,
                Err(problem) => {
                    shared().tell("Edge screen", &problem);
                    desktop::changed();
                }
            }
        }));
    }

    fn stop_edge(&mut self) {
        if let Some(task) = self.edge.take() {
            task.abort();
        }
    }

    fn turn_on_edge(&mut self) {
        let saved = config::update(|c| {
            c.edge_screen = true;
            c.edge_key.get_or_insert_with(edge::new_key);
        });
        if let Err(e) = saved {
            self.tell("Edge screen", &format!("Could not turn it on: {e}"));
            return;
        }
        self.start_edge_if_on();
        self.panel = Panel::EdgeLink;
    }

    // ---- Installing ----

    /// Puts a downloaded version in place and starts it. True when this copy has to quit for it.
    fn install_update_if_ready(&mut self) -> bool {
        let busy = self.window.is_open() && !matches!(self.panel, Panel::Nothing | Panel::EdgeLink);
        let Some(ready) = updates::take_ready(busy) else {
            return false;
        };
        match updates::replace_and_start(&ready) {
            Ok(()) => self.quits = true,
            Err(problem) => self.tell("Update didn't finish", &problem),
        }
        self.quits
    }

    /// "Add to my apps". The installed copy takes over, so that updates reach that one.
    fn install(&mut self) {
        let result = install::install().and_then(|app| {
            if autostart::is_on(&self.exe) {
                autostart::set(true, &app)?;
            }
            start(&app, &["tray"])
        });
        match result {
            Ok(()) => {
                self.tell("CML Companion is in your apps", "You can delete the folder that you downloaded.");
                self.quits = true;
            }
            Err(e) => self.tell("Add to my apps", &format!("It didn't work: {e}")),
        }
    }
}

/// Starts the app on its own, so that it goes on when this program or the terminal closes. It waits until this copy is
/// gone.
fn start(app: &Path, arguments: &[&str]) -> std::io::Result<()> {
    use std::os::unix::process::CommandExt;
    let nothing = Stdio::null;
    let mut command = updates::after_this_copy(app);
    command.args(arguments).stdin(nothing()).stdout(nothing()).stderr(nothing()).process_group(0).spawn().map(drop)
}

/// `cml-companion install`
pub fn install_command() -> Result<(), String> {
    if !quit_running_copy() {
        return Err("CML Companion is still running. Quit it first.".into());
    }
    let app = install::install().map_err(|e| format!("Could not install: {e}"))?;
    autostart::set(true, &app).map_err(|e| format!("Installed, but it can't start at sign-in: {e}"))?;
    println!("Installed for your account: {}", app.display());
    println!("CML Companion is in your list of apps now, and starts when you sign in to your desktop. To change that,");
    println!("untick \"Start when I sign in\" in its menu. To remove it:  cml-companion uninstall");
    if has_desktop() {
        start(&app, &["tray"]).map_err(|e| format!("Could not start it: {e}"))?;
    }
    Ok(())
}

/// `cml-companion uninstall`
pub fn uninstall_command(settings_too: bool) -> Result<(), String> {
    if !quit_running_copy() {
        return Err("CML Companion is still running. Quit it first.".into());
    }
    install::uninstall(settings_too).map_err(|e| format!("Could not remove everything: {e}"))?;
    println!("CML Companion is removed.");
    if !settings_too {
        println!("Your settings and the saved passphrase are still there. To delete them as well, run");
        println!("  cml-companion uninstall --settings");
        println!("before you delete this program, or choose Unpair this PC the next time you use the app.");
    }
    Ok(())
}
