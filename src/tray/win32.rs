//! Small safe wrappers around the Win32 calls that the tray app uses.

use std::cell::OnceCell;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{GlobalFree, HWND, LPARAM, WPARAM};
use windows_sys::Win32::Globalization::{GetTimeFormatEx, TIME_NOSECONDS};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::System::Ole::CF_UNICODETEXT;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::icon_draw::draw_icon;

pub const APP_NAME: &str = "CML Companion";

/// The text as Windows wants it: UTF-16 with a 0 at the end.
pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

/// Copies the text into a fixed buffer, cut to fit, with a 0 at the end.
pub fn copy_wide(buffer: &mut [u16], text: &str) {
    let Some(room) = buffer.len().checked_sub(1) else {
        return;
    };
    buffer.fill(0);
    for (place, unit) in buffer[..room].iter_mut().zip(text.encode_utf16()) {
        *place = unit;
    }
}

/// The text cut to at most `max` characters.
pub fn shorten(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    text.chars().take(max.saturating_sub(1)).chain(Some('…')).collect()
}

/// The time as the member's own clock shows it, without seconds.
pub fn local_time() -> String {
    let mut buffer = [0u16; 64];
    // SAFETY: the buffer and its length belong together. The other arguments may be null.
    let length =
        unsafe { GetTimeFormatEx(null(), TIME_NOSECONDS, null(), null(), buffer.as_mut_ptr(), buffer.len() as i32) };
    // The length counts the 0 at the end.
    match usize::try_from(length) {
        Ok(length) if length > 1 => String::from_utf16_lossy(&buffer[..length - 1]),
        _ => "now".into(),
    }
}

fn message_box(owner: HWND, text: &str, style: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    let (text, title) = (wide(text), wide(APP_NAME));
    // SAFETY: both texts end with a 0 and live until the call returns.
    unsafe { MessageBoxW(owner, text.as_ptr(), title.as_ptr(), style) }
}

pub fn tell(owner: HWND, text: &str) {
    message_box(owner, text, MB_OK | MB_ICONINFORMATION);
}

pub fn ask(owner: HWND, question: &str) -> bool {
    message_box(owner, question, MB_YESNO | MB_ICONQUESTION) == IDYES
}

/// Opens a web page in the member's browser. Anything but an allowed site address is ignored.
pub fn open_page(url: &str) {
    if !crate::address::site_allowed(url) {
        return;
    }
    let (verb, url) = (wide("open"), wide(url));
    // SAFETY: both texts end with a 0 and live until the call returns. The other arguments may be null.
    unsafe { ShellExecuteW(null_mut(), verb.as_ptr(), url.as_ptr(), null(), null(), SW_SHOWNORMAL) };
}

pub fn copy_to_clipboard(window: HWND, text: &str) -> bool {
    let text = wide(text);
    // SAFETY: the block is as large as the text, and is unlocked before it is handed over. From then on it is Windows',
    // and it is only freed here when Windows didn't take it. The clipboard is closed on every way out.
    unsafe {
        if OpenClipboard(window) == 0 {
            return false;
        }
        EmptyClipboard();
        let block = GlobalAlloc(GMEM_MOVEABLE, std::mem::size_of_val(text.as_slice()));
        let place = GlobalLock(block).cast::<u16>();
        let mut taken = false;
        if !place.is_null() {
            std::ptr::copy_nonoverlapping(text.as_ptr(), place, text.len());
            GlobalUnlock(block);
            taken = !SetClipboardData(CF_UNICODETEXT.into(), block).is_null();
        }
        if !taken && !block.is_null() {
            GlobalFree(block);
        }
        CloseClipboard();
        taken
    }
}

pub fn bring_to_front(window: HWND) {
    // SAFETY: a window handle that is no longer valid only makes these calls fail.
    unsafe {
        ShowWindow(window, SW_RESTORE);
        SetForegroundWindow(window);
    }
}

pub fn destroy(window: HWND) {
    // SAFETY: a window handle that is no longer valid only makes this call fail.
    unsafe { DestroyWindow(window) };
}

/// Fonts, icons and the screen scale. Made once, on the window thread, and kept until the app ends.
#[derive(Clone, Copy)]
pub struct Look {
    dpi: i32,
    pub instance: windows_sys::Win32::Foundation::HINSTANCE,
    pub font: HFONT,
    pub big_font: HFONT,
    pub icon: HICON,
    pub small_icon: HICON,
}

