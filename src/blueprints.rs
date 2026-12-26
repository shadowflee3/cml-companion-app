//! Blueprint import: finds blueprint names in Game.log and adds them to the member's list on CML.tools.
//! Off until the member turns it on under My profile, "Items I can craft".

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use tokio::task::JoinHandle;

use crate::config::{self, Config};
use crate::gamelog::{self, Blueprint, Scanner, Tail};
use crate::priority;
use crate::site::Site;

#[cfg(windows)]
const EXAMPLE_FOLDER: &str = r"C:\Program Files\Roberts Space Industries\StarCitizen\LIVE";
#[cfg(target_os = "linux")]
const EXAMPLE_FOLDER: &str = "$HOME/Games/star-citizen/drive_c/Program Files/Roberts Space Industries/StarCitizen/LIVE";
const READ_FAILED: &str = "Reading the game logs failed.";

/// One full read of Game.log and the saved logs, started by the member. `folder` is where they are, if the member said so.
/// `say` gets progress lines. Ok holds the closing message, Err the reason why nothing was sent.
pub async fn import(config: Config, folder: Option<&str>, say: &(dyn Fn(String) + Sync)) -> Result<String, String> {
    let site = Site::new(&config);
    let Some(catalog) = site.blueprint_catalog().await.map_err(|e| format!("Could not check your settings: {e}."))?
    else {
        return Err("Blueprint import is off. On CML.tools, open My profile, go to Items I can craft,\n\
            tick \"Let CML Companion add blueprints from my game log\" and press Save. Then try again."
            .into());
    };
    let found = match folder {
        Some(folder) => gamelog::folder_with_log(folder),
        None => gamelog::find_folder(config.game_folder.as_deref()),
    };
    let Some(logs_folder) = found else {
        return Err(format!(
            "Could not find Game.log. Run this again with the folder that holds it, for example:\n  \
            cml-companion blueprints --folder \"{EXAMPLE_FOLDER}\""
        ));
    };
    let remembered = config::update(|c| {
        c.any_language = config.any_language;
        if folder.is_some() {
            c.game_folder = Some(logs_folder.display().to_string());
        }
    });
    if let Err(e) = remembered {
        say(format!("Your choices could not be saved for next time: {e}"));
    }

    let logs = gamelog::all_logs(&logs_folder);
    say(format!("Reading {} log file(s) in {}", logs.len(), logs_folder.display()));
    let any_language = config.any_language;
    let found = in_background(move || {
        let mut scanner = Scanner::new(catalog, any_language);
        logs.iter().flat_map(|log| scanner.scan_file(log)).collect::<Vec<_>>()
    })
    .await
    .map_err(|_| READ_FAILED)?;
    if found.is_empty() {
        let mut message = "No \"Received Blueprint\" messages found. Blueprints you start with are not in the log; \
            add those by hand on My profile."
            .to_owned();
        if !config.any_language {
            message += "\nIf your game is not in English, run  cml-companion blueprints --any-language";
        }
        return Ok(message);
    }
    for blueprint in &found {
        say(format!("  {}", blueprint.name));
    }
    if config::load().token != config.token {
        return Err("Not sent: this PC was unpaired meanwhile.".into());
    }
    let added = site.add_blueprints(&found).await.map_err(|e| format!("Not sent: {e}."))?;
    Ok(format!(
        "Found {} blueprint(s): {} added to CML.tools, {} already on your list.",
        found.len(),
        added.new,
        added.already
    ))
}

/// Runs work that reads large files, without holding up the rest of the app. The game may be loading at that moment, so
/// this lets every other program go first.
fn in_background<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> JoinHandle<T> {
    tokio::task::spawn_blocking(|| priority::while_idle(work))
}

/// The automatic import while the app runs: one read of all logs, then only new Game.log lines.
#[derive(Default)]
pub struct BlueprintWatch {
    any_language: bool,
    folder: Option<PathBuf>,
    /// The saved logs that were read, with their size. There can be hundreds of megabytes of them, so each is read once.
    read: HashSet<SavedLog>,
    /// A read of the logs that is still going on. It can take a while when the PC is busy.
    reading: Option<JoinHandle<FirstRead>>,
    /// The game started a new log after `reading` began, so another read has to follow.
    read_again: bool,
    /// Set after the first read.
    following: Option<(Scanner, Tail)>,
    /// Found, but not accepted by the site yet. Kept for the next try.
    pending: Vec<Blueprint>,
    said_not_found: bool,
}

type SavedLog = (PathBuf, u64);

struct FirstRead {
    found: Vec<Blueprint>,
    logs: Vec<SavedLog>,
    scanner: Scanner,
    tail: Tail,
}

fn saved_logs(folder: &Path) -> impl Iterator<Item = SavedLog> {
    gamelog::saved_logs(folder).into_iter().filter_map(|log| {
        let size = log.metadata().ok()?.len();
        Some((log, size))
    })
}

