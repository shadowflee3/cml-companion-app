//! The whole game telemetry frame as JSON (added in 0.5.0), so CML.tools can use any field CIG's SDK
//! has without members needing a new app. It is built from CIG's own .proto schema (telemetry.desc, which
//! build.rs makes from the pinned SDK), so every field in that schema is included automatically. Fields that
//! are not in that schema are never sent.
//!
//! Privacy is applied here, before anything leaves the PC:
//! - never sent: aUEC balance, CrimeStat, force feedback, and the event list (events go separately)
//! - only with "health" sharing on: vitals and the environment around the player
//! - only with "location" sharing on: location, tracked contract, quantum target, altitude, game server
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage, SerializeOptions};
use sc_telemetry_proto::v1::TelemetryStreamResponse;
use serde_json::Value;
use std::sync::OnceLock;

static DESC: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/telemetry.desc"));
/// Largest frame sent, as JSON bytes. A bigger one is left out of the upload (the site keeps the last one).
pub const MAX_BYTES: usize = 48 * 1024;

fn pool() -> Option<&'static DescriptorPool> {
    static P: OnceLock<Option<DescriptorPool>> = OnceLock::new();
    P.get_or_init(|| DescriptorPool::decode(DESC).ok()).as_ref()
}

const NEVER: &[&[&str]] = &[
    &["actor", "state", "uec_balance"],
    &["actor", "state", "crime_stat"],
    &["force_feedback"],
    &["events"],
];
const VITALS: &[&[&str]] = &[&["actor", "vitals"], &["actor", "environment"]];
const LOCATION: &[&[&str]] = &[
    &["actor", "state", "location"],
    &["actor", "state", "tracked_contract"],
    &["vehicle", "state", "quantum_travel", "destination"],
    &["vehicle", "state", "flight", "instruments", "altitude"],
    &["vehicle", "state", "flight", "instruments", "radar_altitude"],
    &["game", "debug", "shard_id"],
    &["game", "debug", "shard_name"],
];

fn remove(v: &mut Value, path: &[&str]) {
    let (last, parents) = match path.split_last() { Some(x) => x, None => return };
    let mut cur = v;
    for p in parents {
        match cur.get_mut(*p) { Some(n) => cur = n, None => return }
    }
    if let Some(o) = cur.as_object_mut() { o.remove(*last); }
}

/// Removes what the member keeps on their PC. Public so the tests can check it.
pub fn strip(v: &mut Value, vitals: bool, location: bool) {
    for p in NEVER { remove(v, p); }
    if !vitals { for p in VITALS { remove(v, p); } }
    if !location { for p in LOCATION { remove(v, p); } }
}

/// The frame as JSON with field names as in CIG's schema and default (empty) values left out.
pub fn frame_json(f: &TelemetryStreamResponse, vitals: bool, location: bool) -> Option<Value> {
    let md = pool()?.get_message_by_name("sc.game.telemetry.v1.TelemetryStreamResponse")?;
    let dm = DynamicMessage::decode(md, f.encode_to_vec().as_slice()).ok()?;
    let opts = SerializeOptions::new().use_proto_field_name(true).skip_default_fields(true).stringify_64_bit_integers(false);
    let mut ser = serde_json::Serializer::new(Vec::new());
    dm.serialize_with_options(&mut ser, &opts).ok()?;
    let mut v: Value = serde_json::from_slice(&ser.into_inner()).ok()?;
    strip(&mut v, vitals, location);
    (serde_json::to_vec(&v).ok()?.len() <= MAX_BYTES).then_some(v)
}
