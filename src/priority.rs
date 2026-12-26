//! Keeps the app out of the game's way: when the processor or the disk is busy, the system serves other programs first.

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
    #[cfg(target_os = "linux")]
    be_nice(5);
}

/// Runs work on this thread that only gets processor and disk time that nothing else wants.
#[cfg(windows)]
pub fn while_idle<T: Send>(work: impl FnOnce() -> T + Send) -> T {
    let _background = Background::begin();
    work()
}

/// Runs work that only gets processor and disk time that nothing else wants. Linux doesn't let a thread raise its
/// priority again, so this uses a new thread.
#[cfg(target_os = "linux")]
pub fn while_idle<T: Send>(work: impl FnOnce() -> T + Send) -> T {
    let result = std::thread::scope(|scope| {
        let work = || {
            // The lowest one. The disk follows it, unless a program chose something else.
            be_nice(19);
            work()
        };
        scope.spawn(work).join()
    });
    result.unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}

/// On Linux this counts for the calling thread only, and 0 means that thread.
#[cfg(target_os = "linux")]
fn be_nice(value: i32) {
    // SAFETY: the call takes no pointers. If it fails, the priority stays as it is.
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, 0, value);
    }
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
