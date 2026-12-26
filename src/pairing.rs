//! Links this PC to a member's CML.tools account. The app shows a code; the member signs in on the site and types it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use reqwest::StatusCode;

use crate::config;
use crate::site::Site;

const POLL_EVERY: Duration = Duration::from_secs(3);
/// The site's codes work for 10 minutes.
const POLLS: u32 = 200;

pub struct PairCode {
    /// What the member types on the site: 8 letters and digits.
    pub code: String,
    /// Proves to the site that the PC that asks for the token is the one that asked for the code.
    secret: String,
    /// The page where the member types the code.
    pub url: String,
}

impl PairCode {
    /// The code in two halves, which is easier to read and type: `ABCD  EFGH`.
    pub fn spaced(&self) -> String {
        let (first, second) = self.code.split_at(4);
        format!("{first}  {second}")
    }
}

fn device_name() -> String {
    #[cfg(windows)]
    let name = std::env::var("COMPUTERNAME").unwrap_or_default();
    #[cfg(target_os = "linux")]
    let name = std::fs::read_to_string("/proc/sys/kernel/hostname").unwrap_or_default();
    let name = name.trim();
    if name.is_empty() {
        "PC".to_owned()
    } else {
        name.chars().take(64).collect()
    }
}

pub async fn start(site: &Site) -> Result<PairCode, String> {
    let answer =
        site.start_pairing(&device_name()).await.map_err(|e| format!("Could not reach {}: {e}", site.address))?;
    let (Some(code), Some(secret)) = (answer["code"].as_str(), answer["poll_secret"].as_str()) else {
        let reason = answer["error"].as_str().unwrap_or("unexpected answer");
        return Err(format!("The site did not give a pairing code: {reason}"));
    };
    if code.len() != 8 || !code.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err("The site gave a pairing code this app can't read.".into());
    }
    // Only use a pairing link on the same site.
    let own_page = format!("{}/pair", site.address);
    let url = answer["pair_url"].as_str().filter(|u| u.starts_with(&own_page)).unwrap_or(&own_page);
    Ok(PairCode { code: code.to_owned(), secret: secret.to_owned(), url: url.to_owned() })
}

/// Waits until the member has typed the code on the site, then saves the token. Gives the member's name.
pub async fn wait(site: &Site, pair: &PairCode, cancel: &AtomicBool) -> Result<String, String> {
    for _ in 0..POLLS {
        tokio::time::sleep(POLL_EVERY).await;
        if cancel.load(Ordering::SeqCst) {
            return Err("Pairing cancelled.".into());
        }
        // A failed request is not the end: the next one may work.
        let Ok((status, answer)) = site.poll_pairing(&pair.code, &pair.secret).await else {
            continue;
        };
        // Closing the window while the site was answering counts too.
        if cancel.load(Ordering::SeqCst) {
            return Err("Pairing cancelled.".into());
        }
        if let (true, Some(token)) = (answer["status"] == "paired", answer["token"].as_str()) {
            config::update(|c| {
                c.site.clone_from(&site.address);
                c.token = Some(token.to_owned());
                c.sc_handle = answer["sc_handle"].as_str().map(str::to_owned);
            })
            .map_err(|e| format!("Paired, but could not save the settings file: {e}"))?;
            return Ok(answer["handle"].as_str().unwrap_or("?").to_owned());
        }
        if matches!(status, StatusCode::GONE | StatusCode::NOT_FOUND) {
            return Err("The code expired or was already used. Start pairing again.".into());
        }
    }
    Err("Timed out waiting for the code to be entered.".into())
}
