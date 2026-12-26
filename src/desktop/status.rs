//! What the app is doing, in words and as one of three colours.

use super::{is_paired, shared, shorten, APP_NAME};
use crate::icon_draw::{ACCENT_ATTN, ACCENT_IDLE, ACCENT_ON};
use crate::session::GameLink;
use crate::settings::{Settings, ShareMode};
use crate::site::SiteError;

/// What the colour of the icon says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mood {
    Sharing,
    /// Waiting for the game, paused, or sharing is off.
    Idle,
    /// The member has to do something first, such as pairing or entering the passphrase.
    NeedsYou,
}

impl Mood {
    pub fn color(self) -> [u8; 3] {
        match self {
            Mood::Sharing => ACCENT_ON,
            Mood::Idle => ACCENT_IDLE,
            Mood::NeedsYou => ACCENT_ATTN,
        }
    }
}

/// `running` says whether there is a session, and `paused` whether the member paused sharing.
pub fn mood(running: bool, paused: bool) -> Mood {
    let shared = shared();
    let refused = shared.game == Some(GameLink::Refused) || shared.settings_error == Some(SiteError::NotPaired);
    let connected = shared.game == Some(GameLink::Connected);
    if refused || !running {
        Mood::NeedsYou
    } else if connected && !paused && shared.settings.as_ref().is_some_and(Settings::may_send) {
        Mood::Sharing
    } else {
        Mood::Idle
    }
}

/// The name of the app, and the first and the last status line.
pub fn tooltip(running: bool, paused: bool, max: usize) -> String {
    let lines = lines(running, paused);
    let mut text = APP_NAME.to_owned();
    for (i, line) in lines.iter().enumerate() {
        if i == 0 || i == lines.len() - 1 {
            text = text + "\n" + line;
        }
    }
    shorten(&text, max)
}

/// What the app is doing, line by line. The menu shows all of it.
pub fn lines(running: bool, paused: bool) -> Vec<String> {
    if !is_paired() {
        return vec!["Not paired with CML.tools".into()];
    }
    let shared = shared();
    let game = match shared.game {
        Some(GameLink::Refused) => "The game refused the passphrase",
        _ if !running => "Not reading the game (passphrase needed)",
        Some(GameLink::Connected) => "Connected to game",
        _ => "Waiting for game",
    };
    let mut lines = vec![game.to_owned()];
    if paused {
        lines.push("Sharing paused on this PC".into());
    }
    match (&shared.settings, &shared.settings_error) {
        (Some(settings), _) => {
            if !settings.uploads_enabled {
                lines.push("Uploads are switched off on the server".into());
            }
            if !paused {
                lines.push(sharing_line(settings).into());
            }
        }
        (None, Some(error)) => lines.push(format!("CML.tools: {}", shorten(&error.to_string(), 60))),
        (None, None) => lines.push("CML.tools settings not read yet".into()),
    }
    lines.push(shared.last_sent.as_ref().map_or("Nothing sent yet".into(), |time| format!("Last sent {time}")));
    lines
}

fn sharing_line(settings: &Settings) -> &'static str {
    match (settings.sharing, settings.share_mode, &settings.live_op) {
        (false, _, _) => "Sharing off",
        (true, ShareMode::Always, _) => "Sharing on",
        (true, ShareMode::DuringOps, Some(_)) => "Sharing on (live ops only, one is live)",
        (true, ShareMode::DuringOps, None) => "Sharing on (live ops only, none is live)",
        (true, ShareMode::Unknown, _) => "Sharing setting not understood, nothing is sent",
    }
}
