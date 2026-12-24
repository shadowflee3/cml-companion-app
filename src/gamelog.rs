//! Reads "Received Blueprint" messages from Star Citizen's Game.log (and the logbackups folder) on
//! this PC, for the member's opt-in blueprint import on CML.tools.
//!
//! Game.log is a plain text file the game writes for the player. This module only reads it; it never
//! touches the game. Only blueprint names leave the PC: no other notification text is sent.
//!
//! The line looks like (English client):
//!   <...> [Notice] <SHUDEvent_OnNotification> Added notification "Received Blueprint: P4-AR Rifle: " [..]
//! Other game languages translate the "Received Blueprint" part. With `any_language` on, a
//! notification is counted only if its item name exactly matches a blueprint in the CML.tools catalog.

use std::collections::HashSet;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub name: String,
    /// True when the line was the English "Received Blueprint" message.
    pub en: bool,
}

const MARK: &str = "Added notification \"";

/// Splits a notification line into (heading, item name). None for any other kind of line.
pub fn parse_line(line: &str) -> Option<(String, String)> {
    if !line.contains("SHUDEvent_OnNotification") {
        return None;
    }
    let start = line.find(MARK)? + MARK.len();
    let rest = &line[start..];
    // The text ends at `" [` (a quote then the queue number); a name may itself hold quotes.
    let end = rest.rfind("\" [").or_else(|| rest.find('"')).unwrap_or(rest.len());
    let text = &rest[..end];
    let (head, tail) = text.split_once(':')?;
    let name = tail.split(": ").next().unwrap_or("").trim().trim_end_matches(':').trim();
    if name.is_empty() || name.len() > 120 {
        return None;
    }
    Some((head.trim().to_owned(), name.to_owned()))
}

fn english_heading(head: &str) -> bool {
    let h = head.to_ascii_lowercase();
    h.contains("blueprint") && (h.contains("received") || h.contains("acquired") || h.contains("unlocked") || h.contains("learned"))
}

/// A blueprint named on this line, if any. `catalog` holds lower-case catalog names.
pub fn blueprint(line: &str, catalog: &HashSet<String>, any_language: bool) -> Option<Found> {
    let (head, name) = parse_line(line)?;
    if english_heading(&head) {
        return Some(Found { name, en: true });
    }
    if any_language && !head.is_empty() && catalog.contains(&name.to_lowercase()) {
        return Some(Found { name, en: false });
    }
    None
}

/// Every blueprint in a chunk of log text, first sighting only.
pub fn scan_text(text: &str, catalog: &HashSet<String>, any_language: bool, out: &mut Vec<Found>, seen: &mut HashSet<String>) {
    for line in text.lines() {
        if let Some(f) = blueprint(line, catalog, any_language) {
            if seen.insert(f.name.to_lowercase()) {
                out.push(f);
            }
        }
    }
}

/// Usual install folders (LIVE first). The member can give their own with --folder.
pub fn default_folders() -> Vec<PathBuf> {
    let mut v = Vec::new();
    for drive in ["C:", "D:", "E:", "F:", "G:"] {
        for base in [
            r"\Program Files\Roberts Space Industries\StarCitizen",
            r"\Roberts Space Industries\StarCitizen",
            r"\Games\Roberts Space Industries\StarCitizen",
            r"\StarCitizen",
        ] {
            for ch in ["LIVE", "HOTFIX", "PTU"] {
                v.push(PathBuf::from(format!("{drive}{base}\\{ch}")));
            }
        }
    }
    v
}

/// The folder that holds Game.log: the saved/given one, else the first usual one that has it.
pub fn find_folder(given: Option<&str>) -> Option<PathBuf> {
    if let Some(g) = given {
        let p = PathBuf::from(g);
        let p = if p.file_name().map(|n| n.eq_ignore_ascii_case("Game.log")).unwrap_or(false) { p.parent()?.to_path_buf() } else { p };
        return p.join("Game.log").is_file().then_some(p);
    }
    default_folders().into_iter().find(|p| p.join("Game.log").is_file())
}

/// Game.log plus every saved log in logbackups, oldest first.
pub fn all_logs(folder: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(folder.join("logbackups"))
        .map(|rd| rd.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().map(|x| x.eq_ignore_ascii_case("log")).unwrap_or(false)).collect())
        .unwrap_or_default();
    v.sort_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok());
    v.push(folder.join("Game.log"));
    v
}

