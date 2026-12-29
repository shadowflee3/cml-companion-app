//! Answers what the page asks for a tap of the member's, and gives it the org's news.

use std::sync::Arc;

use serde_json::{json, Value};

use super::org::Org;
use super::Stage;
use crate::chat::{Chat, Spot};
use crate::config::Config;

pub struct Desk {
    stage: Arc<Stage>,
    org: Org,
    chat: Chat,
}

impl Desk {
    pub fn new(stage: Arc<Stage>, config: &Config) -> Self {
        Desk { stage, org: Org::new(config), chat: Chat::default() }
    }

    /// `body` is null when the page only wants to know something.
    pub async fn answer(&self, path: &str, body: &Value) -> Value {
        match path {
            "/org" if body.is_null() => self.org.news(self.stage.here()).await,
            "/org" => self.org.answer_call(body).await,
            "/press" => {
                let action = body["action"].as_str().unwrap_or_default();
                let hold = body["hold"].as_u64().and_then(|ms| u32::try_from(ms).ok());
                json!({ "status": self.stage.press(action, hold).await })
            }
            "/spot" => self.answer_spot(body).await,
            "/danger" => self.answer_danger(body).await,
            _ => json!({ "status": "not_allowed" }),
        }
    }

    /// The exact position of the member: `text` is the game's answer that they pasted, and without it the app asks the
    /// game. The error is a word that the page has a text for (spot.js).
    async fn spot(&self, text: Option<&str>) -> Result<Spot, &'static str> {
        if let Some(text) = text {
            return Spot::read(text).ok_or("not_a_spot");
        }
        match self.stage.chat_problem() {
            Some(problem) => Err(problem),
            None => self.chat.ask().await,
        }
    }

    /// "Check where I am" gives the position to the page only. "Send my spot" sends it to CML.tools.
    async fn answer_spot(&self, ask: &Value) -> Value {
        if ask["what"] == "end" {
            return json!({ "status": self.org.end_spot().await });
        }
        let spot = match self.spot(ask["text"].as_str()).await {
            Ok(spot) => spot,
            Err(problem) => return json!({ "status": problem }),
        };
        match ask["what"].as_str() {
            Some("check") => json!({ "status": "ok", "x": spot.x, "y": spot.y, "z": spot.z }),
            Some("send") => {
                let here = self.stage.here().unwrap_or_default();
                json!({ "status": self.org.send_spot(spot, &here).await })
            }
            _ => json!({ "status": "not_allowed" }),
        }
    }

    async fn answer_danger(&self, ask: &Value) -> Value {
        let status = if ask["end"].is_string() {
            self.org.end_danger(&ask["end"]).await
        } else {
            self.org.report_danger(&ask["kind"], &self.stage.here().unwrap_or_default()).await
        };
        json!({ "status": status })
    }
}
