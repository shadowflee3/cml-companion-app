//! The settings file: `%APPDATA%\CML Companion\config.json` on Windows, and `~/.config/CML Companion/config.json` on Linux.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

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
    /// A folder with Game.log that the member gave with `--folder`, besides the usual ones.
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
    /// "Edge screen" in the tray menu.
    #[serde(default)]
    pub edge_screen: bool,
    /// The key in the link of the Edge screen. It is only of use on this PC.
    #[serde(default)]
    pub edge_key: Option<String>,
}

pub fn path() -> PathBuf {
    let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
    base.join("CML Companion").join("config.json")
}

/// Reads the settings. If the file is there but can't be read just now, the answer is the careful one: not paired, paused,
/// and no automatic updates.
pub fn load() -> Config {
    let careful = || Config { paused: true, auto_update: Some(false), ..Default::default() };
    read(&path()).unwrap_or_else(|_| usable(careful()))
}

/// The settings in this file, or the defaults when there is no file or it is damaged.
fn read(path: &Path) -> io::Result<Config> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(usable(serde_json::from_str(&text).unwrap_or_default())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(usable(Config::default())),
        Err(e) => Err(e),
    }
}

/// Makes sure that there is a site, and that the token only goes to the site it is for.
fn usable(mut config: Config) -> Config {
    if !address::site_allowed(&config.site) {
        // Empty, or not https.
        if !config.site.is_empty() {
            config.token = None;
        }
        config.site = DEFAULT_SITE.to_owned();
    }
    config
}

/// Changes the settings file, starting from what is on disk now. The lock is there because two tasks, or the tray app and
/// a command, can do this at the same time. Without it, a blueprint import that ends just after Unpair could bring the
/// token back.
pub fn update(change: impl FnOnce(&mut Config)) -> io::Result<()> {
    update_file(&path(), change)
}

fn update_file(path: &Path, change: impl FnOnce(&mut Config)) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let lock = File::create(path.with_extension("lock"))?;
    lock.lock()?;
    // If the file is there but can't be read, stop here. Saving the defaults over it would lose the member's choices.
    let mut config = read(path)?;
    change(&mut config);
    // Write a new file first and then swap it in, so that a crash can't leave half a file.
    let new = path.with_extension("new");
    fs::write(&new, serde_json::to_string_pretty(&config)?)?;
    // The file holds the upload token. On Windows, %APPDATA% is already private to the account.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&new, fs::Permissions::from_mode(0o600))?;
    }
    fs::rename(&new, path)
}

/// Unpair: deletes the token, the handle and the unread death lines from this PC. `secret::forget` deletes the passphrase.
pub fn forget_member() -> io::Result<()> {
    // The file is usually not there, so an error here is normal.
    let _ = fs::remove_file(crate::kills::unread_path());
    update(|c| {
        c.token = None;
        c.sc_handle = None;
        c.paused = false;
        c.edge_screen = false;
        c.edge_key = None;
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_are_kept() {
        let folder = crate::test_folder("config");
        let path = folder.join("config.json");
        assert_eq!(read(&path).unwrap().site, DEFAULT_SITE, "no file yet");
        update_file(&path, |c| c.token = Some("t".into())).unwrap();
        update_file(&path, |c| c.paused = true).unwrap();
        let config = read(&path).unwrap();
        assert!(config.paused);
        assert_eq!(config.token.as_deref(), Some("t"));
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_file_that_cannot_be_read_is_not_overwritten() {
        let folder = crate::test_folder("config-unreadable");
        let path = folder.join("config.json");
        // Not text, so reading it fails.
        fs::write(&path, [0xff, 0xfe]).unwrap();
        assert!(update_file(&path, |c| c.paused = true).is_err());
        assert_eq!(fs::read(&path).unwrap(), [0xff, 0xfe]);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn many_changes_at_once_do_not_undo_each_other() {
        let folder = crate::test_folder("config-many");
        let path = folder.join("config.json");
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    for _ in 0..10 {
                        update_file(&path, |c| c.sc_handle.get_or_insert_default().push('x')).unwrap();
                    }
                });
            }
        });
        assert_eq!(read(&path).unwrap().sc_handle.unwrap().len(), 80);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_token_for_another_address_is_not_used() {
        let odd = Config { site: "http://example.com".into(), token: Some("t".into()), ..Default::default() };
        let config = usable(odd);
        assert_eq!((config.site.as_str(), config.token), (DEFAULT_SITE, None));
    }

    #[test]
    fn a_settings_file_from_an_older_version_still_loads() {
        let old = r#"{"site":"https://cml.tools","token":null,"sc_handle":null}"#;
        let config: Config = serde_json::from_str(old).unwrap();
        assert!(!config.paused);
        assert_eq!(config.auto_update, None);
    }
}
