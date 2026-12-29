//! The game's telemetry frame as JSON, without what the member keeps on their PC.
//!
//! The app sends the whole frame, so that CML.tools can use a field without members needing a new app. The JSON is made
//! from CIG's own schema (telemetry.desc, which build.rs makes from the pinned SDK). Fields that aren't in that schema
//! are not sent. `docs/telemetry-fields.txt` lists every field and when it is sent; a test keeps it true.
//!
//! The member's own Edge screen gets the frame from here too, whole. It leaves this PC closed with the key of that screen, so
//! CML.tools can't read it (edge/seal.rs).

use std::sync::OnceLock;

use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage, MessageDescriptor, SerializeOptions};
use sc_telemetry_proto::v1::TelemetryStreamResponse;
use serde_json::Value;

/// What the member allows besides ship data. Each is off until they turn it on.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Privacy {
    pub location: bool,
    pub vitals: bool,
    pub crime_stat: bool,
}

/// Never sent, whatever the settings are. The events of a frame are sent in their own form (see tracker.rs).
const NEVER: &[&str] = &["actor.state.uec_balance", "force_feedback", "events"];
/// Only sent with CrimeStat sharing on.
const CRIME_STAT: &[&str] = &["actor.state.crime_stat"];
/// Only sent with health sharing on.
const VITALS: &[&str] = &["actor.vitals", "actor.environment"];
/// Only sent with location sharing on.
const LOCATION: &[&str] = &[
    "actor.state.location",
    "actor.state.tracked_contract",
    "vehicle.state.quantum_travel.destination",
    "vehicle.state.flight.instruments.altitude",
    "vehicle.state.flight.instruments.radar_altitude",
    "game.debug.shard_id",
    "game.debug.shard_name",
];

/// Not for the Edge screen: how a joystick shakes says nothing, and the events go to the page by themselves.
const NOT_ON_SCREEN: &[&str] = &["force_feedback", "events"];

/// Largest frame that is sent, in bytes of JSON. A bigger one is left out; the site keeps the last one it got.
const MAX_BYTES: usize = 48 * 1024;

/// The schema of a frame.
fn schema() -> MessageDescriptor {
    static SCHEMA: OnceLock<MessageDescriptor> = OnceLock::new();
    let load = || {
        let bytes: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/telemetry.desc"));
        let pool = DescriptorPool::decode(bytes).expect("build.rs made this file");
        pool.get_message_by_name("sc.game.telemetry.v1.TelemetryStreamResponse").expect("the SDK version is pinned")
    };
    SCHEMA.get_or_init(load).clone()
}

/// The frame for CML.tools, without what the member keeps on their PC.
pub fn frame_json(frame: &TelemetryStreamResponse, privacy: Privacy) -> Option<Value> {
    let mut json = as_json(frame)?;
    remove_private(&mut json, privacy);
    (json.to_string().len() <= MAX_BYTES).then_some(json)
}

/// The frame for the member's own Edge screen (edge/mod.rs), with everything that can be shown. Only edge/relay.rs may send
/// this, closed.
pub fn whole_frame(frame: &TelemetryStreamResponse) -> Option<Value> {
    let mut json = as_json(frame)?;
    for path in NOT_ON_SCREEN {
        remove(&mut json, path);
    }
    Some(json)
}

/// CIG's field names, and their values. Fields with an empty value are left out.
fn as_json(frame: &TelemetryStreamResponse) -> Option<Value> {
    let message = DynamicMessage::decode(schema(), frame.encode_to_vec().as_slice()).ok()?;
    let options =
        SerializeOptions::new().use_proto_field_name(true).skip_default_fields(true).stringify_64_bit_integers(false);
    let mut text = Vec::new();
    message.serialize_with_options(&mut serde_json::Serializer::new(&mut text), &options).ok()?;
    serde_json::from_slice(&text).ok()
}

