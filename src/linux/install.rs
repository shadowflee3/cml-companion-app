//! Puts the app in its place for this account, and takes it away again. It needs no admin rights and changes nothing
//! outside the member's home folder, so it also works on systems that can't be changed, such as SteamOS.

use std::fs::{self, Permissions};
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use super::autostart;
use crate::{config, secret};

const ICON: &str = include_str!("icon.svg");

struct Places {
    /// `~/.local/bin/cml-companion`
    app: PathBuf,
    /// The entry in the list of apps.
    entry: PathBuf,
    icon: PathBuf,
}

impl Places {
    fn find() -> io::Result<Self> {
        let programs = dirs::executable_dir().ok_or(io::ErrorKind::NotFound)?;
        let data = dirs::data_dir().ok_or(io::ErrorKind::NotFound)?;
        Ok(Places {
            app: programs.join("cml-companion"),
            entry: data.join("applications/cml-companion.desktop"),
            icon: data.join("icons/hicolor/scalable/apps/cml-companion.svg"),
        })
    }
}

/// Whether `exe` is the installed copy.
pub fn is_installed(exe: &Path) -> bool {
    Places::find().is_ok_and(|places| places.app == exe)
}

/// Copies the running program to its place and adds it to the list of apps. Gives that place. An older version there is
/// replaced, also while it runs.
pub fn install() -> io::Result<PathBuf> {
    let places = Places::find()?;
    let exe = std::env::current_exe()?;
    if exe != places.app {
        // First a copy next to it, then a swap, so that there is never half a program.
        let new = places.app.with_extension("new");
        write(&new, &fs::read(exe)?)?;
        fs::set_permissions(&new, Permissions::from_mode(0o755))?;
        fs::rename(&new, &places.app)?;
    }
    write(&places.icon, ICON.as_bytes())?;
    write(&places.entry, desktop_file(&places.app, &[]).as_bytes())?;
    Ok(places.app)
}

/// Removes what `install` and "Start when I sign in" made. The settings and the saved passphrase only go if asked.
pub fn uninstall(settings_too: bool) -> io::Result<()> {
    let places = Places::find()?;
    autostart::set(false, &places.app)?;
    for path in [places.entry, places.icon, places.app.with_extension("old"), places.app] {
        remove(fs::remove_file(path))?;
    }
    if settings_too {
        secret::forget();
        if let Some(folder) = config::path().parent() {
            remove(fs::remove_dir_all(folder))?;
        }
    }
    Ok(())
}

/// Something that isn't there doesn't have to be removed.
fn remove(result: io::Result<()>) -> io::Result<()> {
    result.or_else(|e| if e.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
}

fn write(path: &Path, content: &[u8]) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::write(path, content)
}

/// An entry for the list of apps, or for the programs that start at sign-in
/// (https://specifications.freedesktop.org/desktop-entry-spec/).
pub fn desktop_file(exe: &Path, arguments: &[&str]) -> String {
    let command: Vec<String> = [&*exe.to_string_lossy()].iter().chain(arguments).map(|part| quoted(part)).collect();
    format!(
        "[Desktop Entry]\nType=Application\nName=CML Companion\nComment=Star Citizen telemetry for CML.tools\n\
         Exec={}\nIcon=cml-companion\nTerminal=false\nCategories=Utility;\n",
        command.join(" ")
    )
}

/// A part of a command, as `Exec` needs it. The specification asks for two rounds of backslashes: one because of the
/// quotes, and one that holds for every text in such a file. A % would start a placeholder.
fn quoted(part: &str) -> String {
    if part.bytes().all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b)) {
        return part.to_owned();
    }
    let mut text = String::from("\"");
    for letter in part.chars() {
        match letter {
            '\\' => text.push_str(r"\\\\"),
            '"' | '`' | '$' => text.extend(['\\', '\\', letter]),
            '%' => text.push_str("%%"),
            _ => text.push(letter),
        }
    }
    text + "\""
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn odd_folder_names_are_quoted() {
        assert_eq!(quoted("/home/me/.local/bin/cml-companion"), "/home/me/.local/bin/cml-companion");
        assert_eq!(quoted("/home/a b/app"), r#""/home/a b/app""#);
        assert_eq!(quoted(r#"/a$b%c"d\e"#), r#""/a\\$b%%c\\"d\\\\e""#);
    }
}
