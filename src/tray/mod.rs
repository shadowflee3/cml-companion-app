//! The Windows tray app: what runs after a double-click on cml-companion.exe.
//!
//! Not paired yet: a small window shows a pairing code and waits. Paired: a small window asks for the Game Telemetry
//! passphrase, unless one is saved, and then the session (session/mod.rs) runs in the background. The menu of the tray icon
//! shows the status and has everything else.
//!
//! This is plain Win32, without a GUI framework, so the app stays small. All windows belong to the main thread. The
//! network work runs on tokio threads, which write what happened to `Shared` and then post `WM_REFRESH`.

mod autostart;
mod edge_screen;
mod icon;
mod menu;
mod pair_window;
mod panel;
mod passphrase_window;
mod updates;
mod win32;

use std::cell::RefCell;
use std::process::ExitCode;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use sc_telemetry_client::Passphrase;
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, LRESULT, WAIT_OBJECT_0, WPARAM,
};
use windows_sys::Win32::System::Threading::{CreateMutexW, OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub use passphrase_window::ask as ask_passphrase;

use self::pair_window::Pairing;
use self::win32::{local_time, wide, APP_NAME};
use crate::edge::Stage;
use crate::session::{self, Control, End, Game, GameLink, Note, Sink, GAME_ADDRESS};
use crate::settings::Settings;
use crate::site::SiteError;
use crate::{config, secret, update};

/// The tray icon was clicked.
const WM_TRAY: u32 = WM_APP + 1;
/// Something in `Shared` changed.
const WM_REFRESH: u32 = WM_APP + 2;
/// The app was started a second time.
const WM_SHOW: u32 = WM_APP + 3;
/// `cml-companion quit`. The number must stay the same, because a new setup file sends it to an older app.
const WM_QUIT_APP: u32 = WM_APP + 9;

/// These two names must also stay the same between versions.
const WINDOW_CLASS: &str = "CMLCompanionTrayWindow";
const MUTEX_NAME: &str = r"Local\CMLCompanionTray";

/// How long Quit waits for the last upload.
const LAST_UPLOAD_TIMEOUT: Duration = Duration::from_secs(5);
/// How long `cml-companion quit` waits for the running copy. Longer than the running copy itself waits.
const QUIT_TIMEOUT: Duration = Duration::from_secs(10);

// ---- What the background tasks write and the windows show ----

#[derive(Default)]
struct Shared {
    /// None while no session runs.
    game: Option<GameLink>,
    settings: Option<Settings>,
    /// Why the settings could not be read the last time.
    settings_error: Option<SiteError>,
    last_sent: Option<String>,
    last_line: String,
    /// Set when a session ends: its control, and why.
    ended: Option<(Arc<Control>, End)>,
    pairing: Pairing,
    /// A message to show: title and text.
    balloon: Option<(String, String)>,
    importing: bool,
    update: updates::State,
}

fn shared() -> MutexGuard<'static, Shared> {
    static SHARED: LazyLock<Mutex<Shared>> = LazyLock::new(Mutex::default);
    SHARED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The hidden main window, for the background tasks. 0 until it exists.
static MAIN_WINDOW: AtomicUsize = AtomicUsize::new(0);

/// Tells the window thread that something in `Shared` changed.
fn notify_window() {
    let window = MAIN_WINDOW.load(Ordering::SeqCst);
    if window != 0 {
        // SAFETY: the message has no pointers. If the window is gone, the call only fails.
        unsafe { PostMessageW(window as HWND, WM_REFRESH, 0, 0) };
    }
}

// ---- What only the window thread uses ----

struct Session {
    control: Arc<Control>,
    task: tokio::task::JoinHandle<()>,
}

struct Ui {
    runtime: tokio::runtime::Handle,
    window: HWND,
    session: Option<Session>,
    paused: bool,
    stop_pairing: Option<Arc<AtomicBool>>,
    icon: icon::State,
    /// The "running in the tray" message was shown.
    introduced: bool,
    /// What the session shows to the Edge screen.
    stage: Arc<Stage>,
    /// Serves the Edge screen while it is on.
    edge: Option<tokio::task::JoinHandle<()>>,
}

thread_local!(static UI: RefCell<Option<Ui>> = const { RefCell::new(None) });

/// Gives `f` the state of the window thread. None before the start, and when `f` runs inside another `with_ui`: Windows
/// can call `procedure` in the middle of a call to Windows. So `f` must not call anything that talks to a window.
fn with_ui<R>(f: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    UI.with(|ui| ui.try_borrow_mut().ok()?.as_mut().map(f))
}

fn is_paired() -> bool {
    config::load().token.is_some()
}

fn is_running() -> bool {
    with_ui(|ui| ui.session.is_some()).unwrap_or(false)
}

// ---- Start and end ----

pub fn main() -> ExitCode {
    let Some(_only_copy) = OnlyCopy::claim() else {
        // Let the running copy show itself, and leave quietly.
        if let Some(window) = running_copy() {
            // SAFETY: neither call takes a pointer.
            unsafe {
                AllowSetForegroundWindow(ASFW_ANY);
                PostMessageW(window, WM_SHOW, 0, 0);
            }
        } else {
            win32::tell(null_mut(), "CML Companion is running in a Command Prompt. Stop it there first (Ctrl+C).");
        }
        return ExitCode::SUCCESS;
    };
    update::remove_leftovers();
    let runtime = crate::runtime();
    panel::register_class();
    win32::register_class(WINDOW_CLASS, Some(procedure));
    let window = win32::create_window(WINDOW_CLASS, APP_NAME, WS_OVERLAPPED, 0, (0, 0, 0, 0));
    if window.is_null() {
        return ExitCode::FAILURE;
    }
    MAIN_WINDOW.store(window as usize, Ordering::SeqCst);
    UI.set(Some(Ui {
        runtime: runtime.handle().clone(),
        window,
        session: None,
        paused: config::load().paused,
        stop_pairing: None,
        icon: icon::State::new(),
        introduced: false,
        stage: Arc::default(),
        edge: None,
    }));
    icon::add();
    edge_screen::start_if_on();
    show_what_is_needed();
    updates::say_if_just_updated();
    updates::start_checking(&runtime);
    message_loop();
    runtime.shutdown_timeout(Duration::from_secs(2));
    ExitCode::SUCCESS
}

/// Held while the tray app or the `run` command runs, so that only one of them runs at a time.
pub struct OnlyCopy(HANDLE);

impl OnlyCopy {
    pub fn claim() -> Option<Self> {
        let first_try = Self::try_claim();
        if first_try.is_some() || !updates::started_by_update() {
            return first_try;
        }
        // The old copy started this one and is still closing.
        (0..40).find_map(|_| {
            std::thread::sleep(Duration::from_millis(500));
            Self::try_claim()
        })
    }

    fn try_claim() -> Option<Self> {
        let name = wide(MUTEX_NAME);
        // SAFETY: the name ends with a 0. GetLastError comes right after the call it is about.
        let (mutex, exists) =
            unsafe { (CreateMutexW(null(), 1, name.as_ptr()), GetLastError() == ERROR_ALREADY_EXISTS) };
        // No mutex: a copy that runs as administrator has it.
        if mutex.is_null() {
            return None;
        }
        let claim = OnlyCopy(mutex);
        // Dropping the claim closes the handle, so this copy doesn't keep the name alive.
        (!exists).then_some(claim)
    }
}

impl Drop for OnlyCopy {
    fn drop(&mut self) {
        // SAFETY: the handle is from CreateMutexW and is closed only here.
        unsafe { CloseHandle(self.0) };
    }
}

fn running_copy() -> Option<HWND> {
    let class = wide(WINDOW_CLASS);
    // SAFETY: the name ends with a 0.
    let window = unsafe { FindWindowW(class.as_ptr(), null()) };
    (!window.is_null()).then_some(window)
}

/// `cml-companion quit`: asks a running copy to close, and waits until its process has ended, so that its file can be
/// replaced. True when none runs any more. The `run` command has no window, so it can't be asked.
pub fn quit_running_copy() -> bool {
    let Some(window) = running_copy() else {
        return OnlyCopy::try_claim().is_some();
    };
    // SAFETY: `id` lives through the call that writes it. The handle is closed once, after its last use. The message has
    // no pointers.
    unsafe {
        let mut id = 0;
        GetWindowThreadProcessId(window, &raw mut id);
        let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, id);
        PostMessageW(window, WM_QUIT_APP, 0, 0);
        if process.is_null() {
            return false;
        }
        let ended = WaitForSingleObject(process, QUIT_TIMEOUT.as_millis() as u32) == WAIT_OBJECT_0;
        CloseHandle(process);
        ended
    }
}

