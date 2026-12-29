//! Turns the game's telemetry frames into events ("sat down in a Cutlass", "went down") and the current status.

use sc_telemetry_client::ContractLatch;
use sc_telemetry_proto::v1::{
    game_event::GameEventType, ActorLocomotionState, GameState, QuantumTravelState, TelemetryStreamResponse,
};
use serde_json::{json, Value};

use crate::privacy::Privacy;
use crate::snapshot::{self, actor, crew_role, health, vehicle};
use crate::time::{iso, now_ms};

/// A drop of the hull since the last upload that is worth sending at once (0 to 1).
const URGENT_HULL_DROP: f32 = 0.10;
/// A downed player whose health climbs this much was revived. A dead one has a new body.
const REVIVED_HEALTH: f32 = 0.10;
/// Room for rounding in the two comparisons above.
const ROUNDING: f32 = 1e-4;

#[derive(Clone, Copy, Debug, PartialEq)]
enum LifeState {
    Unknown,
    Alive,
    Downed {
        /// The lowest health seen since going down.
        lowest: Option<f32>,
    },
    Dead {
        /// The lowest health seen since the death.
        lowest: Option<f32>,
    },
}

impl LifeState {
    fn name(self) -> &'static str {
        match self {
            LifeState::Unknown => "unknown",
            LifeState::Alive => "alive",
            LifeState::Downed { .. } => "downed",
            LifeState::Dead { .. } => "dead",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Ship {
    name: String,
    class: String,
}

impl Ship {
    fn json(&self) -> Value {
        json!({ "ship_name": self.name, "ship_class": self.class })
    }
}

struct Seat {
    ship: Ship,
    /// When the member sat down, or when sharing started if that was later.
    since: i64,
}

pub struct Tracker {
    privacy: Privacy,
    /// The start of this run and a counter. Together they make event ids that never repeat.
    run_id: i64,
    events_made: u64,
    /// Number and time of the newest frame, and the frame itself.
    last_sequence: Option<u64>,
    last_time: i64,
    latest: Option<TelemetryStreamResponse>,
    frames_seen: usize,
    in_game: bool,
    player: String,
    state: LifeState,
    seat: Option<Seat>,
    last_ship: Option<Ship>,
    last_place: Option<String>,
    last_quantum: QuantumTravelState,
    last_locomotion: i32,
    contract: ContractLatch,
    /// Something changed that the site should hear about soon.
    urgent: bool,
    /// Ship class and hull at the last upload.
    sent_hull: Option<(String, f32)>,
}

impl Tracker {
    pub fn new() -> Self {
        let now = now_ms();
        Tracker {
            privacy: Privacy::default(),
            run_id: now,
            events_made: 0,
            last_sequence: None,
            last_time: now,
            latest: None,
            frames_seen: 0,
            in_game: false,
            player: String::new(),
            state: LifeState::Unknown,
            seat: None,
            last_ship: None,
            last_place: None,
            last_quantum: QuantumTravelState::Unspecified,
            last_locomotion: 0,
            contract: ContractLatch::default(),
            urgent: false,
            sent_hull: None,
        }
    }

    pub fn set_privacy(&mut self, privacy: Privacy) {
        self.privacy = privacy;
    }

    /// The member's handle, once the game has said it.
    pub fn player_name(&self) -> Option<&str> {
        Some(self.player.as_str()).filter(|name| !name.is_empty())
    }

    /// True once the scripted test flight has played to the end.
    pub fn mock_done(&self) -> bool {
        self.frames_seen >= crate::mock::FRAME_COUNT
    }

    /// Reads one frame. Gives the events it produced.
    pub fn absorb(&mut self, frame: &TelemetryStreamResponse) -> Vec<Value> {
        // The same frame can arrive twice. The number starts again when the game does, so a lower one is a new frame.
        let sequence = frame.header.as_ref().map(|h| h.sequence);
        if sequence.is_some() && sequence == self.last_sequence {
            return Vec::new();
        }
        self.last_sequence = sequence;
        self.frames_seen += 1;
        self.last_time = frame.header.as_ref().map(|h| h.game_time_unix_ms).filter(|&ms| ms > 0).unwrap_or_else(now_ms);
        if let Some(name) = actor(frame).map(|a| a.player_name.trim()).filter(|name| !name.is_empty()) {
            name.clone_into(&mut self.player);
        }

        let mut out = Vec::new();
        self.follow_session(frame, &mut out);
        self.follow_game_events(frame, &mut out);
        self.follow_ship(frame, &mut out);
        if self.in_game {
            self.infer_state(frame, &mut out);
        }
        self.follow_locomotion(frame);
        self.follow_place(frame, &mut out);
        self.follow_quantum(frame, &mut out);
        self.contract.absorb(frame);
        if self.latest.is_none() {
            self.notice_seat(frame);
        }
        self.latest = Some(frame.clone());
        out
    }

    fn event(&mut self, kind: &str, fields: Value) -> Value {
        self.events_made += 1;
        let mut event =
            json!({ "id": format!("{}-{}", self.run_id, self.events_made), "kind": kind, "t": iso(self.last_time) });
        if let (Value::Object(event), Value::Object(fields)) = (&mut event, fields) {
            event.extend(fields);
        }
        event
    }

    fn follow_session(&mut self, frame: &TelemetryStreamResponse, out: &mut Vec<Value>) {
        let in_game = frame.game.as_ref().is_some_and(|g| g.state() == GameState::InGame);
        if in_game && !self.in_game {
            out.push(self.event("session_start", Value::Null));
        } else if !in_game && self.in_game {
            out.extend(self.leave_seat());
            out.push(self.event("session_end", Value::Null));
            self.state = LifeState::Unknown;
        }
        self.in_game = in_game;
    }

    /// The game closed, crashed, or stopped its telemetry. Ends the session as if the player had left the game.
    pub fn game_closed(&mut self) -> Vec<Value> {
        self.latest = None;
        self.last_sequence = None;
        self.last_ship = None;
        self.last_place = None;
        self.last_quantum = QuantumTravelState::Unspecified;
        self.last_locomotion = 0;
        self.contract = ContractLatch::default();
        self.sent_hull = None;
        let mut out = Vec::new();
        if std::mem::replace(&mut self.in_game, false) {
            self.state = LifeState::Unknown;
            self.urgent = true;
            out.extend(self.leave_seat());
            out.push(self.event("session_end", Value::Null));
        }
        out
    }

    fn follow_game_events(&mut self, frame: &TelemetryStreamResponse, out: &mut Vec<Value>) {
        for event in frame.events.iter().flat_map(|e| &e.events) {
            let ship = ship_in(frame);
            match event.r#type() {
                GameEventType::ActorSpawn => {
                    self.state = LifeState::Alive;
                    out.push(self.event("spawn", Value::Null));
                }
                GameEventType::ActorRespawn => {
                    self.state = LifeState::Alive;
                    out.push(self.event("respawn", Value::Null));
                }
                // The game can report both at once, in either order.
                GameEventType::ActorDowned if self.is_dead() => continue,
                GameEventType::ActorDowned => {
                    self.state = LifeState::Downed { lowest: health(frame) };
                    let ship = ship.or_else(|| self.seat.as_ref().map(|s| s.ship.clone())).unwrap_or_default();
                    out.push(self.event("downed", ship.json()));
                }
                GameEventType::ActorDead => {
                    self.state = LifeState::Dead { lowest: health(frame) };
                    out.extend(self.leave_seat());
                    out.push(self.event("dead", ship.unwrap_or_default().json()));
                }
                GameEventType::ActorEnterSeat => {
                    if self.is_dead() {
                        out.push(self.back_to_life());
                    }
                    let ship = ship.unwrap_or_default();
                    let mut fields = ship.json();
                    fields["seat"] = json!(actor(frame).map(|a| a.seat_name.as_str()).unwrap_or_default());
                    fields["crew_role"] = json!(actor(frame).and_then(crew_role));
                    out.push(self.event("enter_seat", fields));
                    self.seat = Some(Seat { ship, since: self.last_time });
                }
                GameEventType::ActorLeaveSeat => out.extend(self.leave_seat()),
                GameEventType::Unspecified => continue,
            }
            self.urgent = true;
        }
    }

    fn follow_ship(&mut self, frame: &TelemetryStreamResponse, out: &mut Vec<Value>) {
        let ship = ship_in(frame);
        if let Some(ship) = &ship {
            // The ship's name can arrive a frame after the member sat down.
            if let Some(seat) = self.seat.as_mut().filter(|seat| seat.ship.class.is_empty()) {
                seat.ship = ship.clone();
            }
            let changed = self.last_ship.as_ref().is_none_or(|last| last.class != ship.class);
            if changed && !ship.class.is_empty() {
                out.push(self.event("ship_change", ship.json()));
                self.urgent = true;
            }
        }
        self.last_ship = ship;
    }

    /// For the first frame. The app can start, or be resumed, while the member already sits in a ship. The game sends no
    /// event for that, so their seat time counts from now.
    fn notice_seat(&mut self, frame: &TelemetryStreamResponse) {
        let seated = actor(frame).is_some_and(|a| a.locomotion() == ActorLocomotionState::Seated);
        if let Some(ship) = ship_in(frame).filter(|_| seated && self.in_game && self.seat.is_none()) {
            self.seat = Some(Seat { ship, since: self.last_time });
        }
    }

    /// Notices a change between on foot, EVA and seated. The first reading is not a change.
    fn follow_locomotion(&mut self, frame: &TelemetryStreamResponse) {
        let now = actor(frame).map_or(0, |a| a.locomotion);
        if now != 0 {
            self.urgent |= self.last_locomotion != 0 && now != self.last_locomotion;
            self.last_locomotion = now;
        }
    }

    fn follow_place(&mut self, frame: &TelemetryStreamResponse, out: &mut Vec<Value>) {
        if !self.privacy.location {
            return;
        }
        let place = snapshot::place(frame);
        if place.is_some() && place != self.last_place {
            out.push(self.event("location_change", json!({ "location": place })));
            self.last_place = place;
        }
    }

    fn follow_quantum(&mut self, frame: &TelemetryStreamResponse, out: &mut Vec<Value>) {
        use QuantumTravelState::{Aligning, Traveling, Unspecified};
        let now = vehicle(frame).and_then(|v| v.quantum_travel.as_ref()).map_or(Unspecified, |q| q.state());
        let last = std::mem::replace(&mut self.last_quantum, now);
        if now == last {
            return;
        }
        if now == Traveling {
            out.push(self.event("quantum_start", ship_in(frame).unwrap_or_default().json()));
        } else if last == Traveling {
            out.push(self.event("quantum_end", Value::Null));
        }
        // The site shows a countdown, so it hears at once about a jump that is prepared, starts or ends.
        self.urgent |= now == Aligning || now == Traveling || last == Traveling;
    }

    /// The game only sends spawn, downed, dead and respawn as events, so an app that started after the player spawned
    /// never sees one. A player without such an event is alive, unless their health reads 0. A downed player is alive
    /// again after a respawn, or once their health climbs (someone revived them). So is a dead one, because the game
    /// doesn't always report the respawn: health reads 0 until the new body.
    fn infer_state(&mut self, frame: &TelemetryStreamResponse, out: &mut Vec<Value>) {
        if frame.actor.is_none() {
            return;
        }
        let health = health(frame);
        match (self.state, health) {
            (LifeState::Unknown, _) if health.is_none_or(|h| h > 0.0) => self.state = LifeState::Alive,
            (LifeState::Downed { lowest }, Some(health)) => {
                let lowest = lowest.map_or(health, |l| l.min(health));
                if has_climbed(lowest, health) {
                    self.state = LifeState::Alive;
                    self.urgent = true;
                } else {
                    self.state = LifeState::Downed { lowest: Some(lowest) };
                }
            }
            (LifeState::Dead { lowest }, Some(health)) => {
                let lowest = lowest.map_or(health, |l| l.min(health));
                self.state = LifeState::Dead { lowest: Some(lowest) };
                if has_climbed(lowest, health) {
                    out.push(self.back_to_life());
                }
            }
            _ => {}
        }
    }

    fn is_dead(&self) -> bool {
        matches!(self.state, LifeState::Dead { .. })
    }

    /// The player has a new body, but the game sent no respawn. The site gets one all the same.
    fn back_to_life(&mut self) -> Value {
        self.state = LifeState::Alive;
        self.urgent = true;
        self.event("respawn", Value::Null)
    }

    fn leave_seat(&mut self) -> Option<Value> {
        let seat = self.seat.take()?;
        let mut fields = seat.ship.json();
        fields["seconds"] = json!(((self.last_time - seat.since) / 1000).max(0));
        Some(self.event("leave_seat", fields))
    }

    /// Sharing was off and starts now: seat time counts from here, and the current place is reported again.
    pub fn sharing_starts(&mut self) {
        if let Some(seat) = &mut self.seat {
            seat.since = self.last_time;
        }
        self.last_place = None;
        self.urgent = true;
    }

    /// True when the live board should hear about a change soon.
    pub fn wants_early_upload(&self) -> bool {
        self.urgent || self.hull_dropped()
    }

    /// The hull of the same ship fell by 10 points or more since the last upload.
    fn hull_dropped(&self) -> bool {
        let Some((class, sent)) = &self.sent_hull else {
            return false;
        };
        let ship = self.latest.as_ref().and_then(vehicle).filter(|v| v.class_name == *class);
        ship.and_then(|v| v.health).is_some_and(|now| sent - now >= URGENT_HULL_DROP - ROUNDING)
    }

    /// Call this when an upload is tried.
    pub fn mark_uploaded(&mut self) {
        self.urgent = false;
        let ship = self.latest.as_ref().and_then(vehicle);
        self.sent_hull = ship.and_then(|v| Some((v.class_name.clone(), v.health?)));
    }

    /// Call this when the app stops, so that the current seat time is counted.
    pub fn finish(&mut self) -> Vec<Value> {
        self.leave_seat().into_iter().collect()
    }

    /// The current status, or None when the member is not in game.
    pub fn snapshot(&self) -> Option<Value> {
        let frame = self.latest.as_ref().filter(|_| self.in_game)?;
        let contract = self.contract.current().and_then(|c| c.details.as_deref());
        Some(snapshot::build(frame, self.last_time, self.state.name(), contract, self.privacy))
    }
}

fn has_climbed(lowest: f32, health: f32) -> bool {
    health > 0.0 && health - lowest >= REVIVED_HEALTH - ROUNDING
}

fn ship_in(frame: &TelemetryStreamResponse) -> Option<Ship> {
    vehicle(frame).map(|v| Ship { name: v.name.clone(), class: v.class_name.clone() })
}

#[cfg(test)]
mod tests {
    use sc_telemetry_proto::v1::ActorCrewRole;

