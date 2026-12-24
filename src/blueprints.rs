//! Blueprint import: finds blueprint names in Game.log and adds them to the member's list on CML.tools.
//! Off until the member turns it on under My profile, "Items I can craft".

use std::path::PathBuf;

use crate::config::{self, Config};
use crate::gamelog::{self, Blueprint, Scanner, Tail};
use crate::site::Site;

/// One full read of Game.log and the saved logs, started by the member. `say` gets progress lines.
/// Ok holds the closing message, Err the reason why nothing was sent.
pub async fn import(mut config: Config, say: &(dyn Fn(String) + Sync)) -> Result<String, String> {
    let site = Site::new(&config);
    let Some(catalog) = site.blueprint_catalog().await.map_err(|e| format!("Could not check your settings: {e}."))?
    else {
        return Err("Blueprint import is off. On CML.tools, open My profile, go to Items I can craft,\n\
            tick \"Let CML Companion add blueprints from my game log\" and press Save. Then try again."
            .into());
    };
    let Some(folder) = gamelog::find_folder(config.game_folder.as_deref()) else {
        return Err("Could not find Game.log. Run this again with the folder that holds it, for example:\n  \
            cml-companion blueprints --folder \"C:\\Program Files\\Roberts Space Industries\\StarCitizen\\LIVE\""
            .into());
    };
    config.game_folder = Some(folder.display().to_string());
    let remembered = config::update(|c| {
        c.game_folder.clone_from(&config.game_folder);
        c.any_language = config.any_language;
    });
    if let Err(e) = remembered {
        say(format!("The folder could not be saved for next time: {e}"));
    }

    let logs = gamelog::all_logs(&folder);
    say(format!("Reading {} log file(s) in {}", logs.len(), folder.display()));
    let any_language = config.any_language;
    let found = in_background(move || {
        let mut scanner = Scanner::new(catalog, any_language);
        logs.iter().flat_map(|log| scanner.scan_file(log)).collect::<Vec<_>>()
    })
    .await?;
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

/// Runs work that reads large files, without holding up the rest of the app.
async fn in_background<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tokio::task::spawn_blocking(work).await.map_err(|_| "Reading the game logs failed.".to_owned())
}

/// The automatic import while the app runs: one full read of all logs, then only new Game.log lines.
#[derive(Default)]
pub struct BlueprintWatch {
    any_language: bool,
    folder: Option<PathBuf>,
    /// Set after the first full read.
    following: Option<(Scanner, Tail)>,
    /// Found, but not accepted by the site yet. Kept for the next try.
    pending: Vec<Blueprint>,
    said_not_found: bool,
}

impl BlueprintWatch {
    /// Looks for the logs, at the start and each time the game connects. See `KillWatch::look_for_log`.
    pub fn look_for_log(&mut self, config: &Config) {
        let folder = gamelog::find_folder(config.game_folder.as_deref());
        if folder.is_some() && (folder != self.folder || config.any_language != self.any_language) {
            *self = BlueprintWatch { any_language: config.any_language, folder, ..Default::default() };
        }
    }

    /// Reads what is new in the logs. Gives a line for the member when there is something to say.
    pub async fn read(&mut self, site: &Site) -> Option<String> {
        let Some(folder) = self.folder.clone() else {
            let first_time = !std::mem::replace(&mut self.said_not_found, true);
            return first_time.then(|| {
                "Blueprint import: Game.log not found. Run  cml-companion blueprints --folder <LIVE folder>  once."
                    .into()
            });
        };
        if let Some((scanner, tail)) = &mut self.following {
            self.pending.extend(scanner.scan(&tail.new_text()));
            return None;
        }
        let mut scanner = match site.blueprint_catalog().await {
            Ok(catalog) => Scanner::new(catalog?, self.any_language),
            Err(e) => return Some(format!("Blueprint import: {e}.")),
        };
        let first_read = in_background(move || {
            let mut found: Vec<Blueprint> =
                gamelog::saved_logs(&folder).iter().flat_map(|log| scanner.scan_file(log)).collect();
            let mut tail = Tail::new(gamelog::current_log(&folder));
            found.extend(scanner.scan(&tail.new_text()));
            (found, scanner, tail)
        });
        match first_read.await {
            Ok((found, scanner, tail)) => {
                self.pending = found;
                self.following = Some((scanner, tail));
                None
            }
            Err(e) => Some(format!("Blueprint import: {e}")),
        }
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