/// Handles messages until the app quits.
fn message_loop() {
    // SAFETY: MSG is plain data, for which all zeros is a valid value. It is only passed on to Windows.
    unsafe {
        let mut message: MSG = std::mem::zeroed();
        while GetMessageW(&raw mut message, std::ptr::null_mut(), 0, 0) > 0 {
            // This makes Tab, Enter and Esc work in the small windows.
            let handled = panel::current().is_some_and(|window| IsDialogMessageW(window, &raw const message) != 0);
            if !handled {
                TranslateMessage(&raw const message);
                DispatchMessageW(&raw const message);
            }
        }
    }
}

fn quit() {
    pair_window::cancel();
    panel::close();
    if let Some((session, runtime)) = with_ui(|ui| Some((ui.session.take()?, ui.runtime.clone()))).flatten() {
        session.control.stop();
        // The session sends the last seat time. A slow network doesn't get to hold up Quit.
        let _ = runtime.block_on(async { tokio::time::timeout(LAST_UPLOAD_TIMEOUT, session.task).await });
    }
    icon::remove();
    if let Some(window) = with_ui(|ui| ui.window) {
        win32::destroy(window);
    }
}

// ---- The main window. It is never shown; it gets the messages. ----

/// Windows sends this message to every window when the taskbar is made again, for example after Explorer crashed.
fn taskbar_created() -> u32 {
    static MESSAGE: AtomicU32 = AtomicU32::new(0);
    if MESSAGE.load(Ordering::Relaxed) == 0 {
        let name = wide("TaskbarCreated");
        // SAFETY: the name ends with a 0.
        MESSAGE.store(unsafe { RegisterWindowMessageW(name.as_ptr()) }, Ordering::Relaxed);
    }
    MESSAGE.load(Ordering::Relaxed)
}