    use super::*;

    const EVERYTHING: Privacy = Privacy { location: true, vitals: true, crime_stat: true };

    fn flight() -> Vec<TelemetryStreamResponse> {
        crate::mock::frames("TestPilot", 1_798_000_000_000)
    }

    fn tracker(privacy: Privacy) -> Tracker {
        let mut tracker = Tracker::new();
        tracker.set_privacy(privacy);
        tracker
    }

    fn absorb_all(tracker: &mut Tracker, frames: &[TelemetryStreamResponse]) -> Vec<Value> {
        frames.iter().flat_map(|frame| tracker.absorb(frame)).collect()
    }

    /// The status after only this frame, with everything shared.
    fn status_after(frame: &TelemetryStreamResponse) -> Value {
        let mut tracker = tracker(EVERYTHING);
        tracker.absorb(frame);
        tracker.snapshot().unwrap()
    }

    fn state_after(frames: &[TelemetryStreamResponse]) -> &'static str {
        let mut tracker = Tracker::new();
        absorb_all(&mut tracker, frames);
        tracker.state.name()
    }

    #[test]
    fn the_scripted_flight_gives_the_expected_events() {
        let frames = flight();
        let mut tracker = tracker(EVERYTHING);
        let events = absorb_all(&mut tracker, &frames);
        let kinds: Vec<&str> = events.iter().map(|e| e["kind"].as_str().unwrap()).collect();
        let expected = [
            "session_start",
            "spawn",
            "location_change",
            "enter_seat",
            "ship_change",
            "quantum_start",
            "quantum_end",
            "leave_seat",
            "downed",
            "dead",
            "respawn",
            "location_change",
        ];
        assert_eq!(kinds, expected);
        assert_eq!(events[7]["seconds"], 12);
        assert_eq!(tracker.player_name(), Some("TestPilot"));
        assert!(tracker.absorb(frames.last().unwrap()).is_empty(), "a repeated frame adds nothing");
    }

