//! The Windows system-tray app: what runs when cml-companion.exe is double-clicked.
//!
//! - Only one tray copy runs at a time (a named mutex). A second start brings the open window to
//!   the front, or says that it is already in the tray, and exits.
//! - Not paired: a small window starts pairing, shows the 8-letter code and waits, like `pair`.
//! - Paired: a small window asks for the Game Telemetry passphrase (saved encrypted for this Windows
//!   account, see secret.rs), then the same loop as `run` (telemetry uploads and the Game.log blueprint watcher) runs in the background.
//! - The tray icon's menu shows status and has Pause sharing, blueprint import, Start with Windows,
//!   Unpair and Quit.
//!
//! Plain Win32 (windows-sys): no extra GUI framework, so the .exe stays small. All windows live on
//! the main thread; the network work runs on a tokio runtime and reports back through `Shared`
//! plus a posted WM_REFRESH message.

use std::cell::{Cell, RefCell};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use sc_telemetry_client::Passphrase;
use serde_json::Value;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Globalization::GetTimeFormatEx;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::icon_draw::{draw_icon, ACCENT_ATTN, ACCENT_IDLE, ACCENT_ON};
use crate::{
    http, import_blueprints, load_config, pair_start, pair_wait, run_loop, update_config, Control, GameLink, Note, RunEnd, RunOpts, Sink,
    DEFAULT_GAME, VERSION,
};

const WM_TRAY: u32 = WM_APP + 1;
const WM_REFRESH: u32 = WM_APP + 2;
const WM_SHOW_EXISTING: u32 = WM_APP + 3;
/// Sent by `cml-companion quit` (the installer uses it to close a running copy before replacing it).
const WM_QUIT_APP: u32 = WM_APP + 9;
const TIMER_ADD_ICON: usize = 1;
const TRAY_ID: u32 = 1;

const MAIN_CLASS: &str = "CMLCompanionTrayWindow";
const PANEL_CLASS: &str = "CMLCompanionPanel";
const MUTEX_NAME: &str = "Local\\CMLCompanionTray";
const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE: &str = "CML Companion";
const HINT: &str = "In Star Citizen: Options > Comms, FOIP, VR & Head Tracking > Game Telemetry Passphrase";

// Menu items.
const M_PROFILE: usize = 10;
const M_PAUSE: usize = 11;
const M_IMPORT: usize = 12;
const M_AUTOSTART: usize = 13;
const M_UNPAIR: usize = 14;
const M_QUIT: usize = 15;
const M_PAIR: usize = 16;
const M_PASS: usize = 17;
const M_UPDATE: usize = 18;
const M_FORGET: usize = 19;
const M_AUTOUPD: usize = 20;

// Controls in the small windows. IDOK / IDCANCEL are the two bottom buttons.
const IDC_TEXT: i32 = 100;
const IDC_CODE: i32 = 101;
const IDC_STATUS: i32 = 102;
const IDC_EDIT: i32 = 103;
const IDC_PASTE: i32 = 104;
const IDC_HINT: i32 = 105;

// Static-control styles (from WinUser.h; kept here to avoid another windows-sys feature).
const SS_LEFT: u32 = 0x0;
const SS_CENTER: u32 = 0x1;
const SS_NOPREFIX: u32 = 0x80;
const EM_SETSEL: u32 = 0x00B1;

const PANEL_PAIR: u8 = 1;
const PANEL_PASS: u8 = 2;

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// Copies `s` into a fixed UTF-16 buffer, cut to fit, always NUL-terminated.
fn fill(buf: &mut [u16], s: &str) {
    let mut n = 0;
    for c in s.encode_utf16() {
        if n + 1 >= buf.len() {
            break;
        }
        buf[n] = c;
        n += 1;
    }
    buf[n] = 0;
}

fn cut(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_owned()
    } else {
        let mut t: String = s.chars().take(max.saturating_sub(1)).collect();
        t.push('…');
        t
    }
}

// ---------------------------------------------------------------------------------------------
// State shared with the background (tokio) tasks
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Default, PartialEq)]
enum PairView {
    #[default]
    Idle,
    Starting,
    Code { code: String, url: String },
    Paired(String),
    Failed(String),
}

#[derive(Default)]
struct Shared {
    /// None while the telemetry loop is not running.
    game: Option<GameLink>,
    server: Value,
    server_error: Option<String>,
    last_sent: Option<String>,
    last_line: String,
    /// Set when a run ends: (run id, why).
    run_ended: Option<(u64, RunEnd)>,
    pair: PairView,
    balloon: Option<(String, String)>,
    importing: bool,
    /// A newer app on the site (see update.rs), the version already told about, and a downloaded file ready to use.
    update: Option<crate::update::Latest>,
    update_told: Option<String>,
    updating: bool,
    update_ready: Option<std::path::PathBuf>,
}

fn sh() -> MutexGuard<'static, Shared> {
    static S: OnceLock<Mutex<Shared>> = OnceLock::new();
    S.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

static MAIN_HWND: AtomicUsize = AtomicUsize::new(0);
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
static RUN_ID: AtomicU64 = AtomicU64::new(0);

fn post_refresh() {
    let h = MAIN_HWND.load(Ordering::SeqCst);
    if h != 0 {
        unsafe { PostMessageW(h as HWND, WM_REFRESH, 0, 0) };
    }
}

// ---------------------------------------------------------------------------------------------
// State of the main (GUI) thread
// ---------------------------------------------------------------------------------------------

struct Running {
    id: u64,
    ctl: Arc<Control>,
    join: tokio::task::JoinHandle<()>,
}

struct Ui {
    rt: tokio::runtime::Handle,
    hwnd: HWND,
    icons: [HICON; 3],
    icon_added: bool,
    add_tries: u32,
    run: Option<Running>,
    paused: bool,
    pair_cancel: Option<Arc<AtomicBool>>,
    told_tray: bool,
}

#[derive(Clone, Copy)]
struct Res {
    dpi: i32,
    font: HFONT,
    big: HFONT,
    hinst: HINSTANCE,
    icon_big: HICON,
    icon_small: HICON,
}