unsafe extern "system" fn procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_TRAY => match lparam as u32 {
            WM_RBUTTONUP => menu::show(window),
            WM_LBUTTONUP => on_click(window),
            _ => {}
        },
        WM_REFRESH => refresh(),
        WM_SHOW => {
            if !show_what_is_needed() {
                icon::balloon(
                    "CML Companion is already running",
                    "It is in the tray (click ^ by the clock if you can't see it). Right-click its icon for options.",
                );
            }
        }
        WM_QUIT_APP => quit(),
        WM_TIMER => icon::try_again(),
        // Windows is shutting down.
        WM_ENDSESSION if wparam != 0 => icon::remove(),
        WM_DESTROY => {
            icon::remove();
            // SAFETY: this only leaves a message for this thread.
            unsafe { PostQuitMessage(0) };
        }
        _ if message == taskbar_created() => icon::add(),
        // SAFETY: these are the arguments that Windows passed.
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    0
}

fn on_click(window: HWND) {
    if !show_what_is_needed() {
        menu::show(window);
    }
}

/// Opens the window that the member needs now, or starts the session. False when there is nothing to ask.
fn show_what_is_needed() -> bool {
    if let Some(window) = panel::current() {
        win32::bring_to_front(window);
        return true;
    }
    if !is_paired() {
        pair_window::open();
        return true;
    }
    if is_running() {
        return false;
    }
    if let Some(saved) = secret::load() {
        if let Ok(passphrase) = Passphrase::parse(&saved) {
            start_session(passphrase);
            return true;
        }
        secret::forget();
    }
    passphrase_window::open("");
    true
}

/// Shows what the background tasks wrote to `Shared`.
fn refresh() {
    if updates::install_if_ready() {
        return;
    }
    let ended = shared().ended.take();
    if let Some((control, end)) = ended {
        // A session that was stopped on purpose is not in `ui.session` any more.
        let ours = with_ui(|ui| ui.session.take_if(|session| Arc::ptr_eq(&session.control, &control)).is_some());
        if ours == Some(true) {
            after_session(end);
        }
    }
    pair_window::refresh();
    let balloon = shared().balloon.take();
    if let Some((title, text)) = balloon {
        icon::balloon(&title, &text);
    }
    icon::update();
}

// ---- The session ----

fn start_session(passphrase: Option<Passphrase>) {
    let Some((runtime, paused, stage)) = with_ui(|ui| (ui.runtime.clone(), ui.paused, ui.stage.clone())) else {
        return;
    };
    let control = Arc::new(Control::new(paused, stage));
    let game = Game { address: GAME_ADDRESS.to_owned(), passphrase, mock: false };
    shared().game = Some(GameLink::Waiting);
    let task_control = control.clone();
    let task = runtime.spawn(async move {
        let out: Sink = Arc::new(|note| {
            take_note(note);
            notify_window();
        });
        let end = session::run(config::load(), game, task_control.clone(), out).await;
        let mut shared = shared();
        shared.game = (end == End::Refused).then_some(GameLink::Refused);
        shared.ended = Some((task_control, end));
        drop(shared);
        notify_window();
    });
    let introduced = with_ui(|ui| {
        ui.session = Some(Session { control, task });
        std::mem::replace(&mut ui.introduced, true)
    });
    icon::update();
    if introduced == Some(false) {
        if paused {
            let text = "You paused sharing, so no game data is sent. Right-click the tray icon to resume.";
            icon::balloon("CML Companion is running, sharing is paused", text);
        } else {
            let text =
                "Right-click its icon for status, Pause sharing and more. If you can't see it, click ^ by the clock.";
            icon::balloon("CML Companion is running in the tray", text);
        }
    }
}

fn take_note(note: Note) {
    let mut shared = shared();
    match note {
        Note::Say(line) => shared.last_line = line,
        Note::Game(link) => shared.game = Some(link),
        Note::Settings(Ok(settings)) => {
            shared.settings = Some(settings);
            shared.settings_error = None;
        }
        Note::Settings(Err(error)) => {
            if error == SiteError::NotPaired {
                shared.settings = None;
            }
            shared.settings_error = Some(error);
        }
        Note::SettingsTooOld => shared.settings = None,
        Note::Sent => shared.last_sent = Some(local_time()),
    }
}

fn after_session(end: End) {
    match end {
        End::Refused => {
            // The member made a new passphrase in the game.
            secret::forget();
            passphrase_window::open(
                "The game refused that passphrase. Copy it again from the game options and try again.",
            );
        }
        End::Lost => {
            let text = "Right-click the tray icon and choose Enter game passphrase to start again.";
            icon::balloon("CML Companion stopped reading the game", text);
        }
        End::Stopped | End::TestFlightDone => {}
    }
}
