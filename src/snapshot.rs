//! The member's current status, as the org's live board shows it.

use sc_telemetry_proto::v1::{
    countermeasures::CountermeasureType, vehicle_annunciator::AnnunciatorState, ActorCrewRole, ActorLocomotionState,
    ActorState, ContractDetails, Gauge, QuantumTravelState, TelemetryStreamResponse, VehicleMasterMode, VehicleState,
    WeaponsFrame,
};
use serde_json::{json, Map, Value};

use crate::privacy::{frame_json, Privacy};
use crate::time;

/// Longest server and contract id that is sent.
const MAX_ID: usize = 80;

pub fn vehicle(frame: &TelemetryStreamResponse) -> Option<&VehicleState> {
    frame.vehicle.as_ref()?.state.as_ref()
}

pub fn actor(frame: &TelemetryStreamResponse) -> Option<&ActorState> {
    frame.actor.as_ref()?.state.as_ref()
}

/// The member's health from 0 to 1. None when the frame doesn't say.
pub fn health(frame: &TelemetryStreamResponse) -> Option<f32> {
    ratio(frame.actor.as_ref()?.vitals.as_ref()?.health.as_ref())
}

/// Where the member is, from big to small: `Stanton > Crusader > Orison`.
pub fn place(frame: &TelemetryStreamResponse) -> Option<String> {
    let location = actor(frame)?.location.as_ref()?;
    let names: Vec<&str> =
        location.hierarchy.iter().map(|l| l.display_name.as_str()).filter(|name| !name.is_empty()).collect();
    (!names.is_empty()).then(|| names.join(" > "))
}

pub fn crew_role(actor: &ActorState) -> Option<&'static str> {
    match actor.crew_role() {
        ActorCrewRole::Pilot => Some("pilot"),
        ActorCrewRole::Gunner => Some("gunner"),
        ActorCrewRole::Crew => Some("crew"),
        ActorCrewRole::Unspecified => None,
    }
}

fn ratio(gauge: Option<&Gauge>) -> Option<f32> {
    let gauge = gauge?;
    (gauge.max > 0.0).then(|| (gauge.current / gauge.max).clamp(0.0, 1.0))
}

/// Builds the status from the newest frame. `state` is alive, downed, dead or unknown.
pub fn build(
    frame: &TelemetryStreamResponse,
    time_ms: i64,
    state: &str,
    contract: Option<&ContractDetails>,
    privacy: Privacy,
) -> Value {
    let vehicle = vehicle(frame);
    let actor = actor(frame);
    let mut status = json!({
        "t": time::iso(time_ms),
        "ship_name": vehicle.map(|v| &v.name),
        "ship_class": vehicle.map(|v| &v.class_name),
        "seat": actor.map(|a| &a.seat_name).filter(|seat| !seat.is_empty()),
        "crew_role": actor.and_then(crew_role),
        "hull": vehicle.and_then(|v| v.health),
        "shields": vehicle.and_then(|v| v.shields.as_ref()).map(|s| s.level),
        "state": state,
    });
    let mut extra = Map::new();
    if let Some(vehicle) = vehicle {
        add_ship(&mut extra, vehicle);
        if fuel_is_readable(frame) {
            add_fuel(&mut extra, vehicle);
        }
    }
    if let Some(weapons) = &frame.weapons {
        add_weapons(&mut extra, weapons);
    }
    if let Some(locomotion) = actor.and_then(|a| locomotion_name(a.locomotion())) {
        extra.insert("locomotion".into(), json!(locomotion));
    }
    if privacy.vitals {
        add_vitals(&mut status, &mut extra, frame);
    }
    if privacy.location {
        add_location(&mut status, &mut extra, frame);
        if let Some(contract) = contract {
            add_contract(&mut extra, contract);
        }
    }
    if privacy.crime_stat {
        // Also when it is 0, so that "none" and "not known" stay apart.
        insert(&mut extra, "crime_stat", actor.map(|a| a.crime_stat));
    }
    status["extra"] = Value::Object(extra);
    if let Some(full) = frame_json(frame, privacy) {
        status["full"] = full;
    }
    status
}

