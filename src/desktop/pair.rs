//! Pairing in the background: asks for a code and waits until the member typed it on CML.tools.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use tokio::runtime::Handle;

use super::{changed, shared};
use crate::site::Site;
use crate::{config, pairing};

/// How far pairing is.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Pairing {
    #[default]
    Idle,
    Starting,
    Code {
        spaced: String,
        url: String,
    },
    Paired(String),
    Failed(String),
}

/// The page where the code goes, as the button shows it: `cml.tools/pair`.
pub fn short_page() -> String {
    let site = config::load().site;
    let host = site.trim_start_matches("https://").trim_start_matches("http://").trim_end_matches('/');
    format!("{host}/pair")
}

/// `Shared::pairing` shows how far it is. Set the result to true to stop.
pub fn start(runtime: &Handle) -> Arc<AtomicBool> {
    let stop = Arc::new(AtomicBool::new(false));
    shared().pairing = Pairing::Starting;
    let stopped = stop.clone();
    runtime.spawn(async move {
        let report = |now: Pairing| {
            if !stopped.load(Ordering::SeqCst) {
                shared().pairing = now;
                changed();
            }
        };
        let site = Site::new(&config::load());
        let code = match pairing::start(&site).await {
            Ok(code) => code,
            Err(e) => return report(Pairing::Failed(e)),
        };
        report(Pairing::Code { spaced: code.spaced(), url: code.url.clone() });
        match pairing::wait(&site, &code, &stopped).await {
            Ok(name) => report(Pairing::Paired(name)),
            Err(e) => report(Pairing::Failed(e)),
        }
    });
    stop
}
