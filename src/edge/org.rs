//! The part of the Edge screen that needs CML.tools: the org's op, ships and people. The app asks the site, and the page
//! shows the answer. The only thing that goes to the site this way is "I'm on it" for a call for help.

use reqwest::StatusCode;
use serde_json::{json, Value};
use tokio::sync::Mutex;

use crate::config::Config;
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
    pub async fn news(&self) -> Value {
        match self.ask(None).await {
            Ok(mut news) => {
                // The member's own last upload. The page has newer readings from the app itself.
                if let Some(news) = news.as_object_mut() {
                    news.remove("mine");
                }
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