    #[test]
    fn money_never_leaves_the_pc_and_crimestat_only_when_shared() {
        for crime_stat in [true, false] {
            let mut tracker = tracker(Privacy { crime_stat, ..EVERYTHING });
            let mut sent = String::new();
            for frame in &flight() {
                tracker.absorb(frame);
                sent += &tracker.snapshot().unwrap_or_default().to_string();
            }
            for secret in ["123456", "uec"] {
                assert!(!sent.contains(secret), "{secret} in {sent}");
            }
            assert_eq!(sent.contains("crime"), crime_stat);
        }
    }

    #[test]
    fn location_and_health_stay_on_the_pc_unless_shared() {
        let frames = flight();
        let mut tracker = Tracker::new();
        let events = absorb_all(&mut tracker, &frames[..15]);
        let sent = format!("{}{}", json!(events), tracker.snapshot().unwrap());
        assert!(sent.contains("Cutlass"), "ship data is sent");
        for private in [
            "Orison",
            "Crusader",
            "Port Tressler",
            "US East",
            "Bounty",
            "altitude",
            "armistice",
            "heart_rate",
            "oxygen",
        ] {
            assert!(!sent.contains(private), "{private} in {sent}");
        }

        tracker.set_privacy(EVERYTHING);
        let status = tracker.snapshot().unwrap();
        assert_eq!(status["location"], "Stanton > Crusader > Orison");
        assert_eq!(status["jurisdiction"], "Crusader Industries");
        assert_eq!(status["quantum_dest"], "Port Tressler");
        assert_eq!(status["extra"]["shard_name"], "US East 042");
        assert_eq!(status["extra"]["contract_title"], "Bounty: Kill Mid Risk Target");
        assert_eq!(status["extra"]["heart_rate"], 72.0);
        assert!(status["full"]["actor"]["vitals"].is_object());
        assert!(status["full"]["actor"]["state"]["location"].is_object());
    }

