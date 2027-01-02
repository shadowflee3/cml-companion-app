//! The part of the Edge screen that needs CML.tools: the org's op, ships and people. The app asks the site, and the page
//! shows the answer. Four things go to the site this way, each for one tap of the member's: "I'm on it" for a call for
//! help, a danger report, "Send my spot", and that one of these is over.

use reqwest::StatusCode;
use serde_json::{json, Value};
use tokio::sync::Mutex;

use crate::chat::Spot;
use crate::config::Config;
use crate::here::Here;
use crate::site::{Site, SiteError};

/// Asks with a view key that the site makes for this PC. The key only shows what the member may see on the site; it can't
/// upload or change anything of theirs. It is kept in memory, and is new after each start of the app.
pub struct Org {
    site: Site,
    key: Mutex<Option<String>>,
}

/// Why there is nothing to show.
#[derive(Clone, Copy)]
enum Problem {
    /// This can be over at the next try, so the page may keep what it has for a while.
    Passing(&'static str),
    Lasting(&'static str),
}

const UNREACHABLE: Problem = Problem::Passing("Can't reach cml.tools. The rest works without it.");

impl From<SiteError> for Problem {
    fn from(error: SiteError) -> Self {
        match error {
            SiteError::NotPaired => Problem::Lasting("This PC isn't paired with cml.tools any more."),
            SiteError::Other(_) => UNREACHABLE,
        }
    }
}

fn refusal(reason: &str) -> Problem {
    match reason {
        "off" => Problem::Lasting("You turned the org's part of this screen off on My profile, on cml.tools."),
        "not-allowed" => Problem::Lasting("Your Discord role can't see the org's op, ships and people."),
        _ => UNREACHABLE,
    }
}

impl Org {
    pub fn new(config: &Config) -> Self {
        Org { site: Site::new(config), key: Mutex::default() }
    }

    /// What is going on in the org, or `message` with the reason why there is nothing.
    pub async fn news(&self, here: Option<Here>) -> Value {
        match self.ask(None).await {
            Ok(mut news) => {
                // The member's own last upload. The page has newer readings from the app itself.
                if let Some(news) = news.as_object_mut() {
                    news.remove("mine");
                }
                compare_servers(&mut news, here.and_then(|here| here.server_key()).as_deref());
                news
            }
            Err(Problem::Passing(message)) => json!({ "message": message, "is_passing": true }),
            Err(Problem::Lasting(message)) => json!({ "message": message }),
        }
    }

    /// Answers a call for help, or takes that back. Only these three fields go to the site, whatever else the page sent.
    pub async fn answer_call(&self, call: &Value) -> Value {
        let body = json!({ "action": call["action"], "pids": call["pids"], "kind": call["kind"] });
        json!({ "ok": self.ask(Some(&body)).await.is_ok() })
    }

    /// Sends the member's exact position, for a rescue. Gives a word that the page has a text for (spot.js).
    pub async fn send_spot(&self, spot: Spot, here: &Here) -> &'static str {
        let Here { place, ship, server, .. } = here;
        let Spot { x, y, z } = spot;
        let body = json!({ "action": "send", "x": x, "y": y, "z": z, "place": place, "ship": ship, "server": server });
        self.send_tap("spot", &body).await
    }

    /// The member is fine again: the site deletes the position.
    pub async fn end_spot(&self) -> &'static str {
        self.send_tap("spot", &json!({ "action": "end" })).await
    }

    /// Warns the members on the same game server. `kind` is one of the four that the page has buttons for.
    pub async fn report_danger(&self, kind: &Value, here: &Here) -> &'static str {
        let Here { place, to, server: Some(server), server_name, .. } = here else {
            return "no_server";
        };
        let body = json!({
            "action": "report", "kind": kind, "place": place, "to": to, "server": server, "server_name": server_name,
        });
        self.send_tap("danger", &body).await
    }

    pub async fn end_danger(&self, id: &Value) -> &'static str {
        self.send_tap("danger", &json!({ "action": "end", "id": id })).await
    }

    async fn send_tap(&self, endpoint: &str, body: &Value) -> &'static str {
        match self.site.send_tap(endpoint, body).await {
            Ok((StatusCode::OK, _)) => "ok",
            Ok((StatusCode::CONFLICT, _)) => "too_many",
            Ok((StatusCode::NOT_FOUND, _)) => "site_too_old",
            Ok((StatusCode::SERVICE_UNAVAILABLE, answer)) if answer["error"] == "uploads_disabled" => "uploads_off",
            Ok((StatusCode::UNAUTHORIZED, _)) | Err(SiteError::NotPaired) => "not_paired",
            Ok((StatusCode::FORBIDDEN, _)) => "not_allowed",
            _ => "no_site",
        }
    }

    /// Asks the site. If it doesn't take the key any more, asks once more with a new one.
    async fn ask(&self, call: Option<&Value>) -> Result<Value, Problem> {
        let key = self.key(None).await?;
        let (mut status, mut answer) = self.ask_with(&key, call).await?;
        if status == StatusCode::UNAUTHORIZED {
            let fresh = self.key(Some(&key)).await?;
            (status, answer) = self.ask_with(&fresh, call).await?;
        }
        if status == StatusCode::OK && answer["ok"] == true {
            Ok(answer)
        } else {
            Err(refusal(answer["error"].as_str().unwrap_or_default()))
        }
    }

    async fn ask_with(&self, key: &str, call: Option<&Value>) -> Result<(StatusCode, Value), SiteError> {
        match call {
            Some(body) => self.site.answer_call(key, body).await,
            None => self.site.org_news(key).await,
        }
    }

    /// The view key. `refused` is one that the site didn't take. If that is still the one kept here, a new one is made.
    /// If not, another request has already asked.
    async fn key(&self, refused: Option<&str>) -> Result<String, Problem> {
        let mut kept = self.key.lock().await;
        if let Some(key) = kept.as_ref().filter(|key| refused != Some(key.as_str())) {
            return Ok(key.clone());
        }
        *kept = None;
        let fresh = self.site.side_key().await?.map_err(|reason| refusal(&reason))?;
        Ok(kept.insert(fresh).clone())
    }
}

/// Says for each danger and each spot whether it is on the member's own game server: `here`. Without `own`, the site's
/// answer for a danger stays, because it may know the server from an upload.
fn compare_servers(news: &mut Value, own: Option<&str>) {
    let Some(own) = own else { return };
    let compare = |place: &mut Value| {
        let server = place["server"].as_str().map(|server| server == own);
        if let (Some(is_here), Some(place)) = (server, place.as_object_mut()) {
            place.insert("here".into(), is_here.into());
        }
    };
    if let Some(dangers) = news.get_mut("dangers").and_then(Value::as_array_mut) {
        dangers.iter_mut().for_each(compare);
    }
    if let Some(calls) = news.get_mut("help").and_then(Value::as_array_mut) {
        calls.iter_mut().filter_map(|call| call.get_mut("spot")).for_each(compare);
    }
}