pub fn read_lossy(path: &Path) -> String {
    std::fs::read(path).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default()
}

/// Follows Game.log while the member plays: returns only the text added since the last call.
pub struct Tail {
    path: PathBuf,
    offset: u64,
}

impl Tail {
    pub fn new(path: PathBuf) -> Self {
        Tail { path, offset: 0 }
    }
    /// Leaves out everything written so far.
    pub fn skip_to_end(&mut self) {
        self.offset = std::fs::metadata(&self.path).map(|m| m.len()).unwrap_or(0);
    }
    pub fn new_text(&mut self) -> String {
        let Ok(mut f) = std::fs::File::open(&self.path) else { return String::new() };
        let len = f.metadata().map(|m| m.len()).unwrap_or(0);
        // The game starts a fresh Game.log each launch: read it from the top again.
        if len < self.offset {
            self.offset = 0;
        }
        if f.seek(SeekFrom::Start(self.offset)).is_err() {
            return String::new();
        }
        let mut buf = Vec::new();
        let _ = f.take(64 * 1024 * 1024).read_to_end(&mut buf);
        // Keep a half-written last line for next time.
        let cut = buf.iter().rposition(|&b| b == b'\n').map(|i| i + 1).unwrap_or(0);
        self.offset += cut as u64;
        String::from_utf8_lossy(&buf[..cut]).into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cat(names: &[&str]) -> HashSet<String> {
        names.iter().map(|s| s.to_lowercase()).collect()
    }

    #[test]
    fn english_line() {
        let l = r#"<2026-12-20T18:02:11.123Z> [Notice] <SHUDEvent_OnNotification> Added notification "Received Blueprint: P4-AR Rifle: " [12] to queue. New queue size: 1, MissionId: [00000000-0000-0000-0000-000000000000], ObjectiveId: [] [Team_CoreGameplayFeatures][Missions][Comms]"#;
        assert_eq!(blueprint(l, &cat(&[]), false), Some(Found { name: "P4-AR Rifle".into(), en: true }));
    }

    #[test]
    fn quoted_name() {
        let l = r#"<x> <SHUDEvent_OnNotification> Added notification "Received Blueprint: Lumin V "SecondWind" SMG: " [3]"#;
        assert_eq!(blueprint(l, &cat(&[]), false), Some(Found { name: r#"Lumin V "SecondWind" SMG"#.into(), en: true }));
    }

    #[test]
    fn other_notifications_ignored() {
        let l = r#"<x> <SHUDEvent_OnNotification> Added notification "Entered Monitored Space: " [1]"#;
        assert_eq!(blueprint(l, &cat(&["entered monitored space"]), true), None);
        let l2 = r#"<x> <SHUDEvent_OnNotification> Added notification "Mission Accepted: Deadbolt II Cannon: " [1]"#;
        assert_eq!(blueprint(l2, &cat(&["deadbolt ii cannon"]), false), None);
    }

    #[test]
    fn other_language_needs_catalog_match() {
        let l = r#"<x> <SHUDEvent_OnNotification> Added notification "Bauplan erhalten: Deadbolt II Cannon: " [1]"#;
        assert_eq!(blueprint(l, &cat(&["deadbolt ii cannon"]), true), Some(Found { name: "Deadbolt II Cannon".into(), en: false }));
        assert_eq!(blueprint(l, &cat(&["deadbolt ii cannon"]), false), None);
        assert_eq!(blueprint(l, &cat(&[]), true), None);
    }

    #[test]
    fn tail_reads_only_new_lines() {
        let dir = std::env::temp_dir().join(format!("cmlc-tail-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("Game.log");
        std::fs::write(&p, "a\nb\npart").unwrap();
        let mut t = Tail::new(p.clone());
        assert_eq!(t.new_text(), "a\nb\n");
        std::fs::write(&p, "a\nb\npartial\nc\n").unwrap();
        assert_eq!(t.new_text(), "partial\nc\n");
        std::fs::write(&p, "new\n").unwrap();
        assert_eq!(t.new_text(), "new\n");
        std::fs::write(&p, "new\nwhile paused\n").unwrap();
        t.skip_to_end();
        assert_eq!(t.new_text(), "");
        std::fs::write(&p, "new\nwhile paused\nafter\n").unwrap();
        assert_eq!(t.new_text(), "after\n");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
