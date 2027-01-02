//! Reads Star Citizen's Game.log, a plain text file that the game writes for the player, and the older logs in the
//! `logbackups` folder. It only reads them. This file finds "Received Blueprint" messages for the blueprint import
//! (see blueprints.rs); kills.rs finds death lines and party.rs who is in the party. No other text from the log is sent.
//!
//! A blueprint line looks like this in the English client:
//!   <...> [Notice] <SHUDEvent_OnNotification> Added notification "Received Blueprint: P4-AR Rifle: " [..]
//! Other game languages translate the "Received Blueprint" part. With "any language" on, such a line only counts if its
//! item name exactly matches a blueprint in the CML.tools catalog.

use std::collections::HashSet;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use memchr::memmem::Finder;

const LOG_NAME: &str = "Game.log";
/// Longest item name that is taken seriously, in bytes.
const MAX_NAME: usize = 120;
/// Most text read in one go while following the log. This also limits the memory it takes.
const MAX_READ: u64 = 1024 * 1024;
/// Every line about a notification has this.
const NOTIFICATION: &str = "SHUDEvent_OnNotification";

#[derive(Clone, Debug, PartialEq)]
pub struct Blueprint {
    pub name: String,
    /// The line was the English "Received Blueprint" message.
    pub english: bool,
}

/// Finds blueprints in log text. Each one is reported once.
pub struct Scanner {
    /// Known blueprint names, in lower case.
    catalog: HashSet<String>,
    any_language: bool,
    seen: HashSet<String>,
}

impl Scanner {
    pub fn new(catalog: HashSet<String>, any_language: bool) -> Self {
        Scanner { catalog, any_language, seen: HashSet::new() }
    }

    pub fn scan(&mut self, text: &str) -> Vec<Blueprint> {
        let mut found: Vec<Blueprint> = text.lines().filter_map(|line| self.blueprint(line)).collect();
        found.retain(|blueprint| self.seen.insert(blueprint.name.to_lowercase()));
        found
    }

    /// Scans a whole log, line by line, because logs can be large. One that can't be read has no blueprints.
    pub fn scan_file(&mut self, path: &Path) -> Vec<Blueprint> {
        let Ok(file) = File::open(path) else {
            return Vec::new();
        };
        let mut reader = BufReader::with_capacity(256 * 1024, file);
        // Nearly every line is about something else. Those are skipped as raw bytes, which is a lot less work.
        let notification = Finder::new(NOTIFICATION);
        let mut found = Vec::new();
        let mut line = Vec::new();
        while reader.read_until(b'\n', &mut line).is_ok_and(|length| length > 0) {
            if notification.find(&line).is_some() {
                found.extend(self.scan(&String::from_utf8_lossy(&line)));
            }
            line.clear();
        }
        found
    }

    /// Scans everything that was added to a log that the game is writing.
    pub fn scan_new(&mut self, tail: &mut Tail) -> Vec<Blueprint> {
        let mut found = Vec::new();
        loop {
            let text = tail.new_text();
            if text.is_empty() {
                return found;
            }
            found.extend(self.scan(&text));
        }
    }

    fn blueprint(&self, line: &str) -> Option<Blueprint> {
        let (heading, name) = parse_notification(line)?;
        let english = is_english_heading(heading);
        let known = self.any_language && !heading.is_empty() && self.catalog.contains(&name.to_lowercase());
        (english || known).then(|| Blueprint { name: name.to_owned(), english })
    }
}

/// Splits a notification line into its heading and the item name. None for any other line.
fn parse_notification(line: &str) -> Option<(&str, &str)> {
    if !line.contains(NOTIFICATION) {
        return None;
    }
    let (_, text) = line.split_once("Added notification \"")?;
    // The text ends at `" [`, a quote and then the queue number. The name itself may hold quotes.
    let end = text.rfind("\" [").or_else(|| text.find('"')).unwrap_or(text.len());
    let (heading, rest) = text[..end].split_once(':')?;
    let name = rest.split(": ").next()?.trim().trim_end_matches(':').trim();
    (!name.is_empty() && name.len() <= MAX_NAME).then_some((heading.trim(), name))
}

fn is_english_heading(heading: &str) -> bool {
    let heading = heading.to_ascii_lowercase();
    heading.contains("blueprint")
        && ["received", "acquired", "unlocked", "learned"].iter().any(|word| heading.contains(word))
}

/// The game's versions that have a folder of their own.
const CHANNELS: [&str; 3] = ["LIVE", "HOTFIX", "PTU"];

