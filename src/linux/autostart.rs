//! "Start when I sign in": one file in the desktop's own list of programs that it starts
//! (https://specifications.freedesktop.org/autostart-spec/).

use std::path::{Path, PathBuf};

use super::install::desktop_file;

fn path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("autostart").join("cml-companion.desktop"))
}

/// Whether the desktop starts this program, from where it is now. A desktop's own settings can switch the entry off
/// without deleting it.
pub fn is_on(exe: &Path) -> bool {
    path().and_then(|path| std::fs::read_to_string(path).ok()).is_some_and(|text| starts(&text, exe))
}

fn starts(entry: &str, exe: &Path) -> bool {
    let ours = desktop_file(exe, &["tray", "--background"]);
    let command = ours.lines().find(|line| line.starts_with("Exec="));
    let off = ["Hidden=true", "X-GNOME-Autostart-enabled=false"];
    entry.lines().any(|line| Some(line) == command) && !entry.lines().any(|line| off.contains(&line))
}

pub fn set(on: bool, exe: &Path) -> std::io::Result<()> {
    let path = path().ok_or(std::io::ErrorKind::NotFound)?;
    if on {
        std::fs::create_dir_all(path.parent().unwrap_or(Path::new("")))?;
        return std::fs::write(path, desktop_file(exe, &["tray", "--background"]));
    }
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_entry_that_the_desktop_switched_off_is_off() {
        let exe = Path::new("/home/me/.local/bin/cml-companion");
        let entry = desktop_file(exe, &["tray", "--background"]);
        assert!(starts(&entry, exe));
        assert!(!starts(&(entry.clone() + "Hidden=true\n"), exe));
        assert!(!starts(&(entry.clone() + "X-GNOME-Autostart-enabled=false\n"), exe));
        assert!(!starts(&entry, Path::new("/home/me/Downloads/cml-companion")), "another copy");
        assert!(!starts("", exe));
    }
}