    #[test]
    fn a_quantum_jump_is_sent_early_with_time_and_distance() {
        let frames = flight();
        let mut tracker = Tracker::new();
        absorb_all(&mut tracker, &frames[..12]);
        tracker.mark_uploaded();
        tracker.absorb(&frames[12]);
        assert!(tracker.wants_early_upload());
        let extra = &tracker.snapshot().unwrap()["extra"];
        assert_eq!(extra["qt_state"], "traveling");
        assert_eq!(extra["qt_eta_s"], 48.0);
        assert_eq!(extra["qt_dist_m"], 12e9);
    }

    #[test]
    fn a_player_who_spawned_before_the_app_started_is_alive() {
        let frames = flight();
        assert!(frames[8..12].iter().all(|f| f.events.is_none()));
        assert_eq!(state_after(&frames[8..12]), "alive");
        // On foot, no event, health at 0: don't claim that they are alive.
        assert!(frames[35].events.is_none());
        assert_eq!(state_after(&frames[35..36]), "unknown");
    }

    #[test]
    fn downed_ends_with_a_respawn_or_a_revive() {
        let mut frames = flight();
        assert_eq!(state_after(&frames[..33]), "downed");
        assert_eq!(state_after(&frames[..37]), "dead");
        assert_eq!(state_after(&frames), "alive");

        frames.truncate(33);
        let mut revived = frames[32].clone();
        revived.header.as_mut().unwrap().sequence += 1;
        revived.actor.as_mut().unwrap().vitals.as_mut().unwrap().health.as_mut().unwrap().current = 40.0;
        frames.push(revived);
        assert_eq!(state_after(&frames), "alive");
    }

