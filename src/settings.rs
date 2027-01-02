//! What the member allows, as set on their CML.tools profile.

use std::time::Duration;

use serde_json::Value;

use crate::privacy::Privacy;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum ShareMode {
    /// Whenever the member is in game.
    Always,
    /// Only while an op is live.
    DuringOps,
    /// Something this version doesn't know. No telemetry is sent.
    #[default]
    Unknown,
}

/// A danger that another member reported, such as pirates.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Danger {
    pub id: String,
    pub what: String,
    pub place: String,
    pub to: String,
    pub by: String,
    /// The game server that it is on, as `Here::server_key` says it.
    pub server: String,
}

impl Danger {
    fn from_json(v: &Value) -> Self {
        let text = |key: &str| v[key].as_str().unwrap_or_default().to_owned();
        Danger {
            id: text("id"),
            what: text("what"),
            place: text("place"),
            to: text("to"),
            by: text("by"),
            server: text("server"),
        }
    }

    /// One line for a message: `Yela, on the way to Port Tressler. Tarn reported it.`
    pub fn about(&self) -> String {
        let to = if self.to.is_empty() { String::new() } else { format!("on the way to {}", self.to) };
        let parts: Vec<_> = [self.place.as_str(), &to].into_iter().filter(|part| !part.is_empty()).collect();
        let end = if parts.is_empty() { "" } else { ". " };
        format!("{}{end}{} reported it.", parts.join(", "), self.by)
    }
}

/// For op leads only: somebody from their blacklist, or from an organization on it, is in the party of an op.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Warning {
    pub id: String,
    pub title: String,
    pub text: String,
}

impl Warning {
    fn from_json(v: &Value) -> Self {
        let text = |key: &str| v[key].as_str().unwrap_or_default().to_owned();
        Warning { id: text("id"), title: text("title"), text: text("text") }
    }
}

/// The member's settings from `/api/companion/config`. Anything missing or odd in the answer counts as "not allowed".
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settings {
    /// The switch for the whole site.
    pub uploads_enabled: bool,
    pub sharing: bool,
    pub share_mode: ShareMode,
    pub share_location: bool,
    pub share_vitals: bool,
    pub share_crime_stat: bool,
    pub import_blueprints: bool,
    pub import_kills: bool,
    /// An op is on, or about to start, and the member lets the app check their party for the leads' list (party.rs).
    pub check_party: bool,
    /// What the leads should know now. Empty for everybody else.
    pub warnings: Vec<Warning>,
    /// The name of the op that is live now, if there is one.
    pub live_op: Option<String>,
    /// What other members reported in the last hour, on any game server.
    pub dangers: Vec<Danger>,
    /// How often to upload.
    pub interval: Duration,
}

impl Settings {
    pub fn from_json(v: &Value) -> Self {
        let on = |key: &str| v[key] == true;
        Settings {
            uploads_enabled: on("uploads_enabled"),
            sharing: on("sharing"),
            share_mode: match v["share_mode"].as_str() {
                Some("always") => ShareMode::Always,
                Some("ops") => ShareMode::DuringOps,
                _ => ShareMode::Unknown,
            },
            share_location: on("share_location"),
            share_vitals: on("share_vitals"),
            share_crime_stat: on("share_crime_stat"),
            import_blueprints: on("import_blueprints"),
            import_kills: on("import_kills"),
            check_party: on("check_party"),
            warnings: v["warnings"].as_array().into_iter().flatten().map(Warning::from_json).collect(),
            live_op: v["live_op"]
                .as_object()
                .map(|op| op.get("name").and_then(Value::as_str).unwrap_or("unnamed").to_owned()),
            dangers: v["dangers"].as_array().into_iter().flatten().map(Danger::from_json).collect(),
            interval: Duration::from_secs(v["upload_interval_s"].as_u64().unwrap_or(60).clamp(5, 300)),
        }
    }

    /// Whether telemetry may be sent right now: uploads are on for the site, the member's sharing is on, and an op is
    /// live if they chose "only during ops". The site checks the same things again.
    pub fn may_send(&self) -> bool {
        let now = match self.share_mode {
            ShareMode::Always => true,
            ShareMode::DuringOps => self.live_op.is_some(),
            ShareMode::Unknown => false,
        };
        self.uploads_enabled && self.sharing && now
    }

    pub fn privacy(&self) -> Privacy {
        Privacy { location: self.share_location, vitals: self.share_vitals, crime_stat: self.share_crime_stat }
    }

    /// One line that tells the member what is being sent.
    pub fn summary(&self) -> &'static str {
        if !self.uploads_enabled {
            return "Uploads are switched off on the CML.tools server. No telemetry is sent until an admin turns them on.";
        }
        if !self.sharing {
            return "Sharing is off on your CML.tools profile. No telemetry is sent.";
        }
        match (self.share_mode, &self.live_op) {
            (ShareMode::Always, _) => "Sharing whenever you are in game.",
            (ShareMode::DuringOps, Some(_)) => "Sharing during live ops only. An op is live now.",
            (ShareMode::DuringOps, None) => "Sharing during live ops only. No op is live, so no telemetry is sent.",
            (ShareMode::Unknown, _) => {
                "CML.tools sent a sharing setting this version doesn't know. No telemetry is sent."
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn settings(change: impl FnOnce(&mut Value)) -> Settings {
        let mut v = json!({ "uploads_enabled": true, "sharing": true, "share_mode": "always", "live_op": null });
        change(&mut v);
        Settings::from_json(&v)
    }

    #[test]
    fn nothing_may_be_sent_unless_the_settings_say_so() {
        assert!(settings(|_| {}).may_send());
        assert!(!Settings::from_json(&Value::Null).may_send());
        assert!(!Settings::from_json(&json!({ "error": "busy" })).may_send());
        assert!(!settings(|v| v["uploads_enabled"] = json!(false)).may_send());
        assert!(!settings(|v| v["uploads_enabled"] = json!("yes")).may_send());
        assert!(!settings(|v| v["sharing"] = json!(false)).may_send());
        assert!(!settings(|v| v["share_mode"] = Value::Null).may_send());
        assert!(!settings(|v| v["share_mode"] = json!("sometimes")).may_send());
    }

    #[test]
    fn ops_only_needs_a_live_op() {
        assert!(!settings(|v| v["share_mode"] = json!("ops")).may_send());
        let live = settings(|v| {
            v["share_mode"] = json!("ops");
            v["live_op"] = json!({ "id": "1", "name": "Op" });
        });
        assert!(live.may_send());
        assert_eq!(live.live_op.as_deref(), Some("Op"));
    }

    #[test]
    fn the_summary_never_claims_sharing_when_nothing_is_sent() {
        for (mode, op) in
            [("always", Value::Null), ("ops", Value::Null), ("ops", json!({ "name": "Op" })), ("?", Value::Null)]
        {
            for sharing in [true, false] {
                let s = settings(|v| {
                    v["share_mode"] = json!(mode);
                    v["live_op"] = op.clone();
                    v["sharing"] = json!(sharing);
                });
                assert_eq!(s.may_send(), !s.summary().to_lowercase().contains("no telemetry is sent"), "{s:?}");
            }
        }
    }

    #[test]
    fn the_upload_interval_stays_within_limits() {
        let seconds = |v: Value| settings(|s| s["upload_interval_s"] = v).interval.as_secs();
        assert_eq!(seconds(json!(10)), 10);
        assert_eq!(seconds(json!(1)), 5);
        assert_eq!(seconds(json!(9999)), 300);
        assert_eq!(seconds(Value::Null), 60);
    }
}
