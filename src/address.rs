//! Which addresses the app may talk to. Every check reads the host from the parsed address, so
//! `http://localhost.example.com` doesn't pass as this PC.

use reqwest::Url;

/// True when the address points at this PC itself.
fn is_this_pc(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https")
        && url.username().is_empty()
        && matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))
}

/// The site must use https. The one exception is a test site on this PC.
pub fn site_allowed(site: &str) -> bool {
    Url::parse(site).is_ok_and(|url| {
        let https = url.scheme() == "https" && url.host_str().is_some() && url.username().is_empty();
        https || is_this_pc(&url)
    })
}

/// The game passphrase may only go to the game on this PC. `address` is a host and port, with or without a scheme.
pub fn game_allowed(address: &str) -> bool {
    let url = if address.contains("://") { address.to_owned() } else { format!("http://{address}") };
    Url::parse(&url).is_ok_and(|url| is_this_pc(&url))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_sites_or_this_pc() {
        for good in ["https://cml.tools", "http://127.0.0.1:3100"] {
            assert!(site_allowed(good), "{good}");
        }
        for bad in [
            "http://cml.tools",
            "http://localhost.example.com",
            "http://127.0.0.1.example.com",
            "http://127.0.0.1@example.com",
            "https://cml.tools@example.com",
            "ftp://127.0.0.1",
            "cml.tools",
            "",
        ] {
            assert!(!site_allowed(bad), "{bad}");
        }
    }

    #[test]
    fn the_passphrase_only_goes_to_this_pc() {
        for good in ["127.0.0.1:2942", "localhost:2942", "http://127.0.0.1:2942", "[::1]:2942"] {
            assert!(game_allowed(good), "{good}");
        }
        for bad in [
            "192.0.2.5:2942",
            "example.com:2942",
            "http://localhost.example.com:2942",
            "127.0.0.1@example.com:2942",
            "ftp://127.0.0.1",
            "",
        ] {
            assert!(!game_allowed(bad), "{bad}");
        }
    }
}