impl BlueprintWatch {
    /// Looks for the logs, at the start and each time the game connects. The game has a new Game.log then, and the one
    /// before it is a saved log now.
    pub fn look_for_log(&mut self, config: &Config) {
        self.folder = gamelog::find_folder(config.game_folder.as_deref()).or(self.folder.take());
        self.any_language = config.any_language;
        self.start_over();
    }

    /// The next read looks for new saved logs too, and reads Game.log from the top. While nothing may be imported, the game
    /// can start a new log, and what is in the old one would be missed otherwise.
    pub fn start_over(&mut self) {
        self.following = None;
        self.read_again = true;
    }

    /// True while the logs are being read. Then `read` should be called again soon.
    pub fn is_reading(&self) -> bool {
        self.reading.is_some()
    }

    /// Reads what is new in the logs. Gives a line for the member when there is something to say.
    pub async fn read(&mut self, site: &Site) -> Option<String> {
        if self.reading.as_ref().is_some_and(|reading| !reading.is_finished()) {
            return None;
        }
        if let Some(reading) = self.reading.take() {
            let Ok(first) = reading.await else {
                return Some(format!("Blueprint import: {READ_FAILED}"));
            };
            self.pending.extend(first.found);
            self.read.extend(first.logs);
            self.following = (!self.read_again).then_some((first.scanner, first.tail));
        }
        if let Some((scanner, tail)) = &mut self.following {
            self.pending.extend(scanner.scan_new(tail));
            return None;
        }
        let Some(folder) = self.folder.clone() else {
            let first_time = !std::mem::replace(&mut self.said_not_found, true);
            return first_time.then(|| {
                "Blueprint import: Game.log not found. Run  cml-companion blueprints --folder <LIVE folder>  once."
                    .into()
            });
        };
        let mut scanner = match site.blueprint_catalog().await {
            Ok(catalog) => Scanner::new(catalog?, self.any_language),
            Err(e) => return Some(format!("Blueprint import: {e}.")),
        };
        let logs: Vec<SavedLog> = saved_logs(&folder).filter(|log| !self.read.contains(log)).collect();
        self.read_again = false;
        self.reading = Some(in_background(move || {
            let mut found: Vec<Blueprint> = logs.iter().flat_map(|(log, _)| scanner.scan_file(log)).collect();
            let mut tail = Tail::new(gamelog::current_log(&folder));
            found.extend(scanner.scan_new(&mut tail));
            FirstRead { found, logs, scanner, tail }
        }));
        None
    }

    /// Sends the blueprints that were found. Gives a line for the member when there is something to say.
    pub async fn send(&mut self, site: &Site) -> Option<String> {
        if self.pending.is_empty() {
            return None;
        }
        match site.add_blueprints(&self.pending).await {
            Ok(added) => {
                let names: Vec<String> = self.pending.drain(..).map(|b| b.name).collect();
                (added.new > 0)
                    .then(|| format!("Blueprints: {} new one(s) added to CML.tools ({}).", added.new, names.join(", ")))
            }
            Err(e) => Some(format!("Blueprints not sent yet: {e}.")),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::test_site::TestSite;

    fn names(found: &[Blueprint]) -> Vec<&str> {
        found.iter().map(|blueprint| blueprint.name.as_str()).collect()
    }

    async fn read_all(watch: &mut BlueprintWatch, site: &Site) {
        while watch.following.is_none() {
            assert_eq!(watch.read(site).await, None);
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    }

    #[tokio::test]
    async fn a_saved_log_is_read_once() {
        let folder = crate::test_folder("saved-logs");
        let write = |name: &str, item: &str| {
            let line =
                format!("<x> <SHUDEvent_OnNotification> Added notification \"Received Blueprint: {item}: \" [1]\n");
            std::fs::write(folder.join(name), line).unwrap();
        };
        std::fs::create_dir(folder.join("logbackups")).unwrap();
        write("logbackups/first.log", "Old Rifle");
        write("Game.log", "New Rifle");
        let answer = json!({ "import_blueprints": true, "names": [] }).to_string().into_bytes();
        let site = Site::new(&Config {
            site: TestSite::serve(std::time::Duration::ZERO, move |_| ("200 OK".into(), answer.clone())).await.address,
            token: Some("t".into()),
            ..Default::default()
        });
        let mut watch = BlueprintWatch { folder: Some(folder.clone()), ..Default::default() };
        read_all(&mut watch, &site).await;
        assert_eq!(names(&watch.pending), ["Old Rifle", "New Rifle"]);

        // The game starts again: Game.log becomes a saved log, and there is a new one. Nothing was sent meanwhile.
        std::fs::rename(folder.join("Game.log"), folder.join("logbackups/second.log")).unwrap();
        write("Game.log", "Newest Rifle");
        watch.start_over();
        read_all(&mut watch, &site).await;
        let expected = ["Old Rifle", "New Rifle", "New Rifle", "Newest Rifle"];
        assert_eq!(names(&watch.pending), expected, "the first log is not read again, and nothing is forgotten");
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
