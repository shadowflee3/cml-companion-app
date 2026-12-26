//! Small things that the app asks of the desktop: to show a message, and to open a page in the member's browser.

use std::collections::HashMap;
use std::process::{Command, Stdio};

use zbus::Variant;

use crate::address;
use crate::desktop::APP_NAME;

/// Whether there is a desktop at all, and not only a terminal, for example over SSH.
pub fn is_there() -> bool {
    ["WAYLAND_DISPLAY", "DISPLAY"].iter().any(|name| std::env::var_os(name).is_some_and(|value| !value.is_empty()))
}

/// Shows a message, as every desktop does (https://specifications.freedesktop.org/notification-spec/). If it can't, the
/// message is still in the app's window.
pub fn notify(title: String, text: String) {
    tokio::spawn(async move {
        let show = async {
            let bus = zbus::Connection::session().await?;
            let hints = HashMap::from([("desktop-entry", Variant::from("cml-companion"))]);
            // It replaces no older message, has no buttons, and stays for as long as the desktop usually shows one.
            let message = (APP_NAME, 0u32, "cml-companion", title, escaped(&text), [""; 0], hints, -1i32);
            let service = "org.freedesktop.Notifications";
            bus.call_method(Some(service), "/org/freedesktop/Notifications", Some(service), "Notify", &message).await?;
            zbus::Result::Ok(())
        };
        let _ = show.await;
    });
}

/// Desktops read some markup in the text of a message.
fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Opens a web page in the member's browser. Anything but an allowed address is ignored. `token` comes with a click and
/// lets the browser come to the front. False when there is no way to open pages.
pub fn open_page(url: &str, token: Option<String>) -> bool {
    if !address::site_allowed(url) {
        return true;
    }
    let mut opener = Command::new("xdg-open");
    opener.arg(url).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    if let Some(token) = token {
        opener.env("XDG_ACTIVATION_TOKEN", token);
    }
    let Ok(mut child) = opener.spawn() else {
        return false;
    };
    // Some desktops keep it running as long as the browser. This thread only waits for its end.
    std::thread::spawn(move || child.wait());
    true
}