/// Inserts the value when there is one.
fn insert(extra: &mut Map<String, Value>, key: &str, value: Option<impl Into<Value>>) {
    if let Some(value) = value {
        extra.insert(key.to_owned(), value.into());
    }
}

fn locomotion_name(state: ActorLocomotionState) -> Option<&'static str> {
    match state {
        ActorLocomotionState::OnFoot => Some("on_foot"),
        ActorLocomotionState::Eva => Some("eva"),
        ActorLocomotionState::Seated => Some("seated"),
        ActorLocomotionState::Unspecified => None,
    }
}

fn add_ship(extra: &mut Map<String, Value>, ship: &VehicleState) {
    let flight = ship.flight.as_ref();
    if let Some(instruments) = flight.and_then(|f| f.instruments.as_ref()) {
        insert(extra, "speed", Some(instruments.speed));
        insert(extra, "boost_reserves", instruments.boost.map(|b| b.reserves));
    }
    insert(extra, "landed", flight.and_then(|f| f.state.as_ref()).map(|s| s.is_landed));
    let mode = ship.master_mode.and_then(|m| match m.mode() {
        VehicleMasterMode::Navigation => Some("nav"),
        VehicleMasterMode::Scm => Some("scm"),
        VehicleMasterMode::Stealth => Some("stealth"),
        VehicleMasterMode::Unspecified => None,
    });
    insert(extra, "master_mode", mode);
    if let Some(quantum) = &ship.quantum_travel {
        let state = match quantum.state() {
            QuantumTravelState::Off => Some("off"),
            QuantumTravelState::Idle => Some("idle"),
            QuantumTravelState::Aligning => Some("aligning"),
            QuantumTravelState::Traveling => Some("traveling"),
            QuantumTravelState::Cooldown => Some("cooldown"),
            QuantumTravelState::Unspecified => None,
        };
        insert(extra, "qt_state", state);
        insert(extra, "qt_eta_s", quantum.eta_seconds);
        insert(extra, "qt_dist_m", quantum.remaining_distance_m);
    }
    let faces = ship.shields.as_ref().map(|s| &s.faces).filter(|faces| !faces.is_empty());
    insert(extra, "shield_faces", faces.map(|faces| json!(faces)));
    add_warnings(extra, ship);
}

/// The warning lights that are on, and the systems that are powered off.
fn add_warnings(extra: &mut Map<String, Value>, ship: &VehicleState) {
    if let Some(lights) = &ship.annunciators {
        let on = |state: AnnunciatorState| {
            use AnnunciatorState::{MajorFlashing, MajorOn, MinorFlashing, MinorOn};
            matches!(state, MajorFlashing | MajorOn | MinorFlashing | MinorOn)
        };
        let systems = [
            ("power", lights.pwr()),
            ("weapons", lights.wpn()),
            ("thrusters", lights.thr()),
            ("shields", lights.shld()),
            ("cooling", lights.cool()),
            ("quantum", lights.qdrv()),
            ("radar", lights.radr()),
        ];
        let warnings: Vec<&str> = systems.iter().filter(|(_, state)| on(*state)).map(|(name, _)| *name).collect();
        insert(extra, "warnings", Some(warnings));
        insert(extra, "missile_warning", Some(on(lights.misl())));
    }
    if let Some(power) = &ship.power {
        let systems = [
            ("powerplants", power.powerplants),
            ("engines", power.engines),
            ("weapons", power.weapons),
            ("coolers", power.coolers),
            ("life_support", power.life_support),
            ("shields", power.shield_generators),
        ];
        let off: Vec<&str> = systems.iter().filter(|(_, on)| !on).map(|(name, _)| *name).collect();
        insert(extra, "power_off", Some(off));
    }
}

/// The game reports fuel as 0 when it doesn't know it: in other seats, or with the engines off.
fn fuel_is_readable(frame: &TelemetryStreamResponse) -> bool {
    let pilot = actor(frame).is_some_and(|a| a.crew_role() == ActorCrewRole::Pilot);
    let engines_off = vehicle(frame).and_then(|v| v.power).is_some_and(|p| !p.engines);
    pilot && !engines_off
}

