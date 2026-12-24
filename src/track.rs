//! Turns telemetry frames into the small events and snapshots that CML.tools stores.

use serde_json::{json, Value};
use sc_telemetry_client::ContractLatch;
use sc_telemetry_proto::v1::{
    countermeasures::CountermeasureType, game_event::GameEventType, vehicle_annunciator::AnnunciatorState, ActorCrewRole, ActorLocomotionState,
    GameState, QuantumTravelState, TelemetryStreamResponse, VehicleMasterMode,
};

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub(crate) fn iso(ms: i64) -> String {
    // RFC 3339 in UTC without a date crate.
    let secs = ms.div_euclid(1000);
    let milli = ms.rem_euclid(1000);
    let days = secs.div_euclid(86_400);
    let sod = secs.rem_euclid(86_400);
    let (h, m, s) = (sod / 3600, (sod % 3600) / 60, sod % 60);
    // Civil-from-days (Howard Hinnant).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if mo <= 2 { y + 1 } else { y };
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:{m:02}:{s:02}.{milli:03}Z")
}

fn role(r: i32) -> Option<&'static str> {
    match ActorCrewRole::try_from(r) {
        Ok(ActorCrewRole::Pilot) => Some("pilot"),
        Ok(ActorCrewRole::Gunner) => Some("gunner"),
        Ok(ActorCrewRole::Crew) => Some("crew"),
        _ => None,
    }
}

fn ratio(g: Option<&sc_telemetry_proto::v1::Gauge>) -> Option<f32> {
    let g = g?;
    (g.max > 0.0).then(|| (g.current / g.max).clamp(0.0, 1.0))
}

/// Hull drop (0..1 scale) since the last upload that is worth sending at once.
const HULL_DROP_URGENT: f32 = 0.10;

/// True when the hull fell by 10 percentage points or more since the last upload.
pub fn hull_dropped(last: Option<f32>, now: Option<f32>) -> bool {
    matches!((last, now), (Some(a), Some(b)) if a - b >= HULL_DROP_URGENT - 1e-4)
}

/// Health gauge as a ratio, or None when the frame has no usable health gauge.
fn health_ratio(f: &TelemetryStreamResponse) -> Option<f32> {
    ratio(f.actor.as_ref().and_then(|a| a.vitals.as_ref()).and_then(|v| v.health.as_ref()))
}

#[derive(Clone, Default)]
struct Ship {
    name: String,
    class: String,
}

pub struct Tracker {
    run_id: i64,
    n: u64,
    last_seq: Option<u64>,
    in_game: bool,
    player: String,
    state: &'static str,
    seat: Option<(i64, Ship)>,
    last_ship: Option<Ship>,
    last_place: String,
    last_qt: i32,
    latest: Option<TelemetryStreamResponse>,
    last_time: i64,
    share_location: bool,
    share_vitals: bool,
    frames_seen: u64,
    contract: ContractLatch,
    /// Lowest health seen since a downed event (to notice a revive).
    downed_low: Option<f32>,
    last_loco: i32,
    /// Something changed that the site should hear about soon (see `wants_early_upload`).
    urgent: bool,
    /// Ship class and hull at the last upload, for the hull-drop check.
    sent_hull: Option<(String, f32)>,
}

impl Tracker {
    pub fn new() -> Self {
        Self {
            run_id: now_ms(),
            n: 0,
            last_seq: None,
            in_game: false,
            player: String::new(),
            state: "unknown",
            seat: None,
            last_ship: None,
            last_place: String::new(),
            last_qt: 0,
            latest: None,
            last_time: now_ms(),
            share_location: false,
            share_vitals: false,
            frames_seen: 0,
            contract: ContractLatch::default(),
            downed_low: None,
            last_loco: 0,
            urgent: false,
            sent_hull: None,
        }
    }

    pub fn set_privacy(&mut self, location: bool, vitals: bool) {
        self.share_location = location;
        self.share_vitals = vitals;
    }

    pub fn player_name(&self) -> Option<String> {
        (!self.player.is_empty()).then(|| self.player.clone())
    }

    /// True once the scripted mock flight has played and the player has respawned.
    pub fn mock_done(&self) -> bool {
        self.frames_seen >= crate::mock::FRAME_COUNT as u64
    }

