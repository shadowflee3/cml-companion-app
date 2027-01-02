//! Asks the game where the member is. Its telemetry only names the place, such as Daymar, and `/showlocation` in the
//! game's chat copies the exact position to the clipboard. The app types that command for one tap on the Edge screen
//! ("Send my spot" or "Check where I am"), on Windows only. Nothing in the app does it by itself. Elsewhere, and for who
//! prefers that, the member types it and pastes the answer into the page.

#[cfg(windows)]
mod typing;

use std::time::Duration;

use tokio::sync::Mutex;
use tokio::time::Instant;

/// Two tries are never closer together than this.
#[cfg_attr(not(windows), expect(dead_code))]
const GAP: Duration = Duration::from_secs(3);
/// The longest text that is looked at. The game's answer has about 70 letters.
const MAX_ANSWER: usize = 200;

/// Whether the app can type the command itself on this system.
pub const CAN_TYPE: bool = cfg!(windows);

/// A position in metres, seen from the middle of the star system.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Spot {
    /// Reads the game's answer: `Coordinates: x:-18930612193.86 y:-2609992498.33 z:-232631.65`. None for any other text.
    pub fn read(text: &str) -> Option<Self> {
        if text.len() > MAX_ANSWER {
            return None;
        }
        let (_, rest) = text.split_once("x:")?;
        let (x, rest) = rest.split_once("y:")?;
        let (y, z) = rest.split_once("z:")?;
        let number = |text: &str| text.trim().parse().ok().filter(|value: &f64| value.is_finite());
        Some(Spot { x: number(x)?, y: number(y)?, z: number(z)? })
    }
}

/// The game's chat, for one try at a time.
#[derive(Default)]
pub struct Chat {
    #[cfg_attr(not(windows), expect(dead_code))]
    last_try: Mutex<Option<Instant>>,
}

impl Chat {
    /// Types the command, and waits for the answer. The error is a word that the page has a text for (spot.js).
    #[cfg(windows)]
    pub async fn ask(&self) -> Result<Spot, &'static str> {
        let Ok(mut last_try) = self.last_try.try_lock() else {
            return Err("rate_limited");
        };
        if last_try.is_some_and(|last| last.elapsed() < GAP) {
            return Err("rate_limited");
        }
        let answer = tokio::task::spawn_blocking(typing::ask).await.unwrap_or(Err("no_spot"));
        *last_try = Some(Instant::now());
        answer
    }

    #[cfg(not(windows))]
    pub async fn ask(&self) -> Result<Spot, &'static str> {
        Err("by_hand")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_the_game_copies_and_nothing_else() {
        let spot = Spot { x: -18930612193.86, y: -2609992498.33, z: -232631.65 };
        for text in [
            "Coordinates: x:-18930612193.86 y:-2609992498.33 z:-232631.65",
            "  Coordinates: x: -18930612193.86 y: -2609992498.33 z: -232631.65\r\n",
        ] {
            assert_eq!(Spot::read(text), Some(spot), "{text}");
        }
        for text in
            ["", "/showlocation", "x:1 y:2", "x:1 y:2 z:", "x:1 y:2 z:3 and more", "x:inf y:2 z:3", "x:1 y:NaN z:3"]
        {
            assert_eq!(Spot::read(text), None, "{text}");
        }
        assert_eq!(Spot::read(&format!("x:1 y:2 z:3{}", " ".repeat(MAX_ANSWER))), None);
    }
}