fn add_fuel(extra: &mut Map<String, Value>, ship: &VehicleState) {
    if let Some(instruments) = ship.flight.as_ref().and_then(|f| f.instruments.as_ref()) {
        insert(extra, "hydrogen_fuel", Some(instruments.hydrogen_fuel));
        insert(extra, "quantum_fuel", instruments.quantum_fuel);
    }
}

fn add_weapons(extra: &mut Map<String, Value>, weapons: &WeaponsFrame) {
    insert(extra, "weapons_total", Some(weapons.weapons.len()));
    insert(extra, "weapons_ready", Some(weapons.weapons.iter().filter(|w| w.ready_to_fire).count()));
    insert(extra, "weapon_preset", Some(weapons.preset_name.as_str()).filter(|name| !name.is_empty()));
    for countermeasure in &weapons.countermeasures {
        let key = match countermeasure.r#type() {
            CountermeasureType::Decoy => "decoys",
            CountermeasureType::Noise => "noise",
            CountermeasureType::Unspecified => continue,
        };
        insert(extra, key, Some(countermeasure.amount));
    }
}

fn add_vitals(status: &mut Value, extra: &mut Map<String, Value>, frame: &TelemetryStreamResponse) {
    let Some(actor) = &frame.actor else { return };
    status["health"] = json!(health(frame));
    if let Some(vitals) = &actor.vitals {
        status["oxygen"] = json!(ratio(vitals.oxygen.as_ref()));
        insert(extra, "heart_rate", Some(vitals.heart_rate));
        insert(extra, "hunger", ratio(vitals.hunger.as_ref()));
        insert(extra, "thirst", ratio(vitals.thirst.as_ref()));
        insert(extra, "body_temp", vitals.body_temperature.map(|t| t.current));
        insert(extra, "intoxication", Some(vitals.intoxication_level));
    }
    if let Some(environment) = &actor.environment {
        insert(extra, "ext_temp", Some(environment.external_temperature));
        insert(extra, "radiation", Some(environment.ambient_radiation_rate));
        insert(extra, "breathable", Some(environment.breathable_atmosphere));
    }
}

fn add_location(status: &mut Value, extra: &mut Map<String, Value>, frame: &TelemetryStreamResponse) {
    let location = actor(frame).and_then(|a| a.location.as_ref());
    let jurisdiction = location.and_then(|l| l.jurisdiction.as_ref()).map(|j| &j.display_name);
    let ship = vehicle(frame);
    let destination = ship.and_then(|v| v.quantum_travel.as_ref()).and_then(|q| q.destination.as_ref());
    status["location"] = json!(place(frame));
    status["jurisdiction"] = json!(jurisdiction.filter(|name| !name.is_empty()));
    status["quantum_dest"] = json!(destination.map(|d| &d.display_name));
    insert(extra, "armistice", location.map(|l| l.armistice_zone));
    let instruments = ship.and_then(|v| v.flight.as_ref()).and_then(|f| f.instruments.as_ref());
    insert(extra, "altitude", instruments.and_then(|i| i.altitude));
    let (id, name) = server(frame);
    insert(extra, "shard_id", id);
    insert(extra, "shard_name", name);
}

/// The id and the name of the game server (shard). The game only gives them with "Game Telemetry Debug Info" on in its
/// options.
pub fn server(frame: &TelemetryStreamResponse) -> (Option<String>, Option<String>) {
    let debug = frame.game.as_ref().and_then(|game| game.debug.as_ref());
    let part = |text: Option<&String>| text.and_then(|text| short(text));
    debug.map_or((None, None), |debug| (part(debug.shard_id.as_ref()), part(debug.shard_name.as_ref())))
}

fn add_contract(extra: &mut Map<String, Value>, contract: &ContractDetails) {
    insert(extra, "contract_title", Some(contract.title.as_str()));
    insert(extra, "contract_id", short(&contract.contract_id));
    insert(extra, "contract_ends_ms", contract.ends_at_unix_ms);
    insert(extra, "contract_objective", contract.current_objective.as_ref().map(|o| o.text.as_str()));
    insert(extra, "contract_done", Some(contract.objectives_completed));
    insert(extra, "contract_total", Some(contract.objectives_total));
}

/// The text cut to a reasonable length. None when it is empty.
fn short(id: &str) -> Option<String> {
    (!id.is_empty()).then(|| id.chars().take(MAX_ID).collect())
}