fn remove_private(frame: &mut Value, allowed: Privacy) {
    let vitals = if allowed.vitals { &[] } else { VITALS };
    let location = if allowed.location { &[] } else { LOCATION };
    let crime_stat = if allowed.crime_stat { &[] } else { CRIME_STAT };
    for path in [NEVER, vitals, location, crime_stat].concat() {
        remove(frame, path);
    }
}

fn remove(frame: &mut Value, path: &str) {
    let mut names: Vec<&str> = path.split('.').collect();
    let Some(field) = names.pop() else { return };
    let parent = names.into_iter().try_fold(frame, |value, name| value.get_mut(name));
    if let Some(fields) = parent.and_then(Value::as_object_mut) {
        fields.remove(field);
    }
}

#[cfg(test)]
mod tests {
    use prost_reflect::Kind;

    use super::*;

    /// Every field of the schema as a dotted path, such as `vehicle.state.name`.
    fn field_paths(message: &MessageDescriptor, prefix: &str, out: &mut Vec<String>) {
        for field in message.fields() {
            let path = format!("{prefix}{}", field.name());
            match field.kind() {
                Kind::Message(inner) => field_paths(&inner, &format!("{path}."), out),
                _ => out.push(path),
            }
        }
    }

    fn rule_for(path: &str) -> &'static str {
        let listed = |rules: &[&str]| rules.iter().any(|r| path == *r || path.starts_with(&format!("{r}.")));
        if listed(NEVER) {
            "never"
        } else if listed(VITALS) {
            "health"
        } else if listed(LOCATION) {
            "location"
        } else if listed(CRIME_STAT) {
            "crimestat"
        } else {
            "sharing"
        }
    }

    fn all_paths() -> Vec<String> {
        let mut paths = Vec::new();
        field_paths(&schema(), "", &mut paths);
        paths
    }

    #[test]
    fn every_rule_names_a_real_field() {
        let paths = all_paths();
        for rule in [NEVER, VITALS, LOCATION, CRIME_STAT, NOT_ON_SCREEN].concat() {
            assert!(
                paths.iter().any(|p| p == rule || p.starts_with(&format!("{rule}."))),
                "{rule} isn't in the schema"
            );
        }
    }

    /// If this fails, the list is out of date. Read what changed, then run the test again with UPDATE_FIELD_LIST=1.
    #[test]
    fn the_field_list_is_complete() {
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/docs/telemetry-fields.txt");
        let list: String = all_paths().iter().map(|path| format!("{:<9} {path}\n", rule_for(path))).collect();
        if std::env::var_os("UPDATE_FIELD_LIST").is_some() {
            let old = std::fs::read_to_string(file).unwrap();
            let intro: String = old.lines().take_while(|l| l.starts_with('#')).map(|l| format!("{l}\n")).collect();
            std::fs::write(file, intro + &list).unwrap();
        }
        let documented = include_str!("../docs/telemetry-fields.txt");
        let documented: String = documented.lines().filter(|l| !l.starts_with('#')).map(|l| format!("{l}\n")).collect();
        assert_eq!(documented, list);
    }

    /// Fills in every field of the schema, and checks that exactly the private ones are taken out.
    #[test]
    fn private_fields_are_removed_from_a_full_frame() {
        let full = || {
            let mut frame = Value::Null;
            for path in all_paths() {
                let mut place = &mut frame;
                for name in path.split('.') {
                    place = &mut place[name];
                }
                *place = Value::from(1);
            }
            frame
        };
        for choice in 0..8 {
            let [vitals, location, crime_stat] = [1, 2, 4].map(|bit| choice & bit != 0);
            let mut frame = full();
            remove_private(&mut frame, Privacy { location, vitals, crime_stat });
            for path in all_paths() {
                let kept = frame.pointer(&format!("/{}", path.replace('.', "/"))).is_some();
                let allowed = match rule_for(&path) {
                    "never" => false,
                    "health" => vitals,
                    "location" => location,
                    "crimestat" => crime_stat,
                    _ => true,
                };
                assert_eq!(
                    kept, allowed,
                    "{path} with vitals {vitals}, location {location} and CrimeStat {crime_stat}"
                );
            }
        }
    }
}
