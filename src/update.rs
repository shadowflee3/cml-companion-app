//! Updates (0.5.0: "Update available"; 0.5.1: automatic updates and signatures).
//! The app asks the CML.tools site it is set up for which version is newest. From 0.5.1 it installs a newer one by
//! itself while Star Citizen isn't connected, unless the member turned off "Install updates automatically" in the
//! tray menu (then it only tells, as in 0.5.0). Either way the new file comes only from that same site over https,
//! must match the size and SHA-256 the site lists, is at most 40 MB, AND must carry an Ed25519 signature made with
//! the CML signing key, whose private half is kept offline from the website. So a break-in
//! on the website alone can't push a fake app. Then the running file is renamed to *.old, the new one takes its
//! name, and it is started.
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

pub const MAX_BYTES: u64 = 40 * 1024 * 1024;

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Latest {
    pub version: String,
    pub sha256: String,
    pub size: u64,
    #[serde(default)]
    pub notes: String,
    /// Ed25519 signature (128 hex characters, from 0.5.1) of release_message(version, sha256). Empty means unsigned,
    /// which 0.5.1+ refuses. Signing the version with the checksum means an old signed file can't pose as a new one.
    #[serde(default)]
    pub signature: String,
}

/// Public half of the CML Companion signing key. It is meant to be public: it can only check signatures, not make them.
pub const SIGNING_KEY_HEX: &str = "93a962bc585333261b8feddd05cfff56bf21ffe2986532082f59e9759452c129";

fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 { return None; }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect()
}

/// What the signing key signs for a release: the version and the file's SHA-256.
pub fn release_message(version: &str, sha256_hex: &str) -> String {
    format!("CML-Companion-Release\n{}\n{}", version.trim(), sha256_hex.trim().to_ascii_lowercase())
}

/// True when `sig_hex` is a valid signature of `bytes` by the key `key_hex`.
pub fn signed_by(key_hex: &str, bytes: &[u8], sig_hex: &str) -> bool {
    use ed25519_dalek::{Signature, Verifier, VerifyingKey};
    let (Some(k), Some(s)) = (unhex(key_hex), unhex(sig_hex.trim())) else { return false };
    let (Ok(k), Ok(s)) = (<[u8; 32]>::try_from(k), <[u8; 64]>::try_from(s)) else { return false };
    let Ok(vk) = VerifyingKey::from_bytes(&k) else { return false };
    vk.verify(bytes, &Signature::from_bytes(&s)).is_ok()
}

#[cfg(not(test))]
fn trusted_key() -> &'static str { SIGNING_KEY_HEX }
#[cfg(test)]
fn trusted_key() -> &'static str { tests::TEST_KEY_HEX.as_str() }

/// "1.2.3" -> (1, 2, 3). Anything else is None (and never counts as newer).
pub fn parse(v: &str) -> Option<(u64, u64, u64)> {
    let mut it = v.trim().trim_start_matches('v').split('.').map(|p| p.parse::<u64>().ok());
    let r = (it.next()??, it.next()??, it.next()??);
    if it.next().is_some() { return None; }
    Some(r)
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    matches!((parse(candidate), parse(current)), (Some(a), Some(b)) if a > b)
}

/// True when the address points at this PC itself.
pub fn is_this_pc(u: &reqwest::Url) -> bool {
    matches!(u.scheme(), "http" | "https") && u.username().is_empty() && matches!(u.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))
}

/// Only an https site, or a test site on this PC. The host is read from the parsed address, so
/// "http://localhost.example.com" does not pass as local.
pub fn site_ok(site: &str) -> bool {
    reqwest::Url::parse(site).is_ok_and(|u| (u.scheme() == "https" && u.host_str().is_some() && u.username().is_empty()) || is_this_pc(&u))
}

fn url(site: &str, path: &str) -> String {
    format!("{}{}", site.trim_end_matches('/'), path)
}