    fn ev(&mut self, kind: &str, t: i64, extra: Value) -> Value {
        self.n += 1;
        let mut v = json!({ "id": format!("{}-{}", self.run_id, self.n), "kind": kind, "t": iso(t) });
        if let (Value::Object(m), Value::Object(x)) = (&mut v, extra) {
            m.extend(x);
        }
        v
    }

    fn place(f: &TelemetryStreamResponse) -> (String, String) {
        let Some(loc) = f.actor.as_ref().and_then(|a| a.state.as_ref()).and_then(|s| s.location.as_ref()) else {
            return (String::new(), String::new());
        };
        let path = loc.hierarchy.iter().map(|l| l.display_name.as_str()).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" > ");
        let jur = loc.jurisdiction.as_ref().map(|j| j.display_name.clone()).unwrap_or_default();
        (path, jur)
    }

    /// Reads one frame. Returns the events it produced.
    pub fn absorb(&mut self, f: &TelemetryStreamResponse, share_location: bool) -> Vec<Value> {
        let mut out = Vec::new();
        // The game resends a frame with the same sequence; read each frame once.
        let seq = f.header.as_ref().map(|h| h.sequence);
        if let (Some(s), Some(last)) = (seq, self.last_seq) {
            if s <= last {
                return out;
            }
        }
        self.last_seq = seq.or(self.last_seq);
        self.frames_seen += 1;
        let t = f.header.as_ref().map(|h| h.game_time_unix_ms).filter(|&ms| ms > 0).unwrap_or_else(now_ms);
        self.last_time = t;

        if let Some(name) = f.actor.as_ref().and_then(|a| a.state.as_ref()).map(|s| s.player_name.trim()) {
            if !name.is_empty() {
                self.player = name.to_owned();
            }
        }

        let in_game = f.game.as_ref().map(|g| g.state == GameState::InGame as i32).unwrap_or(false);
        if in_game && !self.in_game {
            out.push(self.ev("session_start", t, json!({})));
        }
        if !in_game && self.in_game {
            self.close_seat(t, &mut out);
            out.push(self.ev("session_end", t, json!({})));
            self.state = "unknown";
        }
        self.in_game = in_game;

        let ship = f.vehicle.as_ref().and_then(|v| v.state.as_ref()).map(|s| Ship { name: s.name.clone(), class: s.class_name.clone() });
        let actor_state = f.actor.as_ref().and_then(|a| a.state.as_ref());
        let seat_name = actor_state.map(|s| s.seat_name.clone()).unwrap_or_default();
        let crew = actor_state.and_then(|s| role(s.crew_role));

        if let Some(events) = f.events.as_ref() {
            for e in &events.events {
                match GameEventType::try_from(e.r#type) {
                    Ok(GameEventType::ActorSpawn) => { self.set_alive(); out.push(self.ev("spawn", t, json!({}))); }
                    Ok(GameEventType::ActorRespawn) => { self.set_alive(); out.push(self.ev("respawn", t, json!({}))); }
                    Ok(GameEventType::ActorDowned) => {
                        self.state = "downed";
                        self.downed_low = health_ratio(f);
                        self.urgent = true;
                        let x = self.ship_json(&ship);
                        out.push(self.ev("downed", t, x));
                    }
                    Ok(GameEventType::ActorDead) => {
                        self.state = "dead";
                        self.downed_low = None;
                        self.urgent = true;
                        self.close_seat(t, &mut out);
                        let x = self.ship_json(&ship);
                        out.push(self.ev("dead", t, x));
                    }
                    Ok(GameEventType::ActorEnterSeat) => {
                        let s = ship.clone().unwrap_or_default();
                        let x = json!({ "ship_name": s.name, "ship_class": s.class, "seat": seat_name, "crew_role": crew });
                        out.push(self.ev("enter_seat", t, x));
                        self.seat = Some((t, s));
                        self.urgent = true;
                    }
                    Ok(GameEventType::ActorLeaveSeat) => { self.close_seat(t, &mut out); self.urgent = true; }
                    _ => {}
                }
            }
        }
        // A seat whose ship name only arrives a frame later: fill it in.
        if let (Some((_, s)), Some(now)) = (self.seat.as_mut(), ship.as_ref()) {
            if s.class.is_empty() { *s = now.clone(); }
        }
        if let Some(now) = &ship {
            if self.last_ship.as_ref().map(|s| s.class != now.class).unwrap_or(true) && !now.class.is_empty() {
                let x = json!({ "ship_name": now.name, "ship_class": now.class });
                out.push(self.ev("ship_change", t, x));
                self.urgent = true;
            }
        }
        self.last_ship = ship.clone();

        if in_game {
            self.infer_state(f);
        }
        // On foot / EVA / seated changed (e.g. EVA start or stop). The first reading is not a change.
        let loco = actor_state.map(|s| s.locomotion).unwrap_or(0);
        if loco != 0 {
            if self.last_loco != 0 && loco != self.last_loco {
                self.urgent = true;
            }
            self.last_loco = loco;
        }

        if share_location {
            let (path, _) = Self::place(f);
            if !path.is_empty() && path != self.last_place {
                out.push(self.ev("location_change", t, json!({ "location": path })));
                self.last_place = path;
            }
        }

        let qt = f.vehicle.as_ref().and_then(|v| v.state.as_ref()).and_then(|s| s.quantum_travel.as_ref()).map(|q| q.state).unwrap_or(0);
        let traveling = QuantumTravelState::Traveling as i32;
        if qt == traveling && self.last_qt != traveling {
            let s = ship.clone().unwrap_or_default();
            out.push(self.ev("quantum_start", t, json!({ "ship_name": s.name, "ship_class": s.class })));
        } else if qt != traveling && self.last_qt == traveling {
            out.push(self.ev("quantum_end", t, json!({})));
        }
        // Starting to spool, jumping and arriving go to the site at once, so the countdown starts on time.
        let aligning = QuantumTravelState::Aligning as i32;
        if qt != self.last_qt && (qt == aligning || qt == traveling || self.last_qt == traveling) { self.urgent = true; }
        self.last_qt = qt;

        self.contract.absorb(f);
        self.latest = Some(f.clone());
        out
    }

    /// Sharing was off and starts now: seat time counts from here, and the current place is reported afresh.
    pub fn sharing_starts(&mut self) {
        if let Some((start, _)) = self.seat.as_mut() { *start = self.last_time; }
        self.last_place.clear();
        self.urgent = true;
    }

    fn set_alive(&mut self) {
        self.state = "alive";
        self.downed_low = None;
        self.urgent = true;
    }

    /// The game only sends spawn/downed/dead/respawn as events, so an app started after the
    /// player spawned would never see one. A live actor frame with no such event means alive,
    /// unless its health gauge reads 0. A downed player counts as alive again only on a
    /// respawn, or once health climbs 10 points above its low since going down (revived).
    fn infer_state(&mut self, f: &TelemetryStreamResponse) {
        if f.actor.is_none() {
            return;
        }
        let hp = health_ratio(f);
        match self.state {
            "unknown" => {
                if hp.map(|h| h > 0.0).unwrap_or(true) {
                    self.state = "alive";
                }
            }
            "downed" => {
                if let Some(h) = hp {
                    let low = self.downed_low.map(|l| l.min(h)).unwrap_or(h);
                    self.downed_low = Some(low);
                    if h > 0.0 && h - low >= 0.10 - 1e-4 {
                        self.set_alive();
                    }
                }
            }
            _ => {}
        }
    }

    /// True when something changed that the live board should show soon: ship change, seat
    /// enter/leave, spawn, downed, death, respawn, EVA start/stop, or a hull drop of 10 points
    /// or more since the last upload.
    pub fn wants_early_upload(&self) -> bool {
        if self.urgent {
            return true;
        }
        let Some(v) = self.latest.as_ref().and_then(|f| f.vehicle.as_ref()).and_then(|v| v.state.as_ref()) else { return false };
        match &self.sent_hull {
            Some((class, hull)) if *class == v.class_name => hull_dropped(Some(*hull), v.health),
            _ => false,
        }
    }

    /// Call when an upload is attempted: clears the early-upload flag and keeps the hull baseline.
    pub fn mark_uploaded(&mut self) {
        self.urgent = false;
        self.sent_hull = self
            .latest
            .as_ref()
            .and_then(|f| f.vehicle.as_ref())
            .and_then(|v| v.state.as_ref())
            .and_then(|v| v.health.map(|h| (v.class_name.clone(), h)));
    }

    fn ship_json(&self, ship: &Option<Ship>) -> Value {
        let s = ship.clone().or_else(|| self.seat.as_ref().map(|x| x.1.clone())).unwrap_or_default();
        json!({ "ship_name": s.name, "ship_class": s.class })
    }

    fn close_seat(&mut self, t: i64, out: &mut Vec<Value>) {
        if let Some((start, s)) = self.seat.take() {
            let secs = ((t - start) / 1000).max(0);
            let x = json!({ "ship_name": s.name, "ship_class": s.class, "seconds": secs });
            out.push(self.ev("leave_seat", t, x));
        }
    }

    /// Call when stopping, so the current seat time is counted.
    pub fn finish(&mut self, queue: &mut Vec<Value>) {
        let t = self.last_time;
        let mut out = Vec::new();
        self.close_seat(t, &mut out);
        queue.extend(out);
    }

    /// The newest state for the live board, or None when not in game.
    pub fn snapshot(&self) -> Option<Value> {
        let f = self.latest.as_ref()?;
        if !self.in_game {
            return None;
        }
        let v = f.vehicle.as_ref().and_then(|v| v.state.as_ref());
        let a = f.actor.as_ref();
        let st = a.and_then(|a| a.state.as_ref());
        let vit = a.and_then(|a| a.vitals.as_ref());
        let (path, jur) = Self::place(f);
        let qd = v.and_then(|v| v.quantum_travel.as_ref()).and_then(|q| q.destination.as_ref()).map(|d| d.display_name.clone());
        let mut snap = json!({
            "t": iso(self.last_time),
            "ship_name": v.map(|v| v.name.clone()),
            "ship_class": v.map(|v| v.class_name.clone()),
            "seat": st.map(|s| s.seat_name.clone()).filter(|s| !s.is_empty()),
            "crew_role": st.and_then(|s| role(s.crew_role)),
            "hull": v.and_then(|v| v.health),
            "shields": v.and_then(|v| v.shields.as_ref()).map(|s| s.level),
            "state": self.state,
        });
        // Only what the member allowed on CML.tools leaves the PC. aUEC and CrimeStat never do.
        if self.share_vitals {
            snap["health"] = json!(ratio(vit.and_then(|v| v.health.as_ref())));
            snap["oxygen"] = json!(ratio(vit.and_then(|v| v.oxygen.as_ref())));
        }
        if self.share_location {
            snap["location"] = json!((!path.is_empty()).then_some(path));
            snap["jurisdiction"] = json!((!jur.is_empty()).then_some(jur));
            snap["quantum_dest"] = json!(qd);
        }
        snap["extra"] = self.extra(f);
        // The whole frame, minus what the member keeps on the PC (see full.rs). App 0.5.0+.
        if let Some(full) = crate::full::frame_json(f, self.share_vitals, self.share_location) { snap["full"] = full; }
        Some(snap)
    }

    /// Fuel readings mean something only in the pilot seat with the engines powered.
    fn fuel_readable(f: &TelemetryStreamResponse) -> bool {
        let pilot = f.actor.as_ref().and_then(|a| a.state.as_ref()).map(|s| s.crew_role == ActorCrewRole::Pilot as i32).unwrap_or(false);
        let engines_off = f.vehicle.as_ref().and_then(|v| v.state.as_ref()).and_then(|v| v.power.as_ref()).map(|p| !p.engines).unwrap_or(false);
        pilot && !engines_off
    }

    /// Everything else the telemetry offers that is useful to the org, grouped by the member's
    /// sharing switches. The server checks the same switches and drops anything not allowed.
    fn extra(&self, f: &TelemetryStreamResponse) -> Value {
        let mut x = serde_json::Map::new();
        if let Some(v) = f.vehicle.as_ref().and_then(|v| v.state.as_ref()) {
            if let Some(i) = v.flight.as_ref().and_then(|fl| fl.instruments.as_ref()) {
                x.insert("speed".into(), json!(i.speed));
                // The game reports fuel as 0 when it is not available (other seats, engines off),
                // so only the pilot with engines on sends it; otherwise the site shows unknown.
                if Self::fuel_readable(f) {
                    x.insert("hydrogen_fuel".into(), json!(i.hydrogen_fuel));
                    if let Some(q) = i.quantum_fuel { x.insert("quantum_fuel".into(), json!(q)); }
                }
                if let Some(b) = i.boost.as_ref() { x.insert("boost_reserves".into(), json!(b.reserves)); }
            }
            if let Some(st) = v.flight.as_ref().and_then(|fl| fl.state.as_ref()) {
                x.insert("landed".into(), json!(st.is_landed));
            }
            if let Some(m) = v.master_mode.as_ref() {
                let mode = match VehicleMasterMode::try_from(m.mode) {
                    Ok(VehicleMasterMode::Navigation) => "nav",
                    Ok(VehicleMasterMode::Scm) => "scm",
                    Ok(VehicleMasterMode::Stealth) => "stealth",
                    _ => "",
                };
                if !mode.is_empty() { x.insert("master_mode".into(), json!(mode)); }
            }
            if let Some(q) = v.quantum_travel.as_ref() {
                let st = match QuantumTravelState::try_from(q.state) {
                    Ok(QuantumTravelState::Off) => "off",
                    Ok(QuantumTravelState::Idle) => "idle",
                    Ok(QuantumTravelState::Aligning) => "aligning",
                    Ok(QuantumTravelState::Traveling) => "traveling",
                    Ok(QuantumTravelState::Cooldown) => "cooldown",
                    _ => "",
                };
                if !st.is_empty() { x.insert("qt_state".into(), json!(st)); }
                if let Some(eta) = q.eta_seconds { x.insert("qt_eta_s".into(), json!(eta)); }
                if let Some(d) = q.remaining_distance_m { x.insert("qt_dist_m".into(), json!(d)); }
            }
            if let Some(s) = v.shields.as_ref() {
                if !s.faces.is_empty() { x.insert("shield_faces".into(), json!(s.faces)); }
            }
            if let Some(a) = v.annunciators.as_ref() {
                let bad = |s: i32| matches!(AnnunciatorState::try_from(s), Ok(AnnunciatorState::MajorFlashing | AnnunciatorState::MajorOn | AnnunciatorState::MinorFlashing | AnnunciatorState::MinorOn));
                let mut w = Vec::new();
                for (name, st) in [("power", a.pwr), ("weapons", a.wpn), ("thrusters", a.thr), ("shields", a.shld), ("cooling", a.cool), ("quantum", a.qdrv), ("radar", a.radr)] {
                    if bad(st) { w.push(name); }
                }
                x.insert("warnings".into(), json!(w));
                x.insert("missile_warning".into(), json!(bad(a.misl)));
            }
            if let Some(p) = v.power.as_ref() {
                let mut off = Vec::new();
                for (name, on) in [("powerplants", p.powerplants), ("engines", p.engines), ("weapons", p.weapons), ("coolers", p.coolers), ("life_support", p.life_support), ("shields", p.shield_generators)] {
                    if !on { off.push(name); }
                }
                x.insert("power_off".into(), json!(off));
            }
        }
        if let Some(w) = f.weapons.as_ref() {
            x.insert("weapons_total".into(), json!(w.weapons.len()));
            x.insert("weapons_ready".into(), json!(w.weapons.iter().filter(|w| w.ready_to_fire).count()));
            if !w.preset_name.is_empty() { x.insert("weapon_preset".into(), json!(w.preset_name)); }
            for c in &w.countermeasures {
                match CountermeasureType::try_from(c.r#type) {
                    Ok(CountermeasureType::Decoy) => { x.insert("decoys".into(), json!(c.amount)); }
                    Ok(CountermeasureType::Noise) => { x.insert("noise".into(), json!(c.amount)); }
                    _ => {}
                }
            }
        }
        // On foot, EVA or seated: lets CML.tools tell ground crew from crew aboard (crew view). Not location data.
        if let Some(st) = f.actor.as_ref().and_then(|a| a.state.as_ref()) {
            let loco = match ActorLocomotionState::try_from(st.locomotion) {
                Ok(ActorLocomotionState::OnFoot) => "on_foot",
                Ok(ActorLocomotionState::Eva) => "eva",
                Ok(ActorLocomotionState::Seated) => "seated",
                _ => "",
            };
            if !loco.is_empty() { x.insert("locomotion".into(), json!(loco)); }
        }
        if self.share_vitals {
            if let Some(a) = f.actor.as_ref() {
                if let Some(v) = a.vitals.as_ref() {
                    x.insert("heart_rate".into(), json!(v.heart_rate));
                    if let Some(r) = ratio(v.hunger.as_ref()) { x.insert("hunger".into(), json!(r)); }
                    if let Some(r) = ratio(v.thirst.as_ref()) { x.insert("thirst".into(), json!(r)); }
                    if let Some(t) = v.body_temperature.as_ref() { x.insert("body_temp".into(), json!(t.current)); }
                    x.insert("intoxication".into(), json!(v.intoxication_level));
                }
                if let Some(e) = a.environment.as_ref() {
                    x.insert("ext_temp".into(), json!(e.external_temperature));
                    x.insert("radiation".into(), json!(e.ambient_radiation_rate));
                    x.insert("breathable".into(), json!(e.breathable_atmosphere));
                }
            }
        }
        if self.share_location {
            if let Some(loc) = f.actor.as_ref().and_then(|a| a.state.as_ref()).and_then(|s| s.location.as_ref()) {
                x.insert("armistice".into(), json!(loc.armistice_zone));
            }
            // Which game server (shard) the player is on. The game only sends it while the member has
            // "Game Telemetry Debug Info" set to Yes in Options > Comms, FOIP, VR & Head Tracking.
            if let Some(d) = f.game.as_ref().and_then(|g| g.debug.as_ref()) {
                if let Some(id) = d.shard_id.as_ref().filter(|s| !s.is_empty()) { x.insert("shard_id".into(), json!(id.chars().take(64).collect::<String>())); }
                if let Some(n) = d.shard_name.as_ref().filter(|s| !s.is_empty()) { x.insert("shard_name".into(), json!(n.chars().take(64).collect::<String>())); }
            }
            if let Some(alt) = f.vehicle.as_ref().and_then(|v| v.state.as_ref()).and_then(|s| s.flight.as_ref()).and_then(|fl| fl.instruments.as_ref()).and_then(|i| i.altitude) {
                x.insert("altitude".into(), json!(alt));
            }
            if let Some(d) = self.contract.current().and_then(|c| c.details.as_ref()) {
                x.insert("contract_title".into(), json!(d.title));
                // 0.5.0: lets the site group members on the same contract and count down its time limit.
                if !d.contract_id.is_empty() { x.insert("contract_id".into(), json!(d.contract_id.chars().take(80).collect::<String>())); }
                if let Some(e) = d.ends_at_unix_ms { x.insert("contract_ends_ms".into(), json!(e)); }
                if let Some(o) = d.current_objective.as_ref() { x.insert("contract_objective".into(), json!(o.text)); }
                x.insert("contract_done".into(), json!(d.objectives_completed));
                x.insert("contract_total".into(), json!(d.objectives_total));
            }
        }
        Value::Object(x)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_formats_utc() {
        assert_eq!(iso(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso(1_798_000_000_123), "2026-12-23T04:26:40.123Z");
    }

    #[test]
    fn scripted_flight_gives_expected_events() {
        let frames = crate::mock::frames("TestPilot", 1_798_000_000_000);
        let mut t = Tracker::new();
        t.set_privacy(true, true);
        let mut kinds = Vec::new();
        let mut seat_secs = None;
        for f in &frames {
            for e in t.absorb(f, true) {
                if e["kind"] == "leave_seat" { seat_secs = e["seconds"].as_i64(); }
                kinds.push(e["kind"].as_str().unwrap().to_owned());
            }
        }
        // A repeated frame (same sequence) adds nothing.
        assert!(t.absorb(frames.last().unwrap(), true).is_empty());
        for k in ["session_start", "spawn", "enter_seat", "ship_change", "quantum_start", "quantum_end", "leave_seat", "downed", "dead", "respawn", "location_change"] {
            assert!(kinds.iter().any(|x| x == k), "missing {k} in {kinds:?}");
        }
        assert_eq!(seat_secs, Some(12));
        assert_eq!(t.player_name().as_deref(), Some("TestPilot"));
        let snap = t.snapshot().unwrap();
        assert!(snap.get("health").is_some());
        assert!(snap.get("uec_balance").is_none() && snap.get("crime_stat").is_none());
        let text = snap.to_string();
        assert!(!text.contains("123456") && !text.contains("crime"), "aUEC or CrimeStat leaked: {text}");
        assert!(snap["extra"].get("heart_rate").is_some() && snap["extra"].get("armistice").is_some());
    }

    #[test]
    fn privacy_off_keeps_location_and_health_on_the_pc() {
        let frames = crate::mock::frames("TestPilot", 1_798_000_000_000);
        let mut t = Tracker::new();
        let mut kinds = Vec::new();
        for f in &frames { for e in t.absorb(f, false) { kinds.push(e["kind"].as_str().unwrap().to_owned()); } }
        assert!(!kinds.iter().any(|k| k == "location_change"));
        let snap = t.snapshot().unwrap();
        assert!(snap.get("health").is_none() && snap.get("location").is_none() && snap.get("jurisdiction").is_none());
        assert!(snap.get("hull").is_some());
        assert!(snap["extra"].get("heart_rate").is_none() && snap["extra"].get("armistice").is_none() && snap["extra"].get("contract_title").is_none());
    }

    #[test]
    fn shard_follows_location_sharing() {
        let frames = crate::mock::frames("TestPilot", 1_798_000_000_000);
        let mut off = Tracker::new();
        for f in &frames { off.absorb(f, false); }
        let s = off.snapshot().unwrap();
        assert!(s["extra"].get("shard_id").is_none() && s["extra"].get("shard_name").is_none());
        let mut on = Tracker::new();
        on.set_privacy(true, false);
        for f in &frames { on.absorb(f, true); }
        let s = on.snapshot().unwrap();
        assert_eq!(s["extra"]["shard_id"], "pub_use1b_mock_042");
        assert_eq!(s["extra"]["shard_name"], "US East 042");
    }

    #[test]
    fn quantum_sends_eta_distance_and_goes_up_early() {
        let frames = crate::mock::frames("TestPilot", 1_798_000_000_000);
        let mut t = Tracker::new();
        t.set_privacy(true, false);
        for f in &frames[..12] { t.absorb(f, true); }
        t.mark_uploaded();
        t.absorb(&frames[12], true);
        assert!(t.wants_early_upload(), "jump start goes up at once");
        let s = t.snapshot().unwrap();
        assert_eq!(s["extra"]["qt_state"], "traveling");
        assert_eq!(s["extra"]["qt_eta_s"], 48.0);
        assert!(s["extra"]["qt_dist_m"].as_f64().unwrap() > 1e9);
        assert_eq!(s["quantum_dest"], "Port Tressler");
    }

    #[test]
    fn full_frame_respects_privacy() {
        let frames = crate::mock::frames("TestPilot", 1_798_000_000_000);
        let mut t = Tracker::new();
        for f in &frames[..10] { t.absorb(f, false); }
        let s = t.snapshot().unwrap();
        let full = &s["full"];
        assert!(full["vehicle"]["state"]["class_name"].is_string(), "ship data is in the full frame: {full}");
        assert!(full["actor"].get("vitals").is_none() && full["actor"].get("environment").is_none());
        assert!(full["actor"]["state"].get("location").is_none());
        assert!(full["actor"]["state"].get("uec_balance").is_none() && full["actor"]["state"].get("crime_stat").is_none());
        assert!(full["game"].get("debug").map(|d| d.get("shard_name").is_none()).unwrap_or(true));
        let mut on = Tracker::new();
        on.set_privacy(true, true);
        for f in &frames[..10] { on.absorb(f, true); }
        let s = on.snapshot().unwrap();
        assert!(s["full"]["actor"]["vitals"].is_object());
        assert!(s["full"]["actor"]["state"]["location"].is_object());
        assert_eq!(s["full"]["game"]["debug"]["shard_name"], "US East 042");
        assert!(s["full"]["actor"]["state"].get("uec_balance").is_none(), "money never leaves the PC");
    }

    fn fresh(f: &TelemetryStreamResponse) -> Tracker {
        let mut t = Tracker::new();
        t.set_privacy(true, true);
        t.absorb(f, true);
        t
    }

    #[test]
    fn live_actor_frame_without_spawn_event_is_alive() {
        // The app started after the player spawned: no spawn event is ever seen.
        let frames = crate::mock::frames("TestPilot", 1_798_000_000_000);
        let mut t = Tracker::new();
        for f in &frames[8..12] {
            assert!(f.events.is_none());
            t.absorb(f, false);
        }
        assert_eq!(t.snapshot().unwrap()["state"], "alive");

        // On foot, no events, health at 0: do not claim alive.
        let mut dead = frames[35].clone();
        dead.events = None;
        let t = fresh(&dead);
        assert_eq!(t.snapshot().unwrap()["state"], "unknown");
    }

    #[test]
    fn downed_stays_downed_until_respawn_or_revive() {
        let frames = crate::mock::frames("TestPilot", 1_798_000_000_000);
        let mut t = Tracker::new();
        for f in &frames[..33] { t.absorb(f, false); }
        // Downed at frame 31 with 10% health; frame 32 has no event and the same health.
        assert_eq!(t.snapshot().unwrap()["state"], "downed");
        // Revived: health climbs well above its low with no event.
        let mut revived = frames[32].clone();
        revived.header.as_mut().unwrap().sequence = 5000;
        revived.actor.as_mut().unwrap().vitals.as_mut().unwrap().health.as_mut().unwrap().current = 40.0;
        t.absorb(&revived, false);
        assert_eq!(t.snapshot().unwrap()["state"], "alive");

        // The scripted flight: dead stays dead until the respawn event.
        let mut t = Tracker::new();
        for f in &frames[..37] { t.absorb(f, false); }
        assert_eq!(t.snapshot().unwrap()["state"], "dead");
        for f in &frames[37..] { t.absorb(f, false); }
        assert_eq!(t.snapshot().unwrap()["state"], "alive");
    }

    #[test]
    fn fuel_only_from_the_pilot_seat_with_engines_on() {
        let frames = crate::mock::frames("TestPilot", 1_798_000_000_000);
        let pilot = &frames[10];
        let x = fresh(pilot).snapshot().unwrap()["extra"].clone();
        assert!(x.get("hydrogen_fuel").is_some() && x.get("quantum_fuel").is_some(), "{x}");

        // Pilot seat, engines powered off (scripted frames 26-29).
        let x = fresh(&frames[27]).snapshot().unwrap()["extra"].clone();
        assert!(x.get("hydrogen_fuel").is_none() && x.get("quantum_fuel").is_none(), "{x}");
        assert!(x["power_off"].as_array().unwrap().iter().any(|p| p == "engines"));

        // A crew seat with everything powered: still no fuel.
        let mut crew = pilot.clone();
        let st = crew.actor.as_mut().unwrap().state.as_mut().unwrap();
        st.crew_role = ActorCrewRole::Crew as i32;
        st.seat_name = "ANVL_Liberator_SCItem_SeatDash".into();
        let snap = fresh(&crew).snapshot().unwrap();
        assert_eq!(snap["crew_role"], "crew");
        assert!(snap["extra"].get("hydrogen_fuel").is_none() && snap["extra"].get("quantum_fuel").is_none());
        assert!(snap["extra"].get("speed").is_some());
    }

    #[test]
    fn important_changes_ask_for_an_early_upload() {
        let frames = crate::mock::frames("TestPilot", 1_798_000_000_000);
        let mut t = Tracker::new();
        for f in &frames[..6] { t.absorb(f, false); }
        assert!(t.wants_early_upload(), "spawn");
        t.mark_uploaded();
        assert!(!t.wants_early_upload());
        t.absorb(&frames[6], false); // enter seat + ship change
        assert!(t.wants_early_upload(), "seat/ship");
        t.mark_uploaded();
        // Hull falls 2.4 points a frame: 10 points takes 5 frames.
        for f in &frames[7..11] { t.absorb(f, false); }
        assert!(!t.wants_early_upload(), "small hull drop");
        t.absorb(&frames[11], false);
        assert!(t.wants_early_upload(), "hull drop of 10+ points");
        t.mark_uploaded();
        for (i, f) in frames.iter().enumerate().skip(12) {
            t.absorb(f, false);
            if [30, 31, 33, 38].contains(&i) {
                assert!(t.wants_early_upload(), "frame {i}");
            }
            t.mark_uploaded();
        }
        // EVA start is a locomotion change with no event.
        let mut eva = frames[43].clone();
        eva.header.as_mut().unwrap().sequence = 6000;
        eva.actor.as_mut().unwrap().state.as_mut().unwrap().locomotion = ActorLocomotionState::Eva as i32;
        t.absorb(&eva, false);
        assert!(t.wants_early_upload(), "EVA start");
        assert!(hull_dropped(Some(0.9), Some(0.8)) && !hull_dropped(Some(0.9), Some(0.85)) && !hull_dropped(None, Some(0.1)));
    }
}
