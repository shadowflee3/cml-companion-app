//! The settings file, `%APPDATA%\CML Companion\config.json`.

use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};

use crate::address;

const DEFAULT_SITE: &str = "https://cml.tools";

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct Config {
    /// The site this PC is paired with.
    pub site: String,
    /// This PC's upload token, from pairing. It can't sign in to the member's account.
    pub token: Option<String>,
    /// The member's Star Citizen handle on the site. Only shown by the `status` command.
    pub sc_handle: Option<String>,
    /// The folder that holds Game.log, once it was found or given with `--folder`.
    #[serde(default)]
    pub game_folder: Option<String>,
    /// Blueprint import also counts notifications in other languages than English.
    #[serde(default)]
    pub any_language: bool,
    /// "Install updates automatically" in the tray menu. Not set means on.
    #[serde(default)]
    pub auto_update: Option<bool>,
    /// "Pause sharing" in the tray menu. Kept here so that sharing stays paused after a restart or an update.
    #[serde(default)]
    pub paused: bool,
}

pub fn path() -> PathBuf {
    let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    base.join("CML Companion").join("config.json")
}

/// Reads the settings. A missing or damaged file gives the defaults: not paired, so nothing is sent.
pub fn load() -> Config {
    let mut config: Config =
        std::fs::read_to_string(path()).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
    if !address::site_allowed(&config.site) {
        // Empty, or not https. A token for another address must not go to the normal site.
        if !config.site.is_empty() {
            config.token = None;
        }
        config.site = DEFAULT_SITE.to_owned();
    }
    config
}

fn save(config: &Config) -> std::io::Result<()> {
    let path = path();
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::write(&path, serde_json::to_string_pretty(config)?)?;
    // The file holds the upload token. On Windows, %APPDATA% is already private to the account.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

/// Changes the settings file, starting from what is on disk now. Two tasks can't undo each other's changes this way:
/// a blueprint import that finishes after Unpair must not bring the token back.
pub fn update(change: impl FnOnce(&mut Config)) -> std::io::Result<()> {
    static LOCK: Mutex<()> = Mutex::new(());
    let _guard = LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let mut config = load();
    change(&mut config);
    save(&config)
}

/// Unpair: deletes the token, the handle, the saved passphrase and the unread death lines from this PC.
pub fn forget_member() -> std::io::Result<()> {
    #[cfg(windows)]
    crate::secret::forget();
    // The file is usually not there, so an error here is normal.
    let _ = std::fs::remove_file(crate::kills::unread_path());
    update(|c| {
        c.token = None;
        c.sc_handle = None;
        c.paused = false;
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pause_is_kept_in_the_settings_file() {
        let paused = Config { paused: true, ..Default::default() };
        let text = serde_json::to_string(&paused).unwrap();
        assert!(serde_json::from_str::<Config>(&text).unwrap().paused);
    }

    #[test]
    fn a_settings_file_from_an_older_version_still_loads() {
        let old = r#"{"site":"https://cml.tools","token":null,"sc_handle":null}"#;
        let config: Config = serde_json::from_str(old).unwrap();
        assert!(!config.paused);
        assert_eq!(config.auto_update, None);
    }
}