impl Look {
    pub fn get() -> Look {
        thread_local!(static LOOK: OnceCell<Look> = const { OnceCell::new() });
        LOOK.with(|look| *look.get_or_init(Look::new))
    }

    fn new() -> Look {
        // SAFETY: a null name asks for this program itself.
        let instance = unsafe { GetModuleHandleW(null()) };
        let dpi = screen_dpi();
        let (font, big_font) = fonts(dpi);
        Look { dpi, instance, font, big_font, icon: icon(SM_CXICON), small_icon: icon(SM_CXSMICON) }
    }

    /// A size in 96-DPI units, scaled to the screen.
    pub fn scale(&self, size: i32) -> i32 {
        size * self.dpi / 96
    }
}

fn screen_dpi() -> i32 {
    // SAFETY: a null window asks for the whole screen. The device context is given back.
    unsafe {
        let screen = GetDC(null_mut());
        if screen.is_null() {
            return 96;
        }
        let dpi = GetDeviceCaps(screen, LOGPIXELSY as i32);
        ReleaseDC(null_mut(), screen);
        dpi.max(96)
    }
}

/// The normal Windows font, and a big bold one for the pairing code.
fn fonts(dpi: i32) -> (HFONT, HFONT) {
    // SAFETY: NONCLIENTMETRICSW is plain data, for which all zeros is a valid value. Its size is filled in, as the call
    // needs.
    unsafe {
        let mut metrics: NONCLIENTMETRICSW = std::mem::zeroed();
        metrics.cbSize = size_of::<NONCLIENTMETRICSW>() as u32;
        let ok = SystemParametersInfoW(SPI_GETNONCLIENTMETRICS, metrics.cbSize, (&raw mut metrics).cast(), 0);
        if ok == 0 {
            let font = GetStockObject(DEFAULT_GUI_FONT);
            return (font, font);
        }
        let mut description = metrics.lfMessageFont;
        let font = CreateFontIndirectW(&raw const description);
        // 28 points.
        description.lfHeight = -(28 * dpi / 72);
        description.lfWeight = FW_BOLD as i32;
        (font, CreateFontIndirectW(&raw const description))
    }
}

fn icon(size: SYSTEM_METRICS_INDEX) -> HICON {
    make_icon(size, crate::icon_draw::ACCENT_ON)
}

/// Makes a Windows icon from the drawing in icon_draw.rs. `metric` is the system's name for the size.
pub fn make_icon(metric: SYSTEM_METRICS_INDEX, accent: [u8; 3]) -> HICON {
    // SAFETY: this call only reads a number.
    let size = unsafe { GetSystemMetrics(metric) }.clamp(16, 256);
    let rgba = draw_icon(size.unsigned_abs(), accent);
    // SAFETY: BITMAPINFO is plain data, for which all zeros is a valid value. CreateDIBSection makes a bitmap of
    // size x size pixels of 4 bytes, which is the length of `rgba`; `bits` is only used after the check that it was
    // made. The mask has the row length that CreateBitmap needs. The icon holds copies, so both bitmaps are deleted.
    unsafe {
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = size;
        info.bmiHeader.biHeight = -size; // Negative means that the top row comes first.
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = BI_RGB;
        let mut bits = null_mut();
        let color = CreateDIBSection(null_mut(), &raw const info, DIB_RGB_COLORS, &raw mut bits, null_mut(), 0);
        if color.is_null() || bits.is_null() {
            return LoadIconW(null_mut(), IDI_APPLICATION);
        }
        let pixels = std::slice::from_raw_parts_mut(bits.cast::<u8>(), rgba.len());
        for (bgra, rgba) in pixels.chunks_exact_mut(4).zip(rgba.chunks_exact(4)) {
            bgra.copy_from_slice(&[rgba[2], rgba[1], rgba[0], rgba[3]]);
        }
        // An empty mask: the alpha values decide what is see-through. Its rows are padded to 16 bits.
        let side = size.unsigned_abs() as usize;
        let empty = vec![0u8; side.div_ceil(16) * 2 * side];
        let mask = CreateBitmap(size, size, 1, 1, empty.as_ptr().cast());
        let parts = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
        let icon = CreateIconIndirect(&raw const parts);
        DeleteObject(color);
        DeleteObject(mask);
        if icon.is_null() {
            return LoadIconW(null_mut(), IDI_APPLICATION);
        }
        icon
    }
}