/// The newest version on the site, if it is newer than this app. Ok(None) when up to date or none is listed.
pub async fn check(client: &reqwest::Client, site: &str) -> Result<Option<Latest>, String> {
    if !site_ok(site) { return Err("updates need an https site".into()); }
    let r = client.get(url(site, "/api/companion/latest")).send().await.map_err(|e| format!("could not reach {site}: {e}"))?;
    if r.status().as_u16() == 404 { return Ok(None); }
    if !r.status().is_success() { return Err(format!("the site answered {}", r.status())); }
    let l: Latest = r.json().await.map_err(|e| format!("unexpected answer: {e}"))?;
    let hex_ok = l.sha256.len() == 64 && l.sha256.chars().all(|c| c.is_ascii_hexdigit());
    if !hex_ok || l.size == 0 || l.size > MAX_BYTES { return Err("the site's update listing is not valid".into()); }
    Ok(is_newer(&l.version, crate::VERSION).then_some(l))
}

/// Downloads the listed version next to `exe` as `<exe>.new` and checks it. Returns the path of the new file.
pub async fn download(client: &reqwest::Client, site: &str, l: &Latest, exe: &Path) -> Result<PathBuf, String> {
    if !site_ok(site) { return Err("updates need an https site".into()); }
    let u = url(site, &format!("/api/companion/download?version={}", l.version));
    let mut r = client.get(u).timeout(std::time::Duration::from_secs(300)).send().await.map_err(|e| format!("download failed: {e}"))?;
    if !r.status().is_success() { return Err(format!("download failed: the site answered {}", r.status())); }
    if l.size > MAX_BYTES { return Err("download is too large".into()); }
    // Read piece by piece and stop as soon as it is longer than the site listed.
    let mut bytes = Vec::new();
    while let Some(c) = r.chunk().await.map_err(|e| format!("download failed: {e}"))? {
        if bytes.len() as u64 + c.len() as u64 > l.size { return Err("the download is not the size the site listed, so it was not used".into()); }
        bytes.extend_from_slice(&c);
    }
    if bytes.len() as u64 != l.size { return Err("the download is not the size the site listed, so it was not used".into()); }
    let got = hex(&Sha256::digest(&bytes));
    if !got.eq_ignore_ascii_case(&l.sha256) { return Err("the download does not match its checksum, so it was not used".into()); }
    if !signed_by(trusted_key(), release_message(&l.version, &got).as_bytes(), &l.signature) {
        return Err("the download is not signed with the CML key, so it was not used".into());
    }
    let new = with_suffix(exe, "new");
    std::fs::write(&new, &bytes).map_err(|e| format!("could not save the update: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&new, std::fs::Permissions::from_mode(0o755));
    }
    Ok(new)
}

/// Puts the downloaded file in place of `exe` (the running file is kept as `<exe>.old` until the next start).
pub fn swap(exe: &Path, new: &Path) -> Result<(), String> {
    let old = with_suffix(exe, "old");
    let _ = std::fs::remove_file(&old);
    std::fs::rename(exe, &old).map_err(|e| format!("could not replace the app: {e}"))?;
    if let Err(e) = std::fs::rename(new, exe) {
        let _ = std::fs::rename(&old, exe); // put the old one back
        return Err(format!("could not replace the app: {e}"));
    }
    Ok(())
}

/// Removes a `<exe>.old` left by an earlier update (it can't be removed while it is still running).
pub fn clean_old() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(with_suffix(&exe, "old"));
        let _ = std::fs::remove_file(with_suffix(&exe, "new"));
    }
}

