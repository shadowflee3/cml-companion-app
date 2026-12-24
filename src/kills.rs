//! Kill feed from Game.log (added in 0.5.1, opt-in on My profile: "Send kills and deaths from my game log").
//! The game's telemetry only says that the player went down or died. Game.log usually has a death line that names
//! the victim, the killer, the weapon and the damage type, for deaths the player's game saw. That line looks like
//! (wording from earlier patches; checked again on 5.0 when members send samples):
//!   <2026-12-23T06:10:03.524Z> [Notice] <Actor Death> CActor::Kill: 'Victim' [2001] in zone 'ANVL_Hornet_F7A_Mk2_123'
//!   killed by 'Killer' [2002] using 'KLWE_LaserRepeater_S3_456' [Class KLWE_LaserRepeater_S3] with damage type
//!   'VehicleDestruction' from direction x: 0, y: 0, z: 0 [Team_ActorTech][Actor]
//! Only those fields leave the PC; the zone only with location sharing on. A death line the app can't read is kept
//! in "kill-lines-unread.txt" next to the settings file (never uploaded), so the wording can be checked.
//! Note for reviewers: this is the only place where names of players other than the member leave the PC.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq)]
pub struct Kill {
    pub at: Option<String>,
    pub victim: String,
    pub killer: String,
    pub weapon: String,
    pub damage: String,
    pub zone: String,
}

pub const MARK: &str = "<Actor Death>";

fn quoted_after<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let i = line.find(key)? + key.len();
    let rest = &line[i..];
    let j = rest.find('\'')?;
    Some(&rest[..j])
}

/// "KLWE_LaserRepeater_S3_456" -> "KLWE_LaserRepeater_S3"; names without a trailing number are kept.
pub fn strip_id(s: &str) -> String {
    let t = s.trim();
    match t.rsplit_once('_') {
        Some((head, tail)) if !head.is_empty() && tail.len() >= 3 && tail.chars().all(|c| c.is_ascii_digit()) => head.to_owned(),
        _ => t.to_owned(),
    }
}

fn clean(s: &str, max: usize) -> String {
    s.chars().filter(|c| !c.is_control()).take(max).collect::<String>().trim().to_owned()
}

/// None when the line is not a death line; Err(()) when it is one but can't be read.
pub fn parse(line: &str) -> Option<Result<Kill, ()>> {
    if !line.contains(MARK) {
        return None;
    }
    let victim = quoted_after(line, "CActor::Kill: '").or_else(|| quoted_after(line, "Kill: '"));
    let killer = quoted_after(line, "killed by '");
    let (Some(victim), Some(killer)) = (victim, killer) else { return Some(Err(())) };
    if victim.is_empty() || killer.is_empty() {
        return Some(Err(()));
    }
    let at = line.strip_prefix('<').and_then(|r| r.split_once('>')).map(|(t, _)| t.trim().to_owned()).filter(|t| t.len() >= 19 && t.as_bytes()[4] == b'-');
    Some(Ok(Kill {
        at,
        victim: clean(victim, 80),
        killer: clean(killer, 80),
        weapon: clean(&strip_id(quoted_after(line, "using '").unwrap_or("")), 80),
        damage: clean(quoted_after(line, "damage type '").unwrap_or(""), 40),
        zone: clean(&strip_id(quoted_after(line, "in zone '").unwrap_or("")), 80),
    }))
}

pub fn unread_path() -> PathBuf {
    crate::config_path().with_file_name("kill-lines-unread.txt")
}

/// Keeps up to 50 unreadable death lines on this PC for the member to look at. Never uploaded.
fn keep_unread(lines: &[String]) {
    if lines.is_empty() {
        return;
    }
    let p = unread_path();
    let old = std::fs::read_to_string(&p).unwrap_or_default();
    if old.lines().count() >= 50 {
        return;
    }
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) {
        for l in lines.iter().take(50 - old.lines().count()) {
            let _ = writeln!(f, "{}", l.chars().take(600).collect::<String>());
        }
    }
}

