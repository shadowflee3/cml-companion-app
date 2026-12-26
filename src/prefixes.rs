//! Finds Star Citizen on Linux. The game is a Windows program. It runs in Wine or Proton, which give it a folder that looks
//! like a Windows PC, the "prefix". Each launcher keeps those in a place of its own.
//!
//! The sure way is to ask the running game: its process says which prefix it uses. For the time before the game starts,
//! this also looks in the usual places. It only looks for folders; gamelog.rs opens the log in them.

use std::ffi::OsStr;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

/// Where the RSI Launcher puts the game, inside a prefix.
const INSTALL: &str = "drive_c/Program Files/Roberts Space Industries/StarCitizen";
const GAME: &[u8] = b"StarCitizen.exe";

/// Folders in the member's home that hold prefixes, or folders with prefixes in them, for the launchers that people use:
/// LUG Helper, Lutris and umu (`Games`), Heroic, Bottles, Faugus and Steam. The ones under `.var/app` are for their Flatpak
/// versions.
const PREFIX_FOLDERS: [&str; 14] = [
    "Games",
    "Games/umu",
    "Games/Heroic/Prefixes",
    "Games/Heroic/Prefixes/default",
    "Faugus",
    ".local/share/bottles/bottles",
    ".local/share/Steam/steamapps/compatdata",
    ".steam/steam/steamapps/compatdata",
    ".var/app/net.lutris.Lutris/Games",
    ".var/app/net.lutris.Lutris/data/lutris/prefixes",
    ".var/app/com.usebottles.bottles/data/bottles/bottles",
    ".var/app/com.heroicgameslauncher.hgl/config/heroic/Prefixes/default",
    ".var/app/io.github.Faugus.faugus-launcher/Faugus",
    ".var/app/com.valvesoftware.Steam/.local/share/Steam/steamapps/compatdata",
];

/// The usual places of the game. Each holds folders like `LIVE`. They may not exist.
pub fn game_folders() -> Vec<PathBuf> {
    dirs::home_dir().map(|home| game_folders_in(&home)).unwrap_or_default()
}

fn game_folders_in(home: &Path) -> Vec<PathBuf> {
    // LUG Helper remembers where the member put the game.
    let chosen = fs::read_to_string(home.join(".config/starcitizen-lug/gamedir.conf")).unwrap_or_default();
    let chosen = Some(chosen.trim()).filter(|path| !path.is_empty()).map(PathBuf::from);

    let in_folders = PREFIX_FOLDERS.iter().flat_map(|folder| folders_in(&home.join(folder)));
    let prefixes = in_folders.chain([home.join(".wine")]);
    // Proton has the prefix one level deeper.
    let installs = prefixes.flat_map(|prefix| [prefix.join(INSTALL), prefix.join("pfx").join(INSTALL)]);
    chosen.into_iter().chain(installs.filter(|install| install.is_dir())).collect()
}

fn folders_in(folder: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    entries.map(|entry| entry.path()).filter(|path| path.is_dir()).collect()
}

/// The folder of the running game, such as `.../StarCitizen/LIVE`. It only looks at the member's own programs.
pub fn running_game() -> Option<PathBuf> {
    let me = fs::metadata("/proc/self").ok()?.uid();
    let processes = fs::read_dir("/proc").ok()?.flatten().filter(|p| p.metadata().is_ok_and(|m| m.uid() == me));
    processes.map(|process| process.path()).find_map(|process| {
        let command = fs::read(process.join("cmdline")).ok()?;
        let program = game_in(&command)?;
        folder_of(program, &fs::read(process.join("environ")).ok()?)
    })
}

/// The path of the game in the command of a process, for example `C:\...\LIVE\Bin64\StarCitizen.exe`. Each part of a
/// command ends with a 0.
fn game_in(command: &[u8]) -> Option<&[u8]> {
    let program = command.split(|&b| b == 0).next()?;
    let start = program.len().checked_sub(GAME.len())?;
    program[start..].eq_ignore_ascii_case(GAME).then_some(program)
}

/// The folder above `Bin64`, as Linux knows it. The environment says which prefix the process uses. In a prefix,
/// `dosdevices` has a link for each Windows drive.
fn folder_of(program: &[u8], environment: &[u8]) -> Option<PathBuf> {
    let program = String::from_utf8(program.to_vec()).ok()?.replace('\\', "/");
    if program.starts_with('/') {
        return above_bin(Path::new(&program));
    }
    let (drive, path) = program.split_at_checked(2).filter(|(drive, _)| drive.ends_with(':'))?;
    let prefix = environment.split(|&b| b == 0).find_map(|entry| entry.strip_prefix(b"WINEPREFIX="))?;
    let drive = Path::new(OsStr::from_bytes(prefix)).join("dosdevices").join(drive.to_ascii_lowercase());
    above_bin(&drive.join(path.trim_start_matches('/')))
}

fn above_bin(program: &Path) -> Option<PathBuf> {
    program.parent()?.parent()?.canonicalize().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_usual_places() {
        let home = crate::test_folder("prefixes");
        let mut expected = Vec::new();
        for prefix in ["Games/star-citizen", ".wine", ".local/share/Steam/steamapps/compatdata/123/pfx"] {
            expected.push(home.join(prefix).join(INSTALL));
            fs::create_dir_all(expected.last().unwrap()).unwrap();
        }
        fs::create_dir_all(home.join("Games/another game")).unwrap();
        fs::create_dir_all(home.join(".config/starcitizen-lug")).unwrap();
        fs::write(home.join(".config/starcitizen-lug/gamedir.conf"), "/mnt/big disk/StarCitizen\n").unwrap();
        expected.push("/mnt/big disk/StarCitizen".into());

        let mut found = game_folders_in(&home);
        found.sort();
        expected.sort();
        assert_eq!(found, expected);
        fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn the_running_game_says_where_it_is() {
        let prefix = crate::test_folder("running-game");
        let live = prefix.join("games/StarCitizen/LIVE");
        fs::create_dir_all(live.join("Bin64")).unwrap();
        fs::create_dir_all(prefix.join("dosdevices")).unwrap();
        std::os::unix::fs::symlink("../games", prefix.join("dosdevices/d:")).unwrap();
        let live = live.canonicalize().unwrap();

        let command = b"D:\\StarCitizen\\LIVE\\Bin64\\StarCitizen.exe\0-no_login_dialog\0";
        let environment = format!("LANG=C\0WINEPREFIX={}\0", prefix.display());
        let program = game_in(command).unwrap();
        assert_eq!(folder_of(program, environment.as_bytes()), Some(live.clone()));
        assert_eq!(folder_of(program, b"LANG=C\0"), None, "no prefix");

        let linux_path = format!("{}/Bin64/StarCitizen.exe", live.display());
        assert_eq!(folder_of(linux_path.as_bytes(), b""), Some(live));
        for other in [&b"C:\\StarCitizen_Launcher.exe\0"[..], b"grep\0StarCitizen.exe\0", b""] {
            assert_eq!(game_in(other), None);
        }
        fs::remove_dir_all(&prefix).unwrap();
    }
}
