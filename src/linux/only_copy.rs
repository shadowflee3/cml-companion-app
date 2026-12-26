//! Makes sure that one copy runs at a time, and lets a second start talk to the first one.
//!
//! The copy that runs holds a lock on a file. The system drops the lock when the process ends, however that happens. The
//! tray app also listens on a socket next to that file, for `show` and `quit`. Both are in the member's own runtime
//! folder, which other accounts can't open.

use std::fs::{File, Permissions};
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixListener;
use tokio::sync::mpsc::UnboundedSender;

use super::Event;
use crate::{config, desktop};

/// How long `cml-companion quit` waits for the running copy. Longer than the running copy waits for its last upload.
const QUIT_TIMEOUT: Duration = Duration::from_secs(10);
const PATIENCE: Duration = Duration::from_secs(2);

/// What a second start can ask of the first one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Word {
    /// Show the window.
    Show,
    Quit,
}

impl Word {
    /// These must stay the same between versions, because a new version sends them to an older one.
    fn text(self) -> &'static str {
        match self {
            Word::Show => "show",
            Word::Quit => "quit",
        }
    }

    fn from_text(text: &[u8]) -> Option<Self> {
        [Word::Show, Word::Quit].into_iter().find(|word| word.text().as_bytes() == text)
    }
}

/// `$XDG_RUNTIME_DIR`, or the folder of the settings where there is none.
fn path(name: &str) -> PathBuf {
    let folder = dirs::runtime_dir().or_else(|| config::path().parent().map(PathBuf::from));
    folder.unwrap_or_default().join(name)
}

fn socket() -> PathBuf {
    path("cml-companion.sock")
}

/// Held while the tray app or the `run` command runs.
pub struct OnlyCopy(#[allow(dead_code)] File);

impl OnlyCopy {
    pub fn claim() -> Option<Self> {
        desktop::updates::claim_only_copy(Self::try_claim)
    }

    fn try_claim() -> Option<Self> {
        let path = path("cml-companion.lock");
        std::fs::create_dir_all(path.parent()?).ok()?;
        let file = File::create(path).ok()?;
        file.try_lock().ok().map(|()| OnlyCopy(file))
    }
}

/// Passes this on to the running copy. False when it doesn't listen, as with `cml-companion run`.
pub fn tell_running_copy(word: Word) -> bool {
    let tell = || {
        let mut socket = UnixStream::connect(socket())?;
        socket.set_read_timeout(Some(PATIENCE))?;
        socket.write_all(word.text().as_bytes())?;
        socket.shutdown(std::net::Shutdown::Write)?;
        socket.read_exact(&mut [0; 2])
    };
    tell().is_ok()
}

/// `cml-companion quit`: asks a running copy to close, and waits until it has ended. True when none runs any more.
pub fn quit_running_copy() -> bool {
    if OnlyCopy::try_claim().is_some() {
        return true;
    }
    if !tell_running_copy(Word::Quit) {
        return false;
    }
    let started = Instant::now();
    while started.elapsed() < QUIT_TIMEOUT {
        std::thread::sleep(Duration::from_millis(100));
        if OnlyCopy::try_claim().is_some() {
            return true;
        }
    }
    false
}

/// Listens for a second start. Only the copy that holds the lock calls this, so a socket that is there already is a
/// leftover. Without the socket the app works too, but a second start can't reach it.
pub fn listen(events: UnboundedSender<Event>) -> std::io::Result<()> {
    let path = socket();
    // It is usually not there.
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path)?;
    std::fs::set_permissions(&path, Permissions::from_mode(0o600))?;
    tokio::spawn(async move {
        loop {
            let Ok((mut caller, _)) = listener.accept().await else {
                tokio::time::sleep(PATIENCE).await;
                continue;
            };
            let mut text = Vec::new();
            let mut start = (&mut caller).take(16);
            if !matches!(tokio::time::timeout(PATIENCE, start.read_to_end(&mut text)).await, Ok(Ok(_))) {
                continue;
            }
            if let Some(word) = Word::from_text(&text) {
                // The caller may be gone already. The word counts anyway.
                let _ = caller.write_all(b"ok").await;
                let _ = events.send(Event::Told(word));
            }
        }
    });
    Ok(())
}

/// At the end of the app.
pub fn stop_listening() {
    let _ = std::fs::remove_file(socket());
}
