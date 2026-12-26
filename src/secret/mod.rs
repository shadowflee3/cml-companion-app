//! Keeps the Game Telemetry passphrase on this PC, so that the member doesn't have to paste it at each start. It is only
//! used to talk to the game on this PC. It is deleted when the game refuses it, by "Forget saved passphrase" in the menu,
//! and by Unpair.
//!
//! Windows encrypts it for the member's account. On Linux it is in the desktop's keyring. It is never saved as plain text:
//! where neither works, the app asks again at the next start.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
pub use linux::{forget, load, save};
#[cfg(windows)]
pub use windows::{forget, is_saved, load, save};