/// Upload events for the death lines in a chunk of log text. The id comes from the line, so a line read twice
/// (app restarted) is stored once.
pub fn events(text: &str, share_location: bool) -> Vec<Value> {
    let mut out = Vec::new();
    let mut bad = Vec::new();
    for line in text.lines() {
        match parse(line) {
            None => {}
            Some(Err(())) => bad.push(line.to_owned()),
            Some(Ok(k)) => {
                let id: String = Sha256::digest(line.as_bytes()).iter().take(12).map(|b| format!("{b:02x}")).collect();
                let t = k.at.clone().unwrap_or_else(|| crate::track::iso(chrono_now_ms()));
                let mut e = json!({ "id": format!("kl-{id}"), "kind": "kill_log", "t": t,
                    "detail": { "victim": k.victim, "killer": k.killer, "weapon": k.weapon, "damage": k.damage } });
                if share_location && !k.zone.is_empty() {
                    e["location"] = json!(k.zone);
                }
                out.push(e);
            }
        }
    }
    keep_unread(&bad);
    out
}

fn chrono_now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// Reads only new Game.log text while running.
pub struct KillWatch {
    tail: Option<crate::gamelog::Tail>,
}

impl KillWatch {
    pub fn new(cfg_folder: Option<&str>) -> Self {
        KillWatch { tail: crate::gamelog::find_folder(cfg_folder).map(|f| crate::gamelog::Tail::new(f.join("Game.log"))) }
    }
    pub fn poll(&mut self, share_location: bool) -> Vec<Value> {
        match self.tail.as_mut() {
            Some(t) => events(&t.new_text(), share_location),
            None => Vec::new(),
        }
    }
    /// Lines written so far are skipped, not sent: at the start, and while sharing is paused or off.
    pub fn skip(&mut self) {
        if let Some(t) = self.tail.as_mut() {
            t.skip_to_end();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const L: &str = "<2026-12-23T06:10:03.524Z> [Notice] <Actor Death> CActor::Kill: 'Victim_One' [200146297517] in zone 'ANVL_Hornet_F7A_Mk2_7281' killed by 'Killer-Two' [200146297518] using 'KLWE_LaserRepeater_S3_4456' [Class KLWE_LaserRepeater_S3] with damage type 'VehicleDestruction' from direction x: 0.000000, y: 0.000000, z: 0.000000 [Team_ActorTech][Actor]";

    #[test]
    fn reads_a_death_line() {
        let k = parse(L).unwrap().unwrap();
        assert_eq!(k.victim, "Victim_One");
        assert_eq!(k.killer, "Killer-Two");
        assert_eq!(k.weapon, "KLWE_LaserRepeater_S3");
        assert_eq!(k.damage, "VehicleDestruction");
        assert_eq!(k.zone, "ANVL_Hornet_F7A_Mk2");
        assert_eq!(k.at.as_deref(), Some("2026-12-23T06:10:03.524Z"));
    }

    #[test]
    fn other_lines_are_ignored_and_odd_death_lines_are_flagged() {
        assert!(parse("<2026-12-23T06:10:03.524Z> [Notice] <SHUDEvent_OnNotification> Added notification").is_none());
        assert_eq!(parse("<x> [Notice] <Actor Death> something new"), Some(Err(())));
    }

    #[test]
    fn events_hide_zone_without_location_sharing_and_keep_ids_stable() {
        let a = events(L, false);
        let b = events(L, true);
        assert_eq!(a.len(), 1);
        assert!(a[0].get("location").is_none());
        assert_eq!(b[0]["location"], "ANVL_Hornet_F7A_Mk2");
        assert_eq!(a[0]["id"], b[0]["id"]);
        assert_eq!(a[0]["kind"], "kill_log");
        assert_eq!(a[0]["detail"]["killer"], "Killer-Two");
    }
}