pub fn with_suffix(exe: &Path, s: &str) -> PathBuf {
    let mut n = exe.as_os_str().to_owned();
    n.push(".");
    n.push(s);
    PathBuf::from(n)
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};
    fn test_signer() -> SigningKey { SigningKey::from_bytes(&[7u8; 32]) }
    pub static TEST_KEY_HEX: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| hex(test_signer().verifying_key().as_bytes()));
    pub fn test_sign(b: &[u8]) -> String { hex(&test_signer().sign(b).to_bytes()) }

    #[test]
    fn signatures_are_checked() {
        let good = test_sign(b"app");
        assert!(signed_by(&TEST_KEY_HEX, b"app", &good));
        assert!(!signed_by(&TEST_KEY_HEX, b"app2", &good));
        assert!(!signed_by(&TEST_KEY_HEX, b"app", ""));
        assert!(!signed_by(SIGNING_KEY_HEX, b"app", &good), "a signature from another key is refused");
        let m = release_message("0.5.1", "AB");
        assert_eq!(m, "CML-Companion-Release\n0.5.1\nab");
        let s = test_sign(m.as_bytes());
        assert!(!signed_by(&TEST_KEY_HEX, release_message("0.5.2", "ab").as_bytes(), &s), "a signature for one version doesn't fit another");
    }
    #[test]
    fn versions_compare() {
        assert!(is_newer("0.5.1", "0.5.0"));
        assert!(is_newer("1.0.0", "0.9.9"));
        assert!(!is_newer("0.5.0", "0.5.0"));
        assert!(!is_newer("0.4.9", "0.5.0"));
        assert!(!is_newer("0.5", "0.4.0"));
        assert!(!is_newer("0.6.0-beta", "0.5.0"));
        assert!(!site_ok("http://cml.tools"));
        assert!(site_ok("https://cml.tools"));
        assert!(site_ok("http://127.0.0.1:3100"));
        assert!(!site_ok("http://localhost.example.com"));
        assert!(!site_ok("http://127.0.0.1.example.com"));
        assert!(!site_ok("http://127.0.0.1@example.com"));
        assert!(!site_ok("https://cml.tools@example.com"));
        assert!(!site_ok("ftp://127.0.0.1") && !site_ok("cml.tools") && !site_ok(""));
    }
    /// A server that sends more than it listed is cut off, and a file with a bad signature is not saved.
    #[tokio::test]
    async fn downloads_are_checked() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        async fn serve(body: &'static [u8]) -> String {
            let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let site = format!("http://{}", l.local_addr().unwrap());
            tokio::spawn(async move {
                let (mut s, _) = l.accept().await.unwrap();
                let _ = s.read(&mut [0u8; 4096]).await;
                let _ = s.write_all(b"HTTP/1.1 200 OK\r\nconnection: close\r\n\r\n").await;
                let _ = s.write_all(body).await;
            });
            site
        }
        let d = std::env::temp_dir().join(format!("cmlc-dl-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let exe = d.join("app");
        let c = reqwest::Client::new();
        let sha = hex(&Sha256::digest(b"new app"));
        let good = Latest { version: "9.0.0".into(), sha256: sha.clone(), size: 7, notes: String::new(), signature: test_sign(release_message("9.0.0", &sha).as_bytes()) };
        let e = download(&c, &serve(b"new app and much more").await, &good, &exe).await.unwrap_err();
        assert!(e.contains("size"), "{e}");
        let e = download(&c, &serve(b"new apx").await, &good, &exe).await.unwrap_err();
        assert!(e.contains("checksum"), "{e}");
        let newer = Latest { version: "9.0.1".into(), ..good.clone() };
        let e = download(&c, &serve(b"new app").await, &newer, &exe).await.unwrap_err();
        assert!(e.contains("not signed"), "{e}");
        assert!(!with_suffix(&exe, "new").exists());
        let p = download(&c, &serve(b"new app").await, &good, &exe).await.unwrap();
        assert_eq!(std::fs::read(p).unwrap(), b"new app");
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn swap_keeps_the_old_file_and_puts_the_new_one_in_place() {
        let d = std::env::temp_dir().join(format!("cmlc-upd-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let exe = d.join("cml-companion.exe");
        std::fs::write(&exe, b"old").unwrap();
        let new = with_suffix(&exe, "new");
        std::fs::write(&new, b"new").unwrap();
        swap(&exe, &new).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"new");
        assert_eq!(std::fs::read(with_suffix(&exe, "old")).unwrap(), b"old");
        let _ = std::fs::remove_dir_all(&d);
    }
}
