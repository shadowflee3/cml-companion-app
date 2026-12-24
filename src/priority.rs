//! Keeps the app out of the game's way: when the processor or the disk is busy, Windows serves other programs first.
//! On other systems these do nothing.

#[cfg(windows)]
use windows_sys::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN, THREAD_MODE_BACKGROUND_END,
    THREAD_PRIORITY_BELOW_NORMAL,
};

/// For the threads that read telemetry and upload. The window thread keeps its normal priority, so that the menu opens
/// at once, and so do programs that it starts, such as the browser for pairing.
pub fn below_normal() {
    #[cfg(windows)]
    // SAFETY: the calls take no pointers. If Windows refuses, the priority stays normal.
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
}

/// Runs work on this thread that only gets processor and disk time that nothing else wants.
pub fn while_idle<T>(work: impl FnOnce() -> T) -> T {
    #[cfg(windows)]
    let _background = Background::begin();
    work()
}

/// Ends the background mode also when the work panics, because the thread is used again.
#[cfg(windows)]
struct Background;

#[cfg(windows)]
impl Background {
    fn begin() -> Self {
        // SAFETY: as above.
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) };
        Background
    }
}

#[cfg(windows)]
impl Drop for Background {
    fn drop(&mut self) {
        // SAFETY: as above.
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_END) };
    }
}