/// The usual install folders.
#[cfg(windows)]
fn usual_folders() -> impl Iterator<Item = PathBuf> {
    const DRIVES: [&str; 5] = ["C:", "D:", "E:", "F:", "G:"];
    const FOLDERS: [&str; 4] = [
        r"\Program Files\Roberts Space Industries\StarCitizen",
        r"\Roberts Space Industries\StarCitizen",
        r"\Games\Roberts Space Industries\StarCitizen",
        r"\StarCitizen",
    ];
    DRIVES.into_iter().flat_map(|drive| {
        FOLDERS.into_iter().flat_map(move |folder| {
            CHANNELS.into_iter().map(move |channel| PathBuf::from(format!(r"{drive}{folder}\{channel}")))
        })
    })
}

/// The folder of the game that runs now, and the usual install folders. See prefixes.rs.
#[cfg(target_os = "linux")]
fn usual_folders() -> impl Iterator<Item = PathBuf> {
    let installs = crate::prefixes::game_folders().into_iter();
    let usual = installs.flat_map(|install| CHANNELS.map(|channel| install.join(channel)));
    crate::prefixes::running_game().into_iter().chain(usual)
}

/// The folder that holds Game.log. Of the usual ones and the saved one, this is the one that the game wrote to last.
pub fn find_folder(saved: Option<&str>) -> Option<PathBuf> {
    let saved = saved.and_then(folder_with_log);
    let usual = usual_folders().filter(|folder| current_log(folder).is_file());
    usual.chain(saved).max_by_key(|folder| written_at(&current_log(folder)))
}

/// The given folder, or the folder of the given log. None when there is no Game.log in it.
pub fn folder_with_log(given: &str) -> Option<PathBuf> {
    let given = Path::new(given);
    let is_the_log = given.file_name().is_some_and(|name| name.eq_ignore_ascii_case(LOG_NAME));
    let folder = if is_the_log { given.parent()? } else { given };
    current_log(folder).is_file().then(|| folder.to_owned())
}

fn written_at(path: &Path) -> Option<SystemTime> {
    path.metadata().and_then(|m| m.modified()).ok()
}

/// The log of the running (or last) game session.
pub fn current_log(folder: &Path) -> PathBuf {
    folder.join(LOG_NAME)
}

/// The logs of earlier sessions, oldest first.
pub fn saved_logs(folder: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(folder.join("logbackups")) else {
        return Vec::new();
    };
    let mut logs: Vec<PathBuf> = entries
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("log")))
        .collect();
    logs.sort_by_key(|path| written_at(path));
    logs
}

/// The saved logs and then Game.log.
pub fn all_logs(folder: &Path) -> Vec<PathBuf> {
    let mut logs = saved_logs(folder);
    logs.push(current_log(folder));
    logs
}

/// Follows a log while the game writes it.
pub struct Tail {
    path: PathBuf,
    offset: u64,
}

