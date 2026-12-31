//! The kill feed: deaths from Game.log. Off until the member turns it on under My profile.
//! Here and in party.rs names of players other than the member leave the PC, and nowhere else.
//!
//! The game's telemetry only says that the player went down or died. Game.log usually has a line for each death that
//! the player's game saw, with the victim, the killer, the weapon and the damage type:
//!   <2026-12-23T06:10:03.524Z> [Notice] <Actor Death> CActor::Kill: 'Victim' [2001] in zone 'ANVL_Hornet_F7A_Mk2_123'
//!   killed by 'Killer' [2002] using 'KLWE_LaserRepeater_S3_456' [Class KLWE_LaserRepeater_S3] with damage type
//!   'VehicleDestruction' from direction x: 0, y: 0, z: 0 [Team_ActorTech][Actor]
//! Only those fields are sent, and the zone only with location sharing on.
//!
//! CIG can change that line with any patch. A death line that the app can't read is kept in `kill-lines-unread.txt`,
//! next to the settings file, so that a member can show it to whoever fixes the app. It is never uploaded.

use std::io::Write;
use std::path::PathBuf;

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::gamelog::{self, Tail};
use crate::time;

const MARK: &str = "<Actor Death>";
/// Longest name, and longest damage type, that is sent.
const MAX_NAME: usize = 80;
const MAX_DAMAGE: usize = 40;
/// Limits for the file with unread death lines.
const MAX_UNREAD_LINES: usize = 50;
const MAX_UNREAD_LENGTH: usize = 600;

#[derive(Debug, Clone, PartialEq)]
struct Kill {
    at: Option<String>,
    victim: String,
    killer: String,
    weapon: String,
    damage: String,
    zone: String,
}

/// Reads a death line. None when a name is missing.
fn parse(line: &str) -> Option<Kill> {
    let name = |key| quoted_after(line, key).filter(|name| !name.is_empty()).map(|name| clean(name, MAX_NAME));
    let thing = |key| clean(without_id(quoted_after(line, key).unwrap_or_default()), MAX_NAME);
    Some(Kill {
        at: timestamp(line),
        victim: name("Kill: '")?,
        killer: name("killed by '")?,
        weapon: thing("using '"),
        damage: clean(quoted_after(line, "damage type '").unwrap_or_default(), MAX_DAMAGE),
        zone: thing("in zone '"),
    })
}

/// The text between `key` and the next single quote.
fn quoted_after<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let (_, rest) = line.split_once(key)?;
    rest.split_once('\'').map(|(text, _)| text)
}

/// The time at the start of the line, if it looks like one: `<2026-12-23T06:10:03.524Z>`.
fn timestamp(line: &str) -> Option<String> {
    let (time, _) = line.strip_prefix('<')?.split_once('>')?;
    let digits = time.bytes().filter(u8::is_ascii_digit).count();
    (time.len() >= 19 && time.is_ascii() && digits >= 14).then(|| time.to_owned())
}

/// The game adds a number to every object: `KLWE_LaserRepeater_S3_456` is a `KLWE_LaserRepeater_S3`.
fn without_id(name: &str) -> &str {
    match name.rsplit_once('_') {
        Some((base, id)) if !base.is_empty() && id.len() >= 3 && id.bytes().all(|b| b.is_ascii_digit()) => base,
        _ => name,
    }
}

fn clean(text: &str, max: usize) -> String {
    text.trim().chars().filter(|c| !c.is_control()).take(max).collect()
}

/// What is sent for a death line. The id comes from the line itself, so the site stores a death only once, even if two
/// copies of the app read the same log.
fn event(line: &str, kill: Kill, share_location: bool) -> Value {
    let id: String = Sha256::digest(line).iter().take(12).map(|byte| format!("{byte:02x}")).collect();
    let mut event = json!({
        "id": format!("kl-{id}"),
        "kind": "kill_log",
        "t": kill.at.unwrap_or_else(|| time::iso(time::now_ms())),
        "detail": { "victim": kill.victim, "killer": kill.killer, "weapon": kill.weapon, "damage": kill.damage },
    });
    if share_location && !kill.zone.is_empty() {
        event["location"] = json!(kill.zone);
    }
    event
}

/// Splits log text into events to send and death lines that could not be read.
fn scan(text: &str, share_location: bool) -> (Vec<Value>, Vec<&str>) {
    let (mut events, mut unread) = (Vec::new(), Vec::new());
    for line in text.lines().filter(|line| line.contains(MARK)) {
        match parse(line) {
            Some(kill) => events.push(event(line, kill, share_location)),
            None => unread.push(line),
        }
    }
    (events, unread)
}

pub fn unread_path() -> PathBuf {
    crate::config::path().with_file_name("kill-lines-unread.txt")
}