    /// The flight, but the game never reports the respawn.
    fn flight_without_respawn() -> Vec<TelemetryStreamResponse> {
        let mut frames = flight();
        frames[38].events = None;
        frames
    }

    #[test]
    fn a_new_body_ends_a_death_that_has_no_respawn_event() {
        let frames = flight_without_respawn();
        assert_eq!(state_after(&frames[..38]), "dead");
        assert_eq!(state_after(&frames[..39]), "alive");
        let respawns = |frames| {
            let events = absorb_all(&mut Tracker::new(), frames);
            events.iter().filter(|e| e["kind"] == "respawn").count()
        };
        assert_eq!((respawns(&frames), respawns(&flight())), (1, 1));
    }

    #[test]
    fn a_dead_player_whose_health_has_not_dropped_yet_is_dead() {
        let mut frames = flight_without_respawn();
        for (i, health) in [(33, 100.0), (34, 100.0), (35, 0.0), (36, 4.0)] {
            frames[i].actor.as_mut().unwrap().vitals.as_mut().unwrap().health.as_mut().unwrap().current = health;
            assert_eq!(state_after(&frames[..=i]), "dead", "frame {i}");
        }
        assert_eq!(state_after(&frames), "alive");
    }

    #[test]
    fn taking_a_seat_ends_a_death_too() {
        let mut frames = flight_without_respawn();
        frames.truncate(36);
        let mut seated = frames[35].clone();
        seated.header.as_mut().unwrap().sequence += 1;
        seated.events = flight()[6].events.clone();
        frames.push(seated);
        let mut tracker = Tracker::new();
        let kinds: Vec<Value> = absorb_all(&mut tracker, &frames).iter().map(|e| e["kind"].clone()).collect();
        assert_eq!(kinds[kinds.len() - 3..], ["dead", "respawn", "enter_seat"]);
        assert_eq!(tracker.state.name(), "alive");
    }