impl Tail {
    pub fn new(path: PathBuf) -> Self {
        Tail { path, offset: 0 }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Leaves out everything written so far.
    pub fn skip_to_end(&mut self) {
        self.offset = self.path.metadata().map_or(0, |m| m.len());
    }

    /// The game has started a fresh log since the last call of `new_text`, so that one begins at the top.
    pub fn began_anew(&self) -> bool {
        self.path.metadata().is_ok_and(|m| m.len() < self.offset)
    }

    /// How long the game hasn't written to it.
    pub fn quiet_for(&self) -> Duration {
        written_at(&self.path).and_then(|at| at.elapsed().ok()).unwrap_or_default()
    }

    /// The whole lines that were added since the last call, `MAX_READ` bytes at most. Empty when there are no more.
    pub fn new_text(&mut self) -> String {
        self.read_new().unwrap_or_default()
    }

    fn read_new(&mut self) -> std::io::Result<String> {
        let mut file = File::open(&self.path)?;
        // The game starts a fresh Game.log at each launch: then read it from the top.
        if file.metadata()?.len() < self.offset {
            self.offset = 0;
        }
        file.seek(SeekFrom::Start(self.offset))?;
        let mut bytes = Vec::new();
        file.take(MAX_READ).read_to_end(&mut bytes)?;
        // A half-written last line waits for the next call.
        let whole_lines = bytes.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
        self.offset += whole_lines as u64;
        Ok(String::from_utf8_lossy(&bytes[..whole_lines]).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str, catalog: &[&str], any_language: bool) -> Vec<Blueprint> {
        Scanner::new(catalog.iter().map(|&name| name.to_owned()).collect(), any_language).scan(text)
    }

    fn blueprint(name: &str, english: bool) -> Vec<Blueprint> {
        vec![Blueprint { name: name.to_owned(), english }]
    }

    #[test]
    fn english_line() {
        let line = r#"<2026-12-20T18:02:11.123Z> [Notice] <SHUDEvent_OnNotification> Added notification "Received Blueprint: P4-AR Rifle: " [12] to queue. New queue size: 1, MissionId: [00000000-0000-0000-0000-000000000000], ObjectiveId: [] [Team_CoreGameplayFeatures][Missions][Comms]"#;
        assert_eq!(found(line, &[], false), blueprint("P4-AR Rifle", true));
        assert_eq!(found(&format!("{line}\n{line}"), &[], false).len(), 1, "each blueprint is reported once");
    }

    #[test]
    fn a_name_with_quotes() {
        let line =
            r#"<x> <SHUDEvent_OnNotification> Added notification "Received Blueprint: Lumin V "SecondWind" SMG: " [3]"#;
        assert_eq!(found(line, &[], false), blueprint(r#"Lumin V "SecondWind" SMG"#, true));
    }

    #[test]
    fn other_notifications_are_ignored() {
        let entered = r#"<x> <SHUDEvent_OnNotification> Added notification "Entered Monitored Space: " [1]"#;
        assert!(found(entered, &["entered monitored space"], true).is_empty());
        let mission =
            r#"<x> <SHUDEvent_OnNotification> Added notification "Mission Accepted: Deadbolt II Cannon: " [1]"#;
        assert!(found(mission, &["deadbolt ii cannon"], false).is_empty());
        let chat = r#"<x> <Chat> "Received Blueprint: P4-AR Rifle: " [1]"#;
        assert!(found(chat, &[], true).is_empty());
    }

    #[test]
    fn another_language_needs_a_catalog_match() {
        let line = r#"<x> <SHUDEvent_OnNotification> Added notification "Bauplan erhalten: Deadbolt II Cannon: " [1]"#;
        assert_eq!(found(line, &["deadbolt ii cannon"], true), blueprint("Deadbolt II Cannon", false));
        assert!(found(line, &["deadbolt ii cannon"], false).is_empty());
        assert!(found(line, &[], true).is_empty());
    }

    #[test]
    fn tail_gives_only_new_whole_lines() {
        let folder = crate::test_folder("tail");
        let path = folder.join("Game.log");
        let write = |text: &str| std::fs::write(&path, text).unwrap();
        let mut tail = Tail::new(path.clone());
        assert_eq!(tail.new_text(), "", "no log yet");
        write("a\nb\npart");
        assert_eq!(tail.new_text(), "a\nb\n");
        write("a\nb\npartial\nc\n");
        assert_eq!(tail.new_text(), "partial\nc\n");
        write("new\n");
        assert_eq!(tail.new_text(), "new\n", "a fresh log is read from the top");
        write("new\nwhile paused\n");
        tail.skip_to_end();
        assert_eq!(tail.new_text(), "");
        write("new\nwhile paused\nafter\n");
        assert_eq!(tail.new_text(), "after\n");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn finds_the_log_folder_and_the_saved_logs() {
        let folder = crate::test_folder("logs");
        let given = folder.to_str().unwrap();
        assert_eq!(folder_with_log(given), None, "no Game.log in it");
        std::fs::write(folder.join("Game.log"), "").unwrap();
        assert_eq!(find_folder(Some(given)).as_ref(), Some(&folder));
        assert_eq!(
            folder_with_log(folder.join("game.LOG").to_str().unwrap()).as_ref(),
            Some(&folder),
            "the log itself was given"
        );
        std::fs::create_dir(folder.join("logbackups")).unwrap();
        std::fs::write(folder.join("logbackups").join("old.log"), "").unwrap();
        std::fs::write(folder.join("logbackups").join("notes.txt"), "").unwrap();
        let names: Vec<_> = all_logs(&folder).iter().map(|p| p.file_name().unwrap().to_owned()).collect();
        assert_eq!(names, ["old.log", "Game.log"]);

        let line = r#"<x> <SHUDEvent_OnNotification> Added notification "Received Blueprint: P4-AR Rifle: " [1]"#;
        std::fs::write(folder.join("Game.log"), format!("a\r\n{line}\r\n{line}")).unwrap();
        let mut scanner = Scanner::new(HashSet::new(), false);
        assert_eq!(scanner.scan_file(&folder.join("Game.log")), blueprint("P4-AR Rifle", true));
        assert!(scanner.scan_file(&folder.join("missing.log")).is_empty());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
