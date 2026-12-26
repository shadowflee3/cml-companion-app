//! Updates. The app asks the site it is paired with for the newest version. A newer one is only used when it
//! - comes from that same site over https,
//! - is for this system,
//! - has the size and SHA-256 that the site lists, and
//! - carries an Ed25519 signature made with the CML signing key.
//!
//! The private half of that key is kept away from the website, so someone who breaks into the website can't push a fake
//! app. When updates are looked for and installed is in desktop/updates.rs.

use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ed25519_dalek::{Signature, VerifyingKey};
use reqwest::StatusCode;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::address;

/// Largest app file that is accepted, in bytes.
const MAX_BYTES: u64 = 40 * 1024 * 1024;
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(300);
/// The public half of the CML signing key. It can check signatures, not make them.
const SIGNING_KEY: &str = "93a962bc585333261b8feddd05cfff56bf21ffe2986532082f59e9759452c129";

/// Windows and Linux have their own app files. The site gets this name, and the file must begin with these bytes. The
/// signature is for one file, so it fits only one system. This check says so before a file for the other one is put in
/// place, whatever the site answers.
#[cfg(windows)]
const SYSTEM: (&str, &[u8]) = ("windows", b"MZ");
#[cfg(target_os = "linux")]
const SYSTEM: (&str, &[u8]) = ("linux", b"\x7fELF");
/// What a site means that doesn't say which system a version is for. It offered no Linux files then.
const SYSTEM_BY_DEFAULT: &str = "windows";

/// What the site says about its newest version.
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    #[serde(default)]
    system: Option<String>,
    sha256: String,
    size: u64,
    #[serde(default)]
    pub notes: String,
    /// The signature of `signed_text`, as 128 hex characters.
    #[serde(default)]
    signature: String,
}

impl Release {
    /// The text that the signature is for. It holds the version too, so an old signed file can't pose as a new one.
    fn signed_text(&self) -> String {
        format!("CML-Companion-Release\n{}\n{}", self.version, self.sha256.to_ascii_lowercase())
    }

    fn is_for_this_system(&self) -> bool {
        self.system.as_deref().unwrap_or(SYSTEM_BY_DEFAULT) == SYSTEM.0
    }

    fn check_signature(&self, key: &str) -> bool {
        let verify = || {
            let key = VerifyingKey::from_bytes(&from_hex(key)?).ok()?;
            let signature = Signature::from_bytes(&from_hex(self.signature.trim())?);
            key.verify_strict(self.signed_text().as_bytes(), &signature).ok()
        };
        verify().is_some()
    }

    /// Whether these bytes are the file that was signed.
    fn check_file(&self, bytes: &[u8], key: &str) -> Result<(), String> {
        if bytes.len() as u64 != self.size {
            return Err("the download is not the size the site listed, so it was not used".into());
        }
        if !to_hex(&Sha256::digest(bytes)).eq_ignore_ascii_case(&self.sha256) {
            return Err("the download does not match its checksum, so it was not used".into());
        }
        if !self.check_signature(key) {
            return Err("the download is not signed with the CML key, so it was not used".into());
        }
        if !bytes.starts_with(SYSTEM.1) {
            return Err("the download is not an app for this system, so it was not used".into());
        }
        Ok(())
    }
}

fn from_hex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let mut bytes = [0; N];
    if text.len() != 2 * N || !text.is_ascii() {
        return None;
    }
    for (i, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(bytes)
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut text, byte| {
        // Writing to a String can't fail.
        let _ = write!(text, "{byte:02x}");
        text
    })
}

/// "1.2.3" as numbers. None for anything else, so an odd version never counts as newer.
fn parse_version(version: &str) -> Option<[u32; 3]> {
    let parts: Option<Vec<u32>> = version.split('.').map(|part| part.parse().ok()).collect();
    parts?.try_into().ok()
}

fn is_newer(candidate: &str, current: &str) -> bool {
    matches!((parse_version(candidate), parse_version(current)), (Some(a), Some(b)) if a > b)
}

fn url(site: &str, rest: &str) -> Result<String, String> {
    if !address::site_allowed(site) {
        return Err("updates need an https site".into());
    }
    Ok(format!("{}/api/companion/{rest}", site.trim_end_matches('/')))
}

/// The newest version on the site, if it is newer than this app.
pub async fn check(client: &reqwest::Client, site: &str) -> Result<Option<Release>, String> {
    let answer = client
        .get(url(site, &format!("latest?system={}", SYSTEM.0))?)
        .send()
        .await
        .map_err(|e| format!("could not reach {site}: {e}"))?;
    match answer.status() {
        StatusCode::OK => {}
        // The site has no version to offer.
        StatusCode::NOT_FOUND => return Ok(None),
        status => return Err(format!("the site answered {status}")),
    }
    let release: Release = answer.json().await.map_err(|e| format!("unexpected answer: {e}"))?;
    Ok((release.is_for_this_system() && is_newer(&release.version, crate::VERSION)).then_some(release))
}