fn keep_unread(lines: &[&str]) -> std::io::Result<()> {
    let path = unread_path();
    let kept = std::fs::read_to_string(&path).map_or(0, |text| text.lines().count());
    let room = MAX_UNREAD_LINES.saturating_sub(kept);
    if room == 0 || lines.is_empty() {
        return Ok(());
    }
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(path)?;
    for line in lines.iter().take(room) {
        let line: String = line.chars().take(MAX_UNREAD_LENGTH).collect();
        writeln!(file, "{line}")?;
    }
    Ok(())
}

/// Follows Game.log while the app runs.
#[derive(Default)]
pub struct KillWatch {
    tail: Option<Tail>,
}

impl KillWatch {
    /// Looks for the log. This is done at the start and each time the game connects: before the first game there may be
    /// no log yet, and LIVE and PTU have their own. A log that is new here is read from its end, because what is in it
    /// already is from before the app was sharing.
    pub fn look_for_log(&mut self, game_folder: Option<&str>) {
        let Some(log) = gamelog::find_folder(game_folder).map(|folder| gamelog::current_log(&folder)) else {
            return;
        };
        if self.tail.as_ref().is_none_or(|tail| tail.path() != log) {
            self.tail = Some(Tail::new(log));
            self.skip();
        }
    }

    /// Events for the deaths since the last call.
    pub fn poll(&mut self, share_location: bool) -> Vec<Value> {
        let Some(tail) = &mut self.tail else {
            return Vec::new();
        };
        let text = tail.new_text();
        let (events, unread) = scan(&text, share_location);
        // Only a help for whoever fixes the app. If it can't be written, nothing is lost for the member.
        let _ = keep_unread(&unread);
        events
    }

    /// Lines written so far are skipped, not sent. Used while sharing is paused or off.
    pub fn skip(&mut self) {
        if let Some(tail) = &mut self.tail {
            tail.skip_to_end();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINE: &str = "<2026-12-23T06:10:03.524Z> [Notice] <Actor Death> CActor::Kill: 'Victim_One' [200146297517] in zone 'ANVL_Hornet_F7A_Mk2_7281' killed by 'Killer-Two' [200146297518] using 'KLWE_LaserRepeater_S3_4456' [Class KLWE_LaserRepeater_S3] with damage type 'VehicleDestruction' from direction x: 0.000000, y: 0.000000, z: 0.000000 [Team_ActorTech][Actor]";

    #[test]
    fn reads_a_death_line() {
        let expected = Kill {
            at: Some("2026-12-23T06:10:03.524Z".into()),
            victim: "Victim_One".into(),
            killer: "Killer-Two".into(),
            weapon: "KLWE_LaserRepeater_S3".into(),
            damage: "VehicleDestruction".into(),
            zone: "ANVL_Hornet_F7A_Mk2".into(),
        };
        assert_eq!(parse(LINE), Some(expected));
    }

    #[test]
    fn a_death_line_with_an_odd_start_or_missing_names() {
        assert_eq!(timestamp("<é-very-odd-time-stamp-2026> x"), None);
        assert_eq!(timestamp("no time"), None);
        assert_eq!(parse("<Actor Death> CActor::Kill: '' killed by 'B'"), None);
        assert_eq!(parse("<Actor Death> CActor::Kill: 'A' killed by 'B"), None);
        let bare = parse("<Actor Death> CActor::Kill: 'A' killed by 'B'").unwrap();
        assert_eq!((bare.at, bare.weapon.as_str()), (None, ""));
    }

    #[test]
    fn only_death_lines_are_used() {
        let text =
            format!("<x> [Notice] <Login> 'someone' logged in\n{LINE}\n<x> [Notice] <Actor Death> something new\n");
        let (events, unread) = scan(&text, false);
        assert_eq!(events.len(), 1);
        assert_eq!(unread, ["<x> [Notice] <Actor Death> something new"]);
    }

    #[test]
    fn the_zone_needs_location_sharing_and_ids_are_stable() {
        let (private, _) = scan(LINE, false);
        let (shared, _) = scan(LINE, true);
        assert!(!private[0].to_string().contains("Hornet"));
        assert_eq!(shared[0]["location"], "ANVL_Hornet_F7A_Mk2");
        assert_eq!(private[0]["id"], shared[0]["id"]);
        assert_eq!(private[0]["kind"], "kill_log");
        assert_eq!(private[0]["detail"]["killer"], "Killer-Two");
    }

    #[test]
    fn deaths_from_before_the_start_are_not_sent() {
        let folder = crate::test_folder("kills");
        let log = folder.join("Game.log");
        let mut watch = KillWatch::default();
        watch.look_for_log(folder.to_str());
        assert!(watch.poll(false).is_empty(), "no log yet");
        std::fs::write(&log, format!("{LINE}\n")).unwrap();
        watch.look_for_log(folder.to_str());
        assert!(watch.poll(false).is_empty());
        std::fs::write(&log, format!("{LINE}\n{LINE}\n")).unwrap();
        watch.look_for_log(folder.to_str());
        assert_eq!(watch.poll(false).len(), 1);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
