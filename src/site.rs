//! Everything the app asks from, or sends to, the CML.tools site it is paired with, apart from updates (see update.rs).

use std::collections::HashSet;
use std::fmt;
use std::time::Duration;

use reqwest::{RequestBuilder, Response, StatusCode};
use serde_json::{json, Value};

use crate::config::Config;
use crate::gamelog::Blueprint;
use crate::settings::Settings;
use crate::VERSION;

/// Most blueprint names in one request.
const BLUEPRINT_BATCH: usize = 500;

#[derive(Debug, PartialEq)]
pub enum SiteError {
    /// The site doesn't know this PC's token (any more), or there is none.
    NotPaired,
    Other(String),
}

impl fmt::Display for SiteError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            SiteError::NotPaired => f.write_str("this PC is not paired any more. Pair it again"),
            SiteError::Other(text) => f.write_str(text),
        }
    }
}

impl From<reqwest::Error> for SiteError {
    fn from(e: reqwest::Error) -> Self {
        SiteError::Other(e.to_string())
    }
}

/// How many blueprints were new to the member's list, and how many were already on it.
#[derive(Debug, Default, PartialEq)]
pub struct Added {
    pub new: u64,
    pub already: u64,
}

/// The HTTP client for every request the app makes to a site.
pub fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .user_agent(format!("CML-Companion/{VERSION}"))
        // Never follow a redirect: what the app sends goes to the site it is paired with, or nowhere.
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("the TLS settings are fixed at build time")
}

pub struct Site {
    client: reqwest::Client,
    /// Address without a slash at the end, e.g. `https://cml.tools`.
    pub address: String,
    token: Option<String>,
}

impl Site {
    pub fn new(config: &Config) -> Self {
        Site {
            client: http_client(),
            address: config.site.trim_end_matches('/').to_owned(),
            token: config.token.clone(),
        }
    }

    fn url(&self, endpoint: &str) -> String {
        format!("{}/api/companion/{endpoint}", self.address)
    }

    /// Adds this PC's token and the app version, and sends the request.
    async fn send(&self, request: RequestBuilder) -> Result<Response, SiteError> {
        let token = self.token.as_deref().ok_or(SiteError::NotPaired)?;
        let request = request.bearer_auth(token).header("x-cml-companion-version", VERSION);
        Ok(request.send().await?)
    }

    /// Like `send`, for requests where only a 200 answer is of use.
    async fn send_for_json(&self, request: RequestBuilder) -> Result<Value, SiteError> {
        let answer = self.send(request).await?;
        match answer.status() {
            StatusCode::OK => Ok(answer.json().await?),
            StatusCode::UNAUTHORIZED => Err(SiteError::NotPaired),
            status => Err(SiteError::Other(format!("the site answered {status}"))),
        }
    }

    /// Asks for a pairing code. No token yet, so this and `poll_pairing` are the only requests without one.
    pub async fn start_pairing(&self, device_name: &str) -> reqwest::Result<Value> {
        let body = json!({ "device_name": device_name, "app_version": VERSION });
        Ok(self.client.post(self.url("pair/start")).json(&body).send().await?.json().await.unwrap_or_default())
    }

    /// Asks whether the member has typed the code on the site. Gives the HTTP status and the answer.
    pub async fn poll_pairing(&self, code: &str, secret: &str) -> reqwest::Result<(StatusCode, Value)> {
        let body = json!({ "code": code, "poll_secret": secret });
        let answer = self.client.post(self.url("pair/poll")).json(&body).send().await?;
        Ok((answer.status(), answer.json().await.unwrap_or_default()))
    }

    pub async fn settings(&self) -> Result<Settings, SiteError> {
        let answer = self.send_for_json(self.client.get(self.url("config"))).await?;
        Ok(Settings::from_json(&answer))
    }