thread_local! {
    static UI: RefCell<Option<Ui>> = const { RefCell::new(None) };
    static RES: Cell<Option<Res>> = const { Cell::new(None) };
    /// The open small window: (hwnd, which).
    static PANEL: Cell<(usize, u8)> = const { Cell::new((0, 0)) };
    /// True while `ask_passphrase_blocking` runs (CLI `run`).
    static BLOCKING: Cell<bool> = const { Cell::new(false) };
    static BLOCK_RESULT: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Runs `f` on the GUI state. Never call anything inside `f` that may send a message to one of
/// our own windows (that would re-enter); a re-entered call simply gets None.
fn with_ui<R>(f: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    UI.with(|u| u.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

fn rt() -> Option<tokio::runtime::Handle> {
    with_ui(|u| u.rt.clone())
}

fn scale(v: i32) -> i32 {
    v * res().dpi / 96
}

fn res() -> Res {
    if let Some(r) = RES.with(Cell::get) {
        return r;
    }
    unsafe {
        let hinst = GetModuleHandleW(null());
        let dc = GetDC(null_mut());
        let dpi = if dc.is_null() { 96 } else { GetDeviceCaps(dc, LOGPIXELSY as i32).max(96) };
        if !dc.is_null() {
            ReleaseDC(null_mut(), dc);
        }
        let mut ncm: NONCLIENTMETRICSW = std::mem::zeroed();
        ncm.cbSize = std::mem::size_of::<NONCLIENTMETRICSW>() as u32;
        let (font, big) = if SystemParametersInfoW(SPI_GETNONCLIENTMETRICS, ncm.cbSize, (&mut ncm as *mut NONCLIENTMETRICSW).cast(), 0) != 0 {
            let mut lf = ncm.lfMessageFont;
            let font = CreateFontIndirectW(&lf);
            lf.lfHeight = -(28 * dpi / 72);
            lf.lfWeight = FW_BOLD as i32;
            (font, CreateFontIndirectW(&lf))
        } else {
            let f = GetStockObject(DEFAULT_GUI_FONT) as HFONT;
            (f, f)
        };
        let r = Res {
            dpi,
            font,
            big,
            hinst,
            icon_big: make_icon(GetSystemMetrics(SM_CXICON), ACCENT_ON),
            icon_small: make_icon(GetSystemMetrics(SM_CXSMICON), ACCENT_ON),
        };
        register_class(PANEL_CLASS, Some(panel_proc), hinst, r.icon_big, r.icon_small);
        RES.with(|c| c.set(Some(r)));
        r
    }
}

unsafe fn register_class(name: &str, proc_: WNDPROC, hinst: HINSTANCE, icon: HICON, small: HICON) {
    let cls = w(name);
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: 0,
        lpfnWndProc: proc_,
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinst,
        hIcon: icon,
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        hbrBackground: (COLOR_BTNFACE + 1) as usize as HBRUSH,
        lpszMenuName: null(),
        lpszClassName: cls.as_ptr(),
        hIconSm: small,
    };
    RegisterClassExW(&wc);
}

/// Draws the icon in code (see icon_draw.rs) and makes a Windows icon from it.
fn make_icon(size: i32, accent: [u8; 3]) -> HICON {
    let size = size.clamp(16, 256);
    let rgba = draw_icon(size as u32, accent);
    unsafe {
        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = size;
        bmi.bmiHeader.biHeight = -size; // top row first
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;
        let dc = GetDC(null_mut());
        let mut bits: *mut core::ffi::c_void = null_mut();
        let color = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        ReleaseDC(null_mut(), dc);
        if color.is_null() || bits.is_null() {
            return LoadIconW(null_mut(), IDI_APPLICATION);
        }
        let px = std::slice::from_raw_parts_mut(bits as *mut u8, rgba.len());
        for (d, s) in px.chunks_exact_mut(4).zip(rgba.chunks_exact(4)) {
            d.copy_from_slice(&[s[2], s[1], s[0], s[3]]);
        }
        let row = (size as usize).div_ceil(16) * 2;
        let zeros = vec![0u8; row * size as usize];
        let mask = CreateBitmap(size, size, 1, 1, zeros.as_ptr().cast());
        let ii = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
        let h = CreateIconIndirect(&ii);
        DeleteObject(color);
        DeleteObject(mask);
        if h.is_null() {
            LoadIconW(null_mut(), IDI_APPLICATION)
        } else {
            h
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------------------------

pub fn main() -> i32 {
    unsafe {
        let name = w(MUTEX_NAME);
        let mut m = CreateMutexW(null(), 1, name.as_ptr());
        // Started by an update: the old copy is still closing, so wait for it (up to 20 s).
        if std::env::var_os("CML_AFTER_UPDATE").is_some() {
            let mut tries = 0;
            while !m.is_null() && GetLastError() == ERROR_ALREADY_EXISTS && tries < 40 {
                CloseHandle(m);
                std::thread::sleep(Duration::from_millis(500));
                m = CreateMutexW(null(), 1, name.as_ptr());
                tries += 1;
            }
        }
        if !m.is_null() && GetLastError() == ERROR_ALREADY_EXISTS {
            // Already running: let that copy show itself, then leave quietly.
            let cls = w(MAIN_CLASS);
            let h = FindWindowW(cls.as_ptr(), null());
            if !h.is_null() {
                AllowSetForegroundWindow(ASFW_ANY);
                PostMessageW(h, WM_SHOW_EXISTING, 0, 0);
            }
            return 0;
        }
        // The mutex handle stays open until the process ends.
    }

    let rt = crate::runtime();
    let r = res();
    let hwnd = unsafe {
        let tb = w("TaskbarCreated");
        TASKBAR_CREATED.store(RegisterWindowMessageW(tb.as_ptr()), Ordering::SeqCst);
        register_class(MAIN_CLASS, Some(main_proc), r.hinst, r.icon_big, r.icon_small);
        let cls = w(MAIN_CLASS);
        let title = w("CML Companion");
        CreateWindowExW(0, cls.as_ptr(), title.as_ptr(), WS_OVERLAPPED, 0, 0, 0, 0, null_mut(), null_mut(), r.hinst, null())
    };
    if hwnd.is_null() {
        return 1;
    }
    MAIN_HWND.store(hwnd as usize, Ordering::SeqCst);
    let small = unsafe { GetSystemMetrics(SM_CXSMICON) };
    UI.with(|u| {
        *u.borrow_mut() = Some(Ui {
            rt: rt.handle().clone(),
            hwnd,
            icons: [make_icon(small, ACCENT_ON), make_icon(small, ACCENT_IDLE), make_icon(small, ACCENT_ATTN)],
            icon_added: false,
            add_tries: 0,
            run: None,
            paused: load_config().paused,
            pair_cancel: None,
            told_tray: false,
        })
    });
    if !tray_icon(NIM_ADD) {
        // Explorer may not be ready yet (Start with Windows): try again every 2 s.
        unsafe { SetTimer(hwnd, TIMER_ADD_ICON, 2000, None) };
    }
    first_window();
    if let Some(from) = std::env::var_os("CML_UPDATED_FROM") {
        balloon(&format!("CML Companion updated to {VERSION}"), &format!("It was {}. Sharing carries on as before.", from.to_string_lossy()));
    }
    start_update_checks();
    message_loop();
    rt.shutdown_timeout(Duration::from_secs(2));
    0
}

fn message_loop() {
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            let (p, _) = PANEL.with(Cell::get);
            if p != 0 && IsDialogMessageW(p as HWND, &msg) != 0 {
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// The CLI `run` on Windows: shows the passphrase window and waits. None if closed.
pub fn ask_passphrase_blocking() -> Option<String> {
    BLOCKING.with(|b| b.set(true));
    open_pass(None);
    message_loop();
    BLOCKING.with(|b| b.set(false));
    BLOCK_RESULT.with(|r| r.borrow_mut().take())
}

fn paired() -> bool {
    load_config().token.is_some()
}

fn running() -> bool {
    with_ui(|u| u.run.is_some()).unwrap_or(false)
}

/// What to show on start, or when the user double-clicks the .exe again.
fn first_window() {
    if !paired() {
        open_pair();
    } else if !running() {
        // A passphrase saved on this PC (0.5.0+) starts reading the game straight away.
        if let Some(mut saved) = crate::secret::load() {
            let p = Passphrase::parse(&saved);
            unsafe { saved.as_bytes_mut().iter_mut().for_each(|b| *b = 0) };
            if let Ok(p) = p {
                start_run(p);
                return;
            }
            crate::secret::forget();
        }
        open_pass(None);
    }
}

// ---------------------------------------------------------------------------------------------
// Tray icon, tooltip, balloon
// ---------------------------------------------------------------------------------------------

fn nid(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut n: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    n.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    n.hWnd = hwnd;
    n.uID = TRAY_ID;
    n
}

/// Adds (NIM_ADD) or updates (NIM_MODIFY) the icon and tooltip. Returns false on failure.
fn tray_icon(op: NOTIFY_ICON_MESSAGE) -> bool {
    let Some((hwnd, icon, added)) = with_ui(|u| {
        let i = icon_index(u);
        (u.hwnd, u.icons[i], u.icon_added)
    }) else {
        return false;
    };
    if op == NIM_MODIFY && !added {
        return false;
    }
    let mut n = nid(hwnd);
    n.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    n.uCallbackMessage = WM_TRAY;
    n.hIcon = icon;
    fill(&mut n.szTip, &tooltip());
    let ok = unsafe { Shell_NotifyIconW(op, &n) } != 0;
    if op == NIM_ADD && ok {
        with_ui(|u| u.icon_added = true);
    }
    ok
}

fn remove_icon() {
    if let Some((hwnd, true)) = with_ui(|u| (u.hwnd, u.icon_added)) {
        let n = nid(hwnd);
        unsafe { Shell_NotifyIconW(NIM_DELETE, &n) };
        with_ui(|u| u.icon_added = false);
    }
}

fn balloon(title: &str, text: &str) {
    let Some((hwnd, true)) = with_ui(|u| (u.hwnd, u.icon_added)) else { return };
    let mut n = nid(hwnd);
    n.uFlags = NIF_INFO;
    fill(&mut n.szInfoTitle, title);
    fill(&mut n.szInfo, text);
    n.dwInfoFlags = NIIF_INFO;
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &n) };
}

/// 0 = sharing, 1 = idle/paused/waiting, 2 = needs you.
fn icon_index(u: &Ui) -> usize {
    let s = sh();
    let needs_you = u.run.is_none() || matches!(s.game, Some(GameLink::Refused)) || s.server_error.as_deref().is_some_and(|e| e.contains("not paired"));
    if needs_you {
        2
    } else if !u.paused && s.game == Some(GameLink::Connected) && crate::may_send(&s.server) {
        0
    } else {
        1
    }
}

/// The status lines shown at the top of the menu (the tooltip uses the first two).
fn status_lines() -> Vec<String> {
    if !paired() {
        return vec!["Not paired with CML.tools".into()];
    }
    let (run, paused) = with_ui(|u| (u.run.is_some(), u.paused)).unwrap_or((false, false));
    let s = sh();
    let game = match (&s.game, run) {
        (Some(GameLink::Refused), _) => "The game refused the passphrase".to_owned(),
        (_, false) => "Not reading the game (passphrase needed)".to_owned(),
        (Some(GameLink::Connected), _) => "Connected to game".to_owned(),
        _ => "Waiting for game".to_owned(),
    };
    let mut v = vec![game];
    if paused {
        v.push("Sharing paused on this PC".into());
    }
    if s.server.is_null() {
        v.push(match &s.server_error {
            Some(e) => format!("CML.tools: {}", cut(e, 60)),
            None => "CML.tools settings not read yet".into(),
        });
    } else {
        v.push(format!("Uploads {} on server", if s.server["uploads_enabled"] == true { "on" } else { "off" }));
        let ops = match (s.server["share_mode"] == "ops", s.server["live_op"].is_object()) {
            (true, true) => " (live ops only, one is live)",
            (true, false) => " (live ops only, none is live)",
            _ => "",
        };
        v.push(format!("Sharing {}{}", if s.server["sharing"] == true { "on" } else { "off" }, if s.server["sharing"] == true { ops } else { "" }));
    }
    v.push(match &s.last_sent {
        Some(t) => format!("Last sent {t}"),
        None => "Nothing sent yet".into(),
    });
    v
}

fn tooltip() -> String {
    let lines = status_lines();
    let mut t = String::from("CML Companion");
    let pick: Vec<&String> = if lines.len() > 1 { vec![&lines[0], &lines[lines.len() - 1]] } else { lines.iter().collect() };
    for l in pick {
        t.push('\n');
        t.push_str(l);
    }
    cut(&t, 127)
}

/// The local time as the user's clock shows it (12- or 24-hour), without seconds.
fn local_time() -> String {
    let mut buf = [0u16; 64];
    let n = unsafe { GetTimeFormatEx(null(), windows_sys::Win32::Globalization::TIME_NOSECONDS, null(), null(), buf.as_mut_ptr(), buf.len() as i32) };
    if n > 1 {
        String::from_utf16_lossy(&buf[..(n as usize - 1)])
    } else {
        "now".into()
    }
}

// ---------------------------------------------------------------------------------------------
// Main (hidden) window: tray callbacks and refreshes
// ---------------------------------------------------------------------------------------------

unsafe extern "system" fn main_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_TRAY => {
            match lp as u32 {
                WM_RBUTTONUP => show_menu(hwnd),
                WM_LBUTTONUP => left_click(hwnd),
                _ => {}
            }
            0
        }
        WM_REFRESH => {
            refresh();
            0
        }
        WM_QUIT_APP => {
            quit();
            0
        }
        WM_SHOW_EXISTING => {
            show_existing();
            0
        }
        WM_TIMER if wp == TIMER_ADD_ICON => {
            let tries = with_ui(|u| {
                u.add_tries += 1;
                u.add_tries
            })
            .unwrap_or(99);
            if tray_icon(NIM_ADD) || tries > 60 {
                KillTimer(hwnd, TIMER_ADD_ICON);
            }
            0
        }
        WM_ENDSESSION => {
            if wp != 0 {
                remove_icon();
            }
            0
        }
        WM_DESTROY => {
            remove_icon();
            PostQuitMessage(0);
            0
        }
        m if m != 0 && m == TASKBAR_CREATED.load(Ordering::SeqCst) => {
            // Explorer restarted: the icon is gone, add it again.
            with_ui(|u| u.icon_added = false);
            tray_icon(NIM_ADD);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn left_click(hwnd: HWND) {
    let (p, _) = PANEL.with(Cell::get);
    if p != 0 {
        bring_to_front(p as HWND);
    } else if !paired() || !running() {
        first_window();
    } else {
        show_menu(hwnd);
    }
}

fn show_existing() {
    let (p, _) = PANEL.with(Cell::get);
    if p != 0 {
        bring_to_front(p as HWND);
    } else if !paired() || !running() {
        first_window();
    } else {
        balloon("CML Companion is already running", "It is in the system tray (click ^ by the clock if you can't see it). Right-click its icon for options.");
    }
}

fn bring_to_front(h: HWND) {
    unsafe {
        ShowWindow(h, SW_RESTORE);
        SetForegroundWindow(h);
    }
}

fn refresh() {
    let (pair, ended, note, ready) = {
        let mut s = sh();
        (s.pair.clone(), s.run_ended.take(), s.balloon.take(), s.update_ready.take())
    };
    if let Some(new) = ready {
        finish_update(new);
        return;
    }
    if let Some((id, end)) = ended {
        let mine = with_ui(|u| {
            if u.run.as_ref().map(|r| r.id) == Some(id) {
                u.run = None;
                true
            } else {
                false
            }
        })
        .unwrap_or(false);
        if mine {
            match end {
                RunEnd::Refused => {
                    // The member made a new passphrase in the game: forget the saved one and ask again.
                    crate::secret::forget();
                    open_pass(Some("The game refused that passphrase. Copy it again from the game options and try again."))
                }
                RunEnd::Lost => balloon("CML Companion stopped reading the game", "Right-click the tray icon and choose Enter game passphrase to start again."),
                _ => {}
            }
        }
    }
    let (p, kind) = PANEL.with(Cell::get);
    if p != 0 && kind == PANEL_PAIR {
        update_pair_panel(p as HWND, &pair);
    }
    if let Some((t, m)) = note {
        balloon(&t, &m);
    }
    tray_icon(NIM_MODIFY);
}

// ---------------------------------------------------------------------------------------------
// The menu
// ---------------------------------------------------------------------------------------------

fn show_menu(hwnd: HWND) {
    let is_paired = paired();
    let (run, paused) = with_ui(|u| (u.run.is_some(), u.paused)).unwrap_or((false, false));
    let importing = sh().importing;
    let last = sh().last_line.clone();
    // (flags, id, text); id 0 with MF_SEPARATOR is a line.
    let mut items: Vec<(MENU_ITEM_FLAGS, usize, String)> = vec![(MF_STRING | MF_GRAYED, 0, format!("CML Companion {VERSION}"))];
    for l in status_lines() {
        items.push((MF_STRING | MF_GRAYED, 0, l));
    }
    if is_paired && !last.is_empty() {
        items.push((MF_STRING | MF_GRAYED, 0, cut(&last, 70)));
    }
    items.push((MF_SEPARATOR, 0, String::new()));
    let (upd, updating) = { let s = sh(); (s.update.clone(), s.updating) };
    if let Some(l) = upd {
        let label = if updating { format!("Downloading {}…", l.version) } else { format!("Update to {}…", l.version) };
        items.push((MF_STRING | if updating { MF_GRAYED } else { 0 }, M_UPDATE, label));
        items.push((MF_SEPARATOR, 0, String::new()));
    }
    if is_paired {
        if !run {
            items.push((MF_STRING, M_PASS, "Enter game passphrase…".into()));
        }
        items.push((MF_STRING, M_PROFILE, "Open my CML.tools profile".into()));
        items.push((MF_STRING, M_PAUSE, if paused { "Resume sharing".into() } else { "Pause sharing".into() }));
        items.push((MF_STRING | if importing { MF_GRAYED } else { 0 }, M_IMPORT, "Import blueprints from game log now".into()));
    } else {
        items.push((MF_STRING, M_PAIR, "Pair this PC…".into()));
    }
    items.push((MF_SEPARATOR, 0, String::new()));
    items.push((MF_STRING | if autostart_on() { MF_CHECKED } else { 0 }, M_AUTOSTART, "Start with Windows".into()));
    items.push((MF_STRING | if auto_update_on() { MF_CHECKED } else { 0 }, M_AUTOUPD, "Install updates automatically".into()));
    if crate::secret::saved() {
        items.push((MF_STRING, M_FORGET, "Forget saved passphrase".into()));
    }
    if is_paired {
        items.push((MF_STRING, M_UNPAIR, "Unpair this PC".into()));
    }
    items.push((MF_STRING, M_QUIT, "Quit".into()));

    let cmd = unsafe {
        let m = CreatePopupMenu();
        for (flags, id, text) in &items {
            if *flags & MF_SEPARATOR != 0 {
                AppendMenuW(m, MF_SEPARATOR, 0, null());
            } else {
                let t = w(&text.replace('&', "&&"));
                AppendMenuW(m, *flags, *id, t.as_ptr());
            }
        }
        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        // Without this the menu does not close when clicking elsewhere.
        SetForegroundWindow(hwnd);
        let c = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, pt.x, pt.y, 0, hwnd, null());
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(m);
        c
    };
    if cmd > 0 {
        on_menu(cmd as usize, hwnd);
    }
}

fn on_menu(id: usize, hwnd: HWND) {
    match id {
        M_PROFILE => open_url(&format!("{}/profile", load_config().site)),
        M_PAUSE => toggle_pause(hwnd),
        M_IMPORT => import_now(),
        M_AUTOSTART => {
            if let Err(e) = set_autostart(!autostart_on()) {
                message(hwnd, &format!("Could not change Start with Windows: {e}"));
            }
        }
        M_UNPAIR => unpair(hwnd),
        M_QUIT => quit(),
        M_PAIR => open_pair(),
        M_PASS => open_pass(None),
        M_UPDATE => start_update(hwnd),
        M_AUTOUPD => {
            let on = !auto_update_on();
            if let Err(e) = update_config(|c| c.auto_update = Some(on)) {
                message(hwnd, &format!("Could not save the setting: {e}"));
            } else if on {
                balloon("Automatic updates on", "New versions from CML.tools install by themselves while Star Citizen isn't running.");
            } else {
                balloon("Automatic updates off", "The app will only tell you when a new version is out. Choose Update in this menu to install it.");
            }
        }
        M_FORGET => {
            crate::secret::forget();
            balloon("Saved passphrase forgotten", "Sharing keeps going until you quit. Next time the app asks for the passphrase again.");
        }
        _ => {}
    }
}

fn message(hwnd: HWND, text: &str) {
    let (t, c) = (w(text), w("CML Companion"));
    unsafe { MessageBoxW(hwnd, t.as_ptr(), c.as_ptr(), MB_OK | MB_ICONINFORMATION) };
}

fn open_url(url: &str) {
    if !crate::update::site_ok(url) {
        return;
    }
    let (op, u) = (w("open"), w(url));
    unsafe { ShellExecuteW(null_mut(), op.as_ptr(), u.as_ptr(), null(), null(), SW_SHOWNORMAL) };
}

fn toggle_pause(hwnd: HWND) {
    let Some((paused, ctl)) = with_ui(|u| {
        u.paused = !u.paused;
        (u.paused, u.run.as_ref().map(|r| r.ctl.clone()))
    }) else {
        return;
    };
    if let Some(c) = ctl {
        c.set_paused(paused);
    }
    tray_icon(NIM_MODIFY);
    if let Err(e) = update_config(|c| c.paused = paused) {
        message(hwnd, &format!("This works until the app restarts, but it could not be saved: {e}"));
    }
}

fn import_now() {
    {
        let mut s = sh();
        if s.importing {
            return;
        }
        s.importing = true;
    }
    let Some(rt) = rt() else { return };
    rt.spawn(async move {
        let mut cfg = load_config();
        let r = import_blueprints(&http(), &mut cfg, &|_| {}).await;
        let mut s = sh();
        s.importing = false;
        s.balloon = Some(("Blueprint import".into(), cut(&r.unwrap_or_else(|e| e), 250)));
        drop(s);
        post_refresh();
    });
}

/// Stops the run loop. With `flush` false nothing more is sent (it is paused first).
fn stop_run(flush: bool) -> Option<Running> {
    let r = with_ui(|u| u.run.take()).flatten()?;
    if !flush {
        r.ctl.paused.store(true, Ordering::SeqCst);
    }
    r.ctl.request_stop();
    Some(r)
}

fn cancel_pairing() {
    if let Some(c) = with_ui(|u| u.pair_cancel.take()).flatten() {
        c.store(true, Ordering::SeqCst);
    }
}

fn unpair(hwnd: HWND) {
    let (t, c) = (
        w("Forget this PC's pairing with CML.tools?\n\nSharing stops now, and the saved game passphrase is deleted. To remove this PC on the site as well, press Unpair on My profile."),
        w("CML Companion"),
    );
    if unsafe { MessageBoxW(hwnd, t.as_ptr(), c.as_ptr(), MB_YESNO | MB_ICONQUESTION) } != IDYES {
        return;
    }
    stop_run(false);
    cancel_pairing();
    close_panel();
    if let Err(e) = crate::forget_member() {
        message(hwnd, &format!("Could not save the settings file: {e}"));
        return;
    }
    with_ui(|u| u.paused = false);
    {
        let mut s = sh();
        s.game = None;
        s.server = Value::Null;
        s.server_error = None;
        s.last_sent = None;
        s.last_line.clear();
        s.pair = PairView::Idle;
    }
    tray_icon(NIM_MODIFY);
    balloon("This PC is unpaired", "Right-click the tray icon and choose Pair this PC to link it again.");
}

// ---------------------------------------------------------------------------------------------
// Update available (added in 0.5.0, see update.rs)
// ---------------------------------------------------------------------------------------------

/// `cml-companion quit`: asks a running copy (wherever it was started from) to close, and waits up to 10 seconds.
/// True when none is running any more.
pub fn ask_running_to_quit() -> bool {
    let cls = w(MAIN_CLASS);
    unsafe {
        let h = FindWindowW(cls.as_ptr(), null());
        if h.is_null() {
            return true;
        }
        PostMessageW(h, WM_QUIT_APP, 0, 0);
        for _ in 0..50 {
            std::thread::sleep(Duration::from_millis(200));
            if FindWindowW(cls.as_ptr(), null()).is_null() {
                return true;
            }
        }
    }
    false
}

fn auto_update_on() -> bool {
    load_config().auto_update != Some(false)
}

/// Asks the site about 20 seconds after start and then every 6 hours. With automatic updates on (the default from
/// 0.5.1) a newer version is downloaded, checked and installed while Star Citizen isn't connected; while the game is
/// connected it waits and looks again every 5 minutes. With them off it only tells, as 0.5.0 did.
fn start_update_checks() {
    let Some(rt) = rt() else { return };
    rt.spawn(async {
        tokio::time::sleep(Duration::from_secs(20)).await;
        loop {
            let site = load_config().site;
            let mut wait = Duration::from_secs(6 * 3600);
            if let Ok(Some(l)) = crate::update::check(&http(), &site).await {
                let auto = auto_update_on();
                let go = {
                    let mut s = sh();
                    let in_game = s.game == Some(GameLink::Connected);
                    if !auto && s.update_told.as_deref() != Some(l.version.as_str()) {
                        s.update_told = Some(l.version.clone());
                        s.balloon = Some((
                            format!("CML Companion {} is available", l.version),
                            format!("Right-click the tray icon and choose Update to {}.", l.version),
                        ));
                    }
                    s.update = Some(l.clone());
                    if auto && in_game { wait = Duration::from_secs(300); }
                    let go = auto && !in_game && !s.updating && s.update_ready.is_none();
                    if go { s.updating = true; }
                    go
                };
                post_refresh();
                if go {
                    if let Ok(exe) = std::env::current_exe() {
                        fetch_update(site, l, exe, true).await;
                    } else {
                        sh().updating = false;
                    }
                }
            }
            tokio::time::sleep(wait).await;
        }
    });
}

/// Downloads and checks an update; when it passes, the window thread puts it in place and restarts.
async fn fetch_update(site: String, l: crate::update::Latest, exe: std::path::PathBuf, auto: bool) {
    let r = crate::update::download(&http(), &site, &l, &exe).await;
    {
        let mut s = sh();
        s.updating = false;
        match r {
            Ok(p) => s.update_ready = Some(p),
            Err(e) => {
                // An automatic try that fails is told once per version, so it doesn't nag every 6 hours.
                if !auto || s.update_told.as_deref() != Some(l.version.as_str()) {
                    s.update_told = Some(l.version.clone());
                    s.balloon = Some(("Update didn't finish".into(), cut(&e, 250)));
                }
            }
        }
    }
    post_refresh();
}

fn start_update(hwnd: HWND) {
    let Some(l) = sh().update.clone() else { return };
    let site = load_config().site;
    let notes = if l.notes.is_empty() { String::new() } else { format!("\n\n{}", cut(&l.notes, 400)) };
    let (t, c) = (
        w(&format!("Download CML Companion {} from {} and restart the app with it?{}", l.version, site, notes)),
        w("CML Companion"),
    );
    if unsafe { MessageBoxW(hwnd, t.as_ptr(), c.as_ptr(), MB_YESNO | MB_ICONQUESTION) } != IDYES {
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        message(hwnd, "Could not find the app file, so it can't update itself.");
        return;
    };
    sh().updating = true;
    let Some(rt) = rt() else { return };
    rt.spawn(fetch_update(site, l, exe, false));
}

/// Puts the downloaded app in place, starts it, and closes this copy.
fn finish_update(new: std::path::PathBuf) {
    let Ok(exe) = std::env::current_exe() else { return };
    if let Err(e) = crate::update::swap(&exe, &new) {
        balloon("Update didn't finish", &cut(&e, 250));
        return;
    }
    if let Err(e) = std::process::Command::new(&exe).env("CML_AFTER_UPDATE", "1").env("CML_UPDATED_FROM", VERSION).spawn() {
        balloon("Updated, but could not restart", &cut(&format!("Start CML Companion again. ({e})"), 250));
        return;
    }
    quit();
}

fn quit() {
    cancel_pairing();
    close_panel();
    if let (Some(r), Some(rt)) = (stop_run(true), rt()) {
        // Let the loop send the last seat time, but do not hang on a slow network.
        let _ = rt.block_on(async { tokio::time::timeout(Duration::from_secs(5), r.join).await });
    }
    remove_icon();
    if let Some(h) = with_ui(|u| u.hwnd) {
        unsafe { DestroyWindow(h) };
    }
}

// ---------------------------------------------------------------------------------------------
// Start with Windows (HKCU\...\Run)
// ---------------------------------------------------------------------------------------------

fn exe_command() -> Option<String> {
    std::env::current_exe().ok().map(|p| format!("\"{}\"", p.display()))
}

fn autostart_on() -> bool {
    let (key, name) = (w(RUN_KEY), w(RUN_VALUE));
    let mut buf = [0u16; 2048];
    let mut len = (buf.len() * 2) as u32;
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, null_mut(), buf.as_mut_ptr().cast(), &mut len) };
    if r != ERROR_SUCCESS {
        return false;
    }
    let n = (len as usize / 2).min(buf.len());
    let v = String::from_utf16_lossy(&buf[..n]);
    let v = v.trim_end_matches('\0');
    exe_command().is_some_and(|e| v.eq_ignore_ascii_case(&e))
}

fn set_autostart(on: bool) -> Result<(), String> {
    let (key_path, name) = (w(RUN_KEY), w(RUN_VALUE));
    let data = if on { w(&exe_command().ok_or("could not find this program's path")?) } else { Vec::new() };
    unsafe {
        let mut key: HKEY = null_mut();
        let r = RegCreateKeyExW(HKEY_CURRENT_USER, key_path.as_ptr(), 0, null(), REG_OPTION_NON_VOLATILE, KEY_SET_VALUE, null(), &mut key, null_mut());
        if r != ERROR_SUCCESS {
            return Err(format!("registry error {r}"));
        }
        let r = if on {
            RegSetValueExW(key, name.as_ptr(), 0, REG_SZ, data.as_ptr().cast(), (data.len() * 2) as u32)
        } else {
            match RegDeleteValueW(key, name.as_ptr()) {
                ERROR_FILE_NOT_FOUND => ERROR_SUCCESS,
                x => x,
            }
        };
        RegCloseKey(key);
        if r == ERROR_SUCCESS {
            Ok(())
        } else {
            Err(format!("registry error {r}"))
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The run loop, started from the passphrase window
// ---------------------------------------------------------------------------------------------

fn start_run(passphrase: Option<Passphrase>) {
    let cfg = load_config();
    if cfg.token.is_none() {
        open_pair();
        return;
    }
    let Some(rt) = rt() else { return };
    let id = RUN_ID.fetch_add(1, Ordering::SeqCst) + 1;
    let paused = with_ui(|u| u.paused).unwrap_or(false);
    let ctl = Arc::new(Control::new(paused));
    let sink: Sink = Arc::new(|n| {
        let mut s = sh();
        match n {
            Note::Say(l) | Note::Warn(l) => s.last_line = l,
            Note::Game(g) => s.game = Some(g),
            Note::Server(v) => {
                s.server = v;
                s.server_error = None;
            }
            Note::ServerError(e) => s.server_error = Some(e),
            Note::Sent { ok } => {
                if ok {
                    s.last_sent = Some(local_time());
                }
            }
        }
        drop(s);
        post_refresh();
    });
    {
        let mut s = sh();
        s.game = Some(GameLink::Waiting(None));
        s.run_ended = None;
    }
    let c2 = ctl.clone();
    let join = rt.spawn(async move {
        let end = run_loop(cfg, RunOpts { addr: DEFAULT_GAME.to_owned(), passphrase, mock: false }, c2, sink).await;
        let mut s = sh();
        if end != RunEnd::Refused {
            s.game = None;
        }
        s.run_ended = Some((id, end));
        drop(s);
        post_refresh();
    });
    let first = with_ui(|u| {
        u.run = Some(Running { id, ctl, join });
        !std::mem::replace(&mut u.told_tray, true)
    })
    .unwrap_or(false);
    tray_icon(NIM_MODIFY);
    if first && paused {
        balloon("CML Companion is running, sharing is paused", "You paused sharing, so nothing about the game is sent. Right-click the tray icon to resume.");
    } else if first {
        balloon(
            "CML Companion is running in the tray",
            "Right-click its icon for status, Pause sharing and more. If you can't see it, click ^ by the clock.",
        );
    }
}

// ---------------------------------------------------------------------------------------------
// The two small windows (pairing and passphrase)
// ---------------------------------------------------------------------------------------------

fn close_panel() {
    let (p, _) = PANEL.with(Cell::get);
    if p != 0 {
        PANEL.with(|c| c.set((0, 0)));
        unsafe { DestroyWindow(p as HWND) };
    }
}

/// A centred, fixed-size window with a client area of `cw` x `ch` (96-DPI units).
fn new_panel(kind: u8, title: &str, cw: i32, ch: i32) -> HWND {
    close_panel();
    let r = res();
    let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
    let ex = WS_EX_APPWINDOW | WS_EX_CONTROLPARENT;
    unsafe {
        let mut rc = RECT { left: 0, top: 0, right: scale(cw), bottom: scale(ch) };
        AdjustWindowRectEx(&mut rc, style, 0, ex);
        let (ww, wh) = (rc.right - rc.left, rc.bottom - rc.top);
        let mut wa = RECT { left: 0, top: 0, right: 1024, bottom: 768 };
        SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut wa as *mut RECT).cast(), 0);
        let x = wa.left + ((wa.right - wa.left) - ww).max(0) / 2;
        let y = wa.top + ((wa.bottom - wa.top) - wh).max(0) / 2;
        let (cls, t) = (w(PANEL_CLASS), w(title));
        let h = CreateWindowExW(ex, cls.as_ptr(), t.as_ptr(), style, x, y, ww, wh, null_mut(), null_mut(), r.hinst, null());
        if !h.is_null() {
            PANEL.with(|c| c.set((h as usize, kind)));
        }
        h
    }
}

#[allow(clippy::too_many_arguments)]
fn control(parent: HWND, class: &str, text: &str, style: u32, ex: u32, x: i32, y: i32, cw: i32, ch: i32, id: i32, font: HFONT) -> HWND {
    let (c, t) = (w(class), w(text));
    unsafe {
        let h = CreateWindowExW(
            ex,
            c.as_ptr(),
            t.as_ptr(),
            WS_CHILD | WS_VISIBLE | style,
            scale(x),
            scale(y),
            scale(cw),
            scale(ch),
            parent,
            id as usize as HMENU,
            res().hinst,
            null(),
        );
        SendMessageW(h, WM_SETFONT, font as WPARAM, 1);
        h
    }
}

fn set_text(parent: HWND, id: i32, text: &str) {
    let t = w(text);
    unsafe { SetWindowTextW(GetDlgItem(parent, id), t.as_ptr()) };
}

fn show_panel(h: HWND, focus: i32) {
    unsafe {
        ShowWindow(h, SW_SHOWNORMAL);
        SetForegroundWindow(h);
        SetFocus(GetDlgItem(h, focus));
    }
}

/// The host and path shown on the Open button, e.g. "cml.tools/pair".
fn short_url(url: &str) -> String {
    url.trim_start_matches("https://").trim_start_matches("http://").trim_end_matches('/').to_owned()
}

fn open_pair() {
    let site = load_config().site;
    let short = short_url(&format!("{site}/pair"));
    let h = new_panel(PANEL_PAIR, "CML Companion - Pair this PC", 440, 250);
    if h.is_null() {
        return;
    }
    let r = res();
    let intro = format!(
        "Link this PC to your CML.tools account:\r\n1. Press Open {short} and sign in with Discord.\r\n2. Type the code below, tick the box and press Pair this PC."
    );
    control(h, "STATIC", &intro, SS_LEFT | SS_NOPREFIX, 0, 16, 14, 408, 62, IDC_TEXT, r.font);
    control(h, "STATIC", "…", SS_CENTER | SS_NOPREFIX, 0, 16, 84, 408, 56, IDC_CODE, r.big);
    control(h, "STATIC", "", SS_CENTER | SS_NOPREFIX, 0, 16, 146, 408, 48, IDC_STATUS, r.font);
    control(h, "BUTTON", &format!("Open {short}"), (BS_DEFPUSHBUTTON as u32) | WS_TABSTOP, 0, 184, 208, 160, 28, IDOK, r.font);
    control(h, "BUTTON", "Close", (BS_PUSHBUTTON as u32) | WS_TABSTOP, 0, 352, 208, 72, 28, IDCANCEL, r.font);
    start_pairing();
    show_panel(h, IDOK);
}

fn start_pairing() {
    cancel_pairing();
    let Some(rt) = rt() else { return };
    let cancel = Arc::new(AtomicBool::new(false));
    with_ui(|u| u.pair_cancel = Some(cancel.clone()));
    sh().pair = PairView::Starting;
    let (p, _) = PANEL.with(Cell::get);
    if p != 0 {
        update_pair_panel(p as HWND, &PairView::Starting);
    }
    rt.spawn(async move {
        let set = |v: PairView, cancel: &AtomicBool| {
            if !cancel.load(Ordering::SeqCst) {
                sh().pair = v;
                post_refresh();
            }
        };
        let client = http();
        let mut cfg = load_config();
        match pair_start(&client, &cfg).await {
            Err(e) => set(PairView::Failed(e), &cancel),
            Ok(pc) => {
                set(PairView::Code { code: pc.code.clone(), url: pc.url.clone() }, &cancel);
                match pair_wait(&client, &mut cfg, &pc, &cancel).await {
                    Ok(handle) => set(PairView::Paired(handle), &cancel),
                    Err(e) => set(PairView::Failed(e), &cancel),
                }
            }
        }
    });
}

fn update_pair_panel(h: HWND, v: &PairView) {
    let site = load_config().site;
    let open = format!("Open {}", short_url(&format!("{site}/pair")));
    let (code, status, button, enabled) = match v {
        PairView::Idle | PairView::Starting => ("…".to_owned(), "Asking CML.tools for a pairing code…".to_owned(), open, false),
        PairView::Code { code, .. } => (
            format!("{}  {}", &code[..4.min(code.len())], &code[4.min(code.len())..]),
            "Waiting for you to enter the code on CML.tools. The code works for 10 minutes.".to_owned(),
            open,
            true,
        ),
        PairView::Paired(name) => ("Paired".to_owned(), format!("Paired as {name}."), "Continue".to_owned(), true),
        PairView::Failed(e) => ("-".to_owned(), cut(e, 160), "Try again".to_owned(), true),
    };
    set_text(h, IDC_CODE, &code);
    set_text(h, IDC_STATUS, &status);
    set_text(h, IDOK, &button);
    unsafe { EnableWindow(GetDlgItem(h, IDOK), enabled as i32) };
}

fn pair_ok(h: HWND) {
    let v = sh().pair.clone();
    match v {
        PairView::Code { url, .. } => open_url(&url),
        PairView::Paired(_) => {
            sh().pair = PairView::Idle;
            with_ui(|u| u.pair_cancel = None);
            unsafe { DestroyWindow(h) };
            if !running() {
                open_pass(None);
            }
        }
        PairView::Failed(_) => start_pairing(),
        _ => {}
    }
}

fn open_pass(error: Option<&str>) {
    let h = new_panel(PANEL_PASS, "CML Companion - Game Telemetry passphrase", 440, 212);
    if h.is_null() {
        return;
    }
    let r = res();
    control(
        h,
        "STATIC",
        "Paste your Game Telemetry passphrase to start sharing. It is saved on this PC, encrypted for your Windows account, and never sent to CML.tools. If you make a new one in the game, the app asks again.",
        SS_LEFT | SS_NOPREFIX,
        0,
        16,
        14,
        408,
        48,
        IDC_TEXT,
        r.font,
    );
    control(h, "STATIC", HINT, SS_LEFT | SS_NOPREFIX, 0, 16, 64, 408, 34, IDC_HINT, r.font);
    control(h, "EDIT", "", (ES_PASSWORD | ES_AUTOHSCROLL) as u32 | WS_TABSTOP, WS_EX_CLIENTEDGE, 16, 104, 318, 26, IDC_EDIT, r.font);
    control(h, "BUTTON", "Paste", (BS_PUSHBUTTON as u32) | WS_TABSTOP, 0, 344, 103, 80, 28, IDC_PASTE, r.font);
    control(h, "STATIC", error.unwrap_or(""), SS_LEFT | SS_NOPREFIX, 0, 16, 138, 408, 32, IDC_STATUS, r.font);
    control(h, "BUTTON", "Start sharing", (BS_DEFPUSHBUTTON as u32) | WS_TABSTOP, 0, 214, 172, 120, 28, IDOK, r.font);
    control(h, "BUTTON", "Cancel", (BS_PUSHBUTTON as u32) | WS_TABSTOP, 0, 344, 172, 80, 28, IDCANCEL, r.font);
    show_panel(h, IDC_EDIT);
}

fn pass_paste(h: HWND) {
    unsafe {
        let e = GetDlgItem(h, IDC_EDIT);
        SetFocus(e);
        SendMessageW(e, EM_SETSEL, 0, -1);
        SendMessageW(e, WM_PASTE, 0, 0);
    }
}

fn pass_ok(h: HWND) {
    let e = unsafe { GetDlgItem(h, IDC_EDIT) };
    let n = unsafe { GetWindowTextLengthW(e) }.max(0) as usize;
    let mut buf = vec![0u16; n + 1];
    let got = unsafe { GetWindowTextW(e, buf.as_mut_ptr(), buf.len() as i32) }.max(0) as usize;
    let mut text = String::from_utf16_lossy(&buf[..got.min(n)]);
    buf.iter_mut().for_each(|c| *c = 0);
    let wipe = |t: &mut String| {
        // Best effort: overwrite our copy of the passphrase (zero bytes are valid UTF-8).
        unsafe { t.as_bytes_mut().iter_mut().for_each(|b| *b = 0) };
    };
    if text.trim().is_empty() {
        set_text(h, IDC_STATUS, "Paste the passphrase from the game first.");
        unsafe { SetFocus(e) };
        return;
    }
    match Passphrase::parse(&text) {
        Err(err) => {
            wipe(&mut text);
            set_text(h, IDC_STATUS, &format!("That passphrase is not valid: {err}"));
            unsafe { SetFocus(e) };
        }
        Ok(p) => {
            set_text(h, IDC_EDIT, "");
            if BLOCKING.with(Cell::get) {
                BLOCK_RESULT.with(|r| *r.borrow_mut() = Some(text));
                unsafe { DestroyWindow(h) };
            } else {
                if !crate::secret::save(&text) {
                    sh().balloon = Some(("Passphrase not saved".into(), "It works for now, but you'll be asked again next time.".into()));
                }
                wipe(&mut text);
                unsafe { DestroyWindow(h) };
                start_run(p);
            }
        }
    }
}

unsafe extern "system" fn panel_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let kind = {
        let (p, k) = PANEL.with(Cell::get);
        if p == hwnd as usize {
            k
        } else {
            0
        }
    };
    match msg {
        WM_COMMAND => {
            let id = (wp & 0xffff) as i32;
            let code = ((wp >> 16) & 0xffff) as u32;
            if code == BN_CLICKED {
                match (kind, id) {
                    (_, IDCANCEL) => {
                        if kind == PANEL_PAIR && !matches!(sh().pair, PairView::Paired(_)) {
                            cancel_pairing();
                            sh().pair = PairView::Idle;
                        }
                        DestroyWindow(hwnd);
                    }
                    (PANEL_PAIR, IDOK) => pair_ok(hwnd),
                    (PANEL_PASS, IDOK) => pass_ok(hwnd),
                    (PANEL_PASS, IDC_PASTE) => pass_paste(hwnd),
                    _ => {}
                }
            }
            0
        }
        // Enter presses the first button (IsDialogMessage asks for it).
        DM_GETDEFID => ((DC_HASDEFID << 16) | IDOK as u32) as LRESULT,
        WM_CTLCOLORSTATIC => {
            let dc = wp as HDC;
            if kind == PANEL_PASS && GetDlgCtrlID(lp as HWND) == IDC_STATUS {
                SetTextColor(dc, 0x0000_00B0); // dark red (0x00BBGGRR)
            }
            SetBkMode(dc, TRANSPARENT as i32);
            GetSysColorBrush(COLOR_BTNFACE) as LRESULT
        }
        WM_CLOSE => {
            SendMessageW(hwnd, WM_COMMAND, IDCANCEL as usize, 0);
            0
        }
        WM_DESTROY => {
            PANEL.with(|c| {
                if c.get().0 == hwnd as usize {
                    c.set((0, 0));
                }
            });
            if BLOCKING.with(Cell::get) {
                PostQuitMessage(0);
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