/// Downloads a version, checks it, and saves it next to `exe` as `<exe>.new`.
pub async fn download(client: &reqwest::Client, site: &str, release: &Release, exe: &Path) -> Result<PathBuf, String> {
    download_signed_by(SIGNING_KEY, client, site, release, exe).await
}

async fn download_signed_by(
    key: &str,
    client: &reqwest::Client,
    site: &str,
    release: &Release,
    exe: &Path,
) -> Result<PathBuf, String> {
    let failed = |e: reqwest::Error| format!("download failed: {e}");
    if release.size > MAX_BYTES {
        return Err("the download is too large".into());
    }
    let url = url(site, &format!("download?version={}&system={}", release.version, SYSTEM.0))?;
    let mut answer = client.get(url).timeout(DOWNLOAD_TIMEOUT).send().await.map_err(failed)?;
    if answer.status() != StatusCode::OK {
        return Err(format!("download failed: the site answered {}", answer.status()));
    }
    let mut bytes = Vec::new();
    // Stop reading once it is longer than the site listed. `check_file` then refuses it.
    while bytes.len() as u64 <= release.size {
        let Some(piece) = answer.chunk().await.map_err(failed)? else {
            break;
        };
        bytes.extend_from_slice(&piece);
    }
    release.check_file(&bytes, key)?;
    let new = with_suffix(exe, "new");
    save(&new, &bytes).map_err(|e| format!("could not save the update: {e}"))?;
    Ok(new)
}

fn save(path: &Path, app: &[u8]) -> std::io::Result<()> {
    std::fs::write(path, app)?;
    // Linux only starts a file that is marked as a program.
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

/// Checks a downloaded version once more, because it may have waited for the game to close, and puts it in place.
pub fn install(release: &Release, exe: &Path, new: &Path) -> Result<(), String> {
    let bytes = std::fs::read(new).map_err(|e| format!("could not read the update: {e}"))?;
    release.check_file(&bytes, SIGNING_KEY)?;
    swap(exe, new)
}

/// Puts the new file in the place of `exe`. Windows can't delete a program that runs, but it can rename it, so the
/// running file becomes `<exe>.old`. The next start removes it.
fn swap(exe: &Path, new: &Path) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("could not replace the app: {e}");
    let old = with_suffix(exe, "old");
    // It is usually not there. If it can't be removed, the rename below says so.
    let _ = std::fs::remove_file(&old);
    std::fs::rename(exe, &old).map_err(failed)?;
    std::fs::rename(new, exe).map_err(|e| {
        // Put the old one back, so that there is always an app.
        let _ = std::fs::rename(&old, exe);
        failed(e)
    })
}

/// Removes what an earlier update left next to the app. Only the tray app does this, when it starts: a command could
/// remove an update that the tray app is about to install.
pub fn remove_leftovers() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    for suffix in ["old", "new"] {
        // They are usually not there.
        let _ = std::fs::remove_file(with_suffix(&exe, suffix));
    }
}

fn with_suffix(exe: &Path, suffix: &str) -> PathBuf {
    let mut name = exe.as_os_str().to_owned();
    name.push(".");
    name.push(suffix);
    name.into()
}

#[cfg(test)]
mod tests {
    use ed25519_dalek::{Signer, SigningKey};

    use super::*;
    use crate::test_site::TestSite;

    #[cfg(windows)]
    const APP: &[u8] = b"MZ new app";
    #[cfg(target_os = "linux")]
    const APP: &[u8] = b"\x7fELF new app";

    /// A key only for these tests.
    fn test_key() -> SigningKey {
        SigningKey::from_bytes(&[7; 32])
    }

    fn test_public_key() -> String {
        to_hex(test_key().verifying_key().as_bytes())
    }

    fn release(version: &str) -> Release {
        release_of(version, APP)
    }

    fn release_of(version: &str, app: &[u8]) -> Release {
        let mut release = Release {
            version: version.into(),
            system: Some(SYSTEM.0.into()),
            sha256: to_hex(&Sha256::digest(app)),
            size: app.len() as u64,
            notes: String::new(),
            signature: String::new(),
        };
        release.signature = to_hex(&test_key().sign(release.signed_text().as_bytes()).to_bytes());
        release
    }

    #[test]
    fn the_signature_covers_the_version_and_the_file() {
        let key = test_public_key();
        let good = release("9.0.0");
        assert_eq!(good.check_file(APP, &key), Ok(()));
        assert!(good.check_file(APP, SIGNING_KEY).unwrap_err().contains("not signed"), "another key");
        let mut damaged = APP.to_vec();
        *damaged.last_mut().unwrap() ^= 1;
        assert!(good.check_file(&damaged, &key).unwrap_err().contains("checksum"));
        assert!(good.check_file(&[APP, b" and more"].concat(), &key).unwrap_err().contains("size"));
        let renamed = Release { version: "9.0.1".into(), ..good.clone() };
        assert!(renamed.check_file(APP, &key).unwrap_err().contains("not signed"), "an old file as a new version");
        let unsigned = Release { signature: String::new(), ..good };
        assert!(unsigned.check_file(APP, &key).unwrap_err().contains("not signed"));
    }