    #[test]
    fn dead_wins_over_downed_in_the_same_frame() {
        let mut frames = flight();
        let downed = frames[31].events.clone().unwrap().events;
        frames[33].events.as_mut().unwrap().events.extend(downed);
        assert_eq!(state_after(&frames[..34]), "dead");
    }

    #[test]
    fn fuel_only_counts_in_the_pilot_seat_with_engines_on() {
        let frames = flight();
        let has_fuel = |status: &Value| {
            status["extra"].get("hydrogen_fuel").is_some() && status["extra"].get("quantum_fuel").is_some()
        };
        assert!(has_fuel(&status_after(&frames[10])));

        let engines_off = status_after(&frames[27]);
        assert!(!has_fuel(&engines_off));
        assert_eq!(engines_off["extra"]["power_off"], json!(["engines"]));

        let mut passenger = frames[10].clone();
        passenger.actor.as_mut().unwrap().state.as_mut().unwrap().set_crew_role(ActorCrewRole::Crew);
        let status = status_after(&passenger);
        assert_eq!(status["crew_role"], "crew");
        assert!(!has_fuel(&status) && status["extra"].get("speed").is_some());
    }

    #[test]
    fn important_changes_ask_for_an_early_upload() {
        let frames = flight();
        let mut tracker = Tracker::new();
        let mut urgent = Vec::new();
        for (i, frame) in frames.iter().enumerate() {
            tracker.absorb(frame);
            if tracker.wants_early_upload() {
                urgent.push(i);
                tracker.mark_uploaded();
            }
            assert!(!tracker.wants_early_upload());
        }
        // Spawn, seat, a hull that lost 10 points since then, jump, a hull again after 5 more frames, and so on.
        assert_eq!(urgent, [3, 6, 11, 12, 17, 20, 25, 30, 31, 33, 38]);

        // Stepping out into space is no event, only a change in how the player moves.
        let mut eva = frames.last().unwrap().clone();
        eva.header.as_mut().unwrap().sequence += 1;
        eva.actor.as_mut().unwrap().state.as_mut().unwrap().set_locomotion(ActorLocomotionState::Eva);
        tracker.absorb(&eva);
        assert!(tracker.wants_early_upload());
    }

    #[test]
    fn frames_still_count_after_the_game_restarts() {
        let frames = flight();
        let mut tracker = Tracker::new();
        absorb_all(&mut tracker, &frames);
        // A new game counts its frames from the start again. The first ones are from before the player is in game.
        let kinds: Vec<Value> = absorb_all(&mut tracker, &frames[..5]).iter().map(|e| e["kind"].clone()).collect();
        assert_eq!(kinds, ["session_end", "session_start", "spawn"]);
    }

    #[test]
    fn a_game_that_closes_ends_the_session() {
        let frames = flight();
        let mut tracker = Tracker::new();
        absorb_all(&mut tracker, &frames[..15]);
        assert!(tracker.snapshot().is_some());
        let kinds: Vec<Value> = tracker.game_closed().iter().map(|e| e["kind"].clone()).collect();
        assert_eq!(kinds, ["leave_seat", "session_end"]);
        assert_eq!(tracker.snapshot(), None, "the last status is not sent again");
        assert!(tracker.wants_early_upload());
        assert!(tracker.game_closed().is_empty());
    }

    #[test]
    fn a_seat_from_before_the_start_counts_from_the_start() {
        let frames = flight();
        let mut tracker = Tracker::new();
        absorb_all(&mut tracker, &frames[10..21]);
        let last = tracker.finish();
        assert_eq!(
            (&last[0]["ship_class"], &last[0]["seconds"]),
            (&ship_in(&frames[10]).unwrap().class.into(), &json!(5))
        );

        // On foot there is no seat to count.
        let mut tracker = Tracker::new();
        absorb_all(&mut tracker, &frames[4..6]);
        assert!(tracker.finish().is_empty());
    }

    #[test]
    fn seat_time_counts_from_when_sharing_starts() {
        let frames = flight();
        let mut tracker = Tracker::new();
        absorb_all(&mut tracker, &frames[..20]);
        tracker.sharing_starts();
        absorb_all(&mut tracker, &frames[20..26]);
        // Seated since frame 6, but shared since frame 19: 6 frames of half a second.
        assert_eq!(tracker.finish()[0]["seconds"], 3);
        assert!(tracker.finish().is_empty());
    }
}