/// Makes a kind of window known to Windows. `procedure` gets its messages.
pub fn register_class(name: &str, procedure: WNDPROC) {
    let look = Look::get();
    let name = wide(name);
    // SAFETY: the name ends with a 0 and lives until the call returns; Windows keeps its own copy.
    unsafe {
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: 0,
            lpfnWndProc: procedure,
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: look.instance,
            hIcon: look.icon,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: (COLOR_BTNFACE + 1) as usize as HBRUSH,
            lpszMenuName: null(),
            lpszClassName: name.as_ptr(),
            hIconSm: look.small_icon,
        };
        RegisterClassExW(&raw const class);
    }
}

/// Position and size of a window or control: x, y, width, height.
pub type Area = (i32, i32, i32, i32);

pub fn create_window(class: &str, title: &str, style: WINDOW_STYLE, ex_style: WINDOW_EX_STYLE, area: Area) -> HWND {
    create(class, title, style, ex_style, area, null_mut(), 0)
}

/// Adds a control, such as a button, to a window. `area` is in 96-DPI units.
pub fn add_control(window: HWND, class: &str, text: &str, style: WINDOW_STYLE, (x, y, w, h): Area, id: i32) -> HWND {
    let look = Look::get();
    let area = (look.scale(x), look.scale(y), look.scale(w), look.scale(h));
    let ex_style = if class == "EDIT" { WS_EX_CLIENTEDGE } else { 0 };
    let control = create(class, text, WS_CHILD | WS_VISIBLE | style, ex_style, area, window, id);
    set_font(control, look.font);
    control
}

fn create(class: &str, text: &str, style: u32, ex_style: u32, (x, y, w, h): Area, parent: HWND, id: i32) -> HWND {
    let (class, text) = (wide(class), wide(text));
    let instance = Look::get().instance;
    // For a control, the menu argument holds its number.
    let id = id as usize as HMENU;
    // SAFETY: both texts end with a 0 and live until the call returns. The parent may be null.
    unsafe { CreateWindowExW(ex_style, class.as_ptr(), text.as_ptr(), style, x, y, w, h, parent, id, instance, null()) }
}

pub fn set_font(control: HWND, font: HFONT) {
    send(control, WM_SETFONT, font as WPARAM, 1);
}

/// Only for messages whose arguments are plain numbers or handles.
fn send(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) {
    // SAFETY: the callers, all in this file, only send messages without pointers.
    unsafe { SendMessageW(window, message, wparam, lparam) };
}

fn control(window: HWND, id: i32) -> HWND {
    // SAFETY: an unknown control gives null, which the calls that use it accept.
    unsafe { GetDlgItem(window, id) }
}

pub fn set_text(window: HWND, id: i32, text: &str) {
    let text = wide(text);
    // SAFETY: the text ends with a 0 and lives until the call returns.
    unsafe { SetWindowTextW(control(window, id), text.as_ptr()) };
}

/// The text of a control, as Windows gives it: UTF-16, without the 0 at the end.
pub fn text_of(window: HWND, id: i32) -> Vec<u16> {
    let control = control(window, id);
    // SAFETY: the buffer has room for the text and the 0 at the end, and its length is given.
    unsafe {
        let length = GetWindowTextLengthW(control).unsigned_abs() as usize;
        let mut buffer = vec![0u16; length + 1];
        let copied = GetWindowTextW(control, buffer.as_mut_ptr(), buffer.len() as i32).unsigned_abs() as usize;
        buffer.truncate(copied.min(length));
        buffer
    }
}

pub fn enable(window: HWND, id: i32, on: bool) {
    // SAFETY: a missing control only makes this call fail.
    unsafe { EnableWindow(control(window, id), on.into()) };
}

pub fn focus(window: HWND, id: i32) {
    // SAFETY: a missing control only makes this call fail.
    unsafe { SetFocus(control(window, id)) };
}

/// Replaces the text of an edit control with what is on the clipboard.
pub fn paste_into(window: HWND, id: i32) {
    const EM_SETSEL: u32 = 0x00B1;
    focus(window, id);
    send(control(window, id), EM_SETSEL, 0, -1);
    send(control(window, id), WM_PASTE, 0, 0);
}