    /// The site could mix up its files, or have been told to.
    #[tokio::test]
    async fn an_app_for_another_system_is_not_used() {
        let other = b"#! an app for another system";
        assert!(release_of("9.0.0", other).check_file(other, &test_public_key()).unwrap_err().contains("this system"));

        let client = crate::site::http_client();
        let answer = |system: &str| {
            let text = format!(r#"{{"version":"9.0.0",{system}"sha256":"00","size":1}}"#);
            TestSite::serve(Duration::ZERO, move |_| ("200 OK".into(), text.clone().into_bytes()))
        };
        let site = answer(&format!(r#""system":"{}","#, SYSTEM.0)).await;
        assert!(check(&client, &site.address).await.unwrap().is_some());
        assert_eq!(site.requests().last().unwrap().path, format!("/api/companion/latest?system={}", SYSTEM.0));
        let site = answer(r#""system":"another","#).await;
        assert_eq!(check(&client, &site.address).await, Ok(None));
        // An older site only knows Windows.
        let site = answer("").await;
        assert_eq!(check(&client, &site.address).await.unwrap().is_some(), cfg!(windows));
    }

    /// The text that the signing tool and the website use. All three must stay the same.
    #[test]
    fn the_signed_text() {
        let release = Release { sha256: "AB".into(), ..release("0.5.1") };
        assert_eq!(release.signed_text(), "CML-Companion-Release\n0.5.1\nab");
    }

    /// The published signature of version 0.5.1. It shows that `SIGNING_KEY` is the key that releases are signed with.
    #[test]
    fn a_real_release_is_accepted() {
        let release = Release {
            version: "0.5.1".into(),
            system: None,
            sha256: "e730164f5d246a780fade61e7812477816923ebe4d11be8c71be4779c39623ee".into(),
            size: 0,
            notes: String::new(),
            signature: "57eb9a7c69f815a7bed758234b152dc6b3601b41832a0f50a507fe7b52ffa381\
                eff21ba54dd47bb829a5e77367ceae83f19af581e1df2bd9c9298db82ce16d08"
                .into(),
        };
        assert!(release.check_signature(SIGNING_KEY));
        assert!(!Release { version: "0.5.2".into(), ..release }.check_signature(SIGNING_KEY));
    }

    #[test]
    fn versions_compare_as_numbers() {
        for (newer, older) in [("0.5.1", "0.5.0"), ("1.0.0", "0.9.9"), ("0.10.0", "0.9.0")] {
            assert!(is_newer(newer, older), "{newer} {older}");
            assert!(!is_newer(older, newer), "{older} {newer}");
        }
        for odd in ["0.5.0", "0.6", "0.6.0-beta", "0.6.0.1", "v0.6.0", ""] {
            assert!(!is_newer(odd, "0.5.0"), "{odd}");
        }
    }

    #[test]
    fn hex_must_have_the_right_length() {
        assert_eq!(from_hex("00ff"), Some([0, 255]));
        for bad in ["00f", "00ff00", "00fg", "é00"] {
            assert_eq!(from_hex::<2>(bad), None, "{bad}");
        }
    }

    #[tokio::test]
    async fn only_a_good_download_is_saved() {
        let folder = crate::test_folder("download");
        let exe = folder.join("app.exe");
        let client = crate::site::http_client();
        let key = test_public_key();
        let release = release("9.0.0");
        for bad in [&b"new apx"[..], b"something that is a lot longer than the new app", b""] {
            let site = TestSite::with_file(bad).await;
            download_signed_by(&key, &client, &site.address, &release, &exe).await.unwrap_err();
        }
        let site = TestSite::with_file(APP).await;
        download(&client, &site.address, &release, &exe).await.unwrap_err();
        assert!(!with_suffix(&exe, "new").exists());

        let new = download_signed_by(&key, &client, &site.address, &release, &exe).await.unwrap();
        assert_eq!(std::fs::read(new).unwrap(), APP);
        assert_eq!(
            site.requests().last().unwrap().path,
            format!("/api/companion/download?version=9.0.0&system={}", SYSTEM.0)
        );
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn swap_keeps_the_old_file() {
        let folder = crate::test_folder("swap");
        let exe = folder.join("app.exe");
        let new = with_suffix(&exe, "new");
        std::fs::write(&exe, "old").unwrap();
        save(&new, b"new").unwrap();
        swap(&exe, &new).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"new");
        #[cfg(target_os = "linux")]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&exe.metadata().unwrap().permissions()) & 0o777, 0o755);
        assert_eq!(std::fs::read(with_suffix(&exe, "old")).unwrap(), b"old");
        // Nothing to put in place: the app stays.
        swap(&exe, &new).unwrap_err();
        assert_eq!(std::fs::read(&exe).unwrap(), b"new");
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