    /// Asks for a key to read the org's op, ships and people for the Edge screen on this PC. `Ok(Err(..))` is a reason of
    /// the site's not to give one.
    pub async fn side_key(&self) -> Result<Result<String, String>, SiteError> {
        let answer = self.send(self.client.post(self.url("side")).json(&json!({}))).await?;
        let status = answer.status();
        let body: Value = answer.json().await.unwrap_or_default();
        match (body["key"].as_str(), body["error"].as_str()) {
            // It becomes a part of a header, so nothing else than a key will do.
            (Some(key), _) if key.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-')) => {
                Ok(Ok(key.to_owned()))
            }
            _ if status == StatusCode::UNAUTHORIZED => Err(SiteError::NotPaired),
            (_, Some(reason)) => Ok(Err(reason.to_owned())),
            _ => Err(SiteError::Other(format!("the site answered {status}"))),
        }
    }

    /// The org's op, ships and people, for whoever has this key. This PC's own token doesn't go along.
    pub async fn org_news(&self, key: &str) -> Result<(StatusCode, Value), SiteError> {
        self.send_with_side_key(self.client.get(self.side_url()), key).await
    }

    /// "I'm on it" for a call for help, or taking that back. `body` is made in edge/org.rs.
    pub async fn answer_call(&self, key: &str, body: &Value) -> Result<(StatusCode, Value), SiteError> {
        self.send_with_side_key(self.client.post(self.side_url()).json(body), key).await
    }

    fn side_url(&self) -> String {
        format!("{}/api/side", self.address)
    }

    async fn send_with_side_key(&self, request: RequestBuilder, key: &str) -> Result<(StatusCode, Value), SiteError> {
        let answer = request.header("authorization", format!("Side {key}")).send().await?;
        Ok((answer.status(), answer.json().await?))
    }

    /// "Send my spot" and danger reports, and the end of each: one request for one tap. `endpoint` is `spot` or `danger`, and
    /// `body` is made in edge/org.rs.
    pub async fn send_tap(&self, endpoint: &str, body: &Value) -> Result<(StatusCode, Value), SiteError> {
        let answer = self.send(self.client.post(self.url(endpoint)).json(body)).await?;
        Ok((answer.status(), answer.json().await.unwrap_or_default()))
    }

    /// Sends telemetry. This is the only function that does. Gives the HTTP status and the answer.
    pub async fn send_telemetry(&self, body: &Value) -> Result<(StatusCode, Value), SiteError> {
        let answer = self.send(self.client.post(self.url("ingest")).json(body)).await?;
        Ok((answer.status(), answer.json().await.unwrap_or_default()))
    }

    /// The names of all known blueprints, in lower case. None when the member has blueprint import off.
    pub async fn blueprint_catalog(&self) -> Result<Option<HashSet<String>>, SiteError> {
        let answer = self.send_for_json(self.client.get(self.url("blueprints"))).await?;
        if answer["import_blueprints"] != true {
            return Ok(None);
        }
        let names = answer["names"].as_array().map(Vec::as_slice).unwrap_or_default();
        Ok(Some(names.iter().filter_map(Value::as_str).map(str::to_lowercase).collect()))
    }

    /// Adds blueprints to the member's list on the site.
    pub async fn add_blueprints(&self, found: &[Blueprint]) -> Result<Added, SiteError> {
        let mut total = Added::default();
        for batch in found.chunks(BLUEPRINT_BATCH) {
            let items: Vec<Value> = batch.iter().map(|b| json!({ "name": b.name, "en": b.english })).collect();
            let request = self.client.post(self.url("blueprints")).json(&json!({ "items": items }));
            let answer = self.send_for_json(request).await?;
            total.new += answer["added"].as_u64().unwrap_or(0);
            total.already += answer["already"].as_u64().unwrap_or(0);
        }
        Ok(total)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_site::TestSite;

    /// Neither the token nor the data can be sent on to another address by a redirect.
    #[tokio::test]
    async fn redirects_are_not_followed() {
        let elsewhere = TestSite::start(json!({})).await;
        let site = TestSite::redirecting_to(&elsewhere.address).await;
        let config = Config { site: site.address.clone(), token: Some("t".into()), ..Default::default() };
        let (status, _) = Site::new(&config).send_telemetry(&json!({ "events": [] })).await.unwrap();
        assert_eq!(status, StatusCode::TEMPORARY_REDIRECT);
        assert_eq!(site.requests().len(), 1);
        assert!(elsewhere.requests().is_empty());
    }

    #[tokio::test]
    async fn nothing_is_asked_without_a_token() {
        let site = TestSite::start(json!({})).await;
        let config = Config { site: site.address.clone(), ..Default::default() };
        assert_eq!(Site::new(&config).settings().await, Err(SiteError::NotPaired));
        assert!(site.requests().is_empty());
    }
}
