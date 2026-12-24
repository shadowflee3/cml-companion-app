//! A short scripted flight, for the tests and for `run --mock`: spawn at Orison, board a Cutlass Black, make a quantum
//! jump, lose hull, switch the engines off, leave the seat, go down, die, and respawn at Area18.
//! It has values for aUEC and CrimeStat, so that the tests can check that these never leave the PC.

use std::ops::Range;

use sc_telemetry_proto::v1::{
    countermeasures::CountermeasureType, game_event::GameEventType, ActorContract, ActorCrewRole, ActorEnvironment,
    ActorFrame, ActorLocation, ActorLocomotionState, ActorState, ActorVitals, ContractDetails, ContractObjective,
    Countermeasures, EventsFrame, FrameHeader, GameDebugInfo, GameEvent, GameFrame, GameState, Gauge, LocationName,
    QuantumTravelState, TelemetryStreamResponse, VehicleFlight, VehicleFlightInstruments, VehicleFrame,
    VehicleMasterMode, VehicleMasterModeState, VehiclePowerState, VehicleQuantumTravel, VehicleShields, VehicleState,
    WeaponState, WeaponsFrame,
};

pub const FRAME_COUNT: usize = 44;
const FRAME_MS: u32 = 500;
#[cfg(feature = "mock")]
pub const PASSPHRASE: &str = "mock";

// The script, in frames.
const SPAWN: usize = 3;
const SEATED: Range<usize> = 6..30;
const JUMP: Range<usize> = 12..20;
const ENGINES_OFF: usize = 26;
const DOWNED: usize = 31;
const DEAD: usize = 33;
const RESPAWN: usize = 38;

pub fn frames(handle: &str, start_ms: i64) -> Vec<TelemetryStreamResponse> {
    (0..FRAME_COUNT).map(|i| frame(i, handle, start_ms)).collect()
}

fn frame(i: usize, handle: &str, start_ms: i64) -> TelemetryStreamResponse {
    let in_game = i >= SPAWN;
    let seated = SEATED.contains(&i);
    TelemetryStreamResponse {
        header: Some(FrameHeader {
            sequence: 1000 + i as u64,
            game_time_unix_ms: start_ms + i as i64 * i64::from(FRAME_MS),
        }),
        game: Some(game(in_game)),
        vehicle: seated.then(|| VehicleFrame { state: Some(ship(i)) }),
        weapons: seated.then(|| weapons(i)),
        actor: in_game.then(|| actor(i, seated, handle)),
        events: event(i).map(|e| EventsFrame { events: vec![GameEvent { r#type: e.into() }] }),
        ..Default::default()
    }
}

fn event(i: usize) -> Option<GameEventType> {
    match i {
        SPAWN => Some(GameEventType::ActorSpawn),
        DOWNED => Some(GameEventType::ActorDowned),
        DEAD => Some(GameEventType::ActorDead),
        RESPAWN => Some(GameEventType::ActorRespawn),
        _ if i == SEATED.start => Some(GameEventType::ActorEnterSeat),
        _ if i == SEATED.end => Some(GameEventType::ActorLeaveSeat),
        _ => None,
    }
}

fn game(in_game: bool) -> GameFrame {
    let state = if in_game { GameState::InGame } else { GameState::Loading };
    // The game sends this part with "Game Telemetry Debug Info" on.
    let debug = GameDebugInfo {
        shard_id: Some("pub_use1b_mock_042".into()),
        shard_name: Some("US East 042".into()),
        ..Default::default()
    };
    GameFrame { state: state.into(), game_mode: "SC_Default".into(), debug: Some(debug), ..Default::default() }
}

fn ship(i: usize) -> VehicleState {
    let seated_for = (i - SEATED.start) as f32;
    let instruments = VehicleFlightInstruments {
        speed: 180.0,
        hydrogen_fuel: 0.9 - seated_for * 0.02,
        quantum_fuel: Some(if i < JUMP.end { 0.8 } else { 0.5 }),
        ..Default::default()
    };
    VehicleState {
        name: "Drake Cutlass Black".into(),
        class_name: "DRAK_Cutlass_Black".into(),
        manufacturer: "Drake Interplanetary".into(),
        health: Some(1.0 - seated_for * 0.024),
        shields: Some(VehicleShields { level: 1.0 - (i % 5) as f32 * 0.1, faces: vec![0.9, 0.7, 0.8, 0.8] }),
        flight: Some(VehicleFlight { instruments: Some(instruments), ..Default::default() }),
        power: Some(VehiclePowerState {
            powerplants: true,
            engines: i < ENGINES_OFF,
            weapons: true,
            coolers: true,
            life_support: true,
            gravity_generators: true,
            sensors: true,
            shield_generators: true,
            shield_emitters: true,
        }),
        master_mode: Some(VehicleMasterModeState { mode: VehicleMasterMode::Scm.into(), spooled: true }),
        quantum_travel: Some(quantum(i)),
        ..Default::default()
    }
}

fn quantum(i: usize) -> VehicleQuantumTravel {
    if !JUMP.contains(&i) {
        return VehicleQuantumTravel { state: QuantumTravelState::Idle.into(), ..Default::default() };
    }
    let frames_left = (JUMP.end - i) as f32;
    VehicleQuantumTravel {
        state: QuantumTravelState::Traveling.into(),
        destination: Some(place("Port Tressler")),
        eta_seconds: Some(frames_left * 6.0),
        remaining_distance_m: Some(f64::from(frames_left) * 1.5e9),
        ..Default::default()
    }
}

fn weapons(i: usize) -> WeaponsFrame {
    let gun = |ready| WeaponState {
        name: "CF-337 Panther".into(),
        is_powered: true,
        ready_to_fire: ready,
        contained_in_preset: true,
    };
    WeaponsFrame {
        preset_name: "All Weapons".into(),
        weapons: vec![gun(true), gun(i < 25)],
        countermeasures: vec![
            Countermeasures { r#type: CountermeasureType::Decoy.into(), amount: 12 },
            Countermeasures { r#type: CountermeasureType::Noise.into(), amount: 4 },
        ],
        ..Default::default()
    }
}

fn actor(i: usize, seated: bool, handle: &str) -> ActorFrame {
    let state = ActorState {
        locomotion: if seated { ActorLocomotionState::Seated } else { ActorLocomotionState::OnFoot }.into(),
        crew_role: if seated { ActorCrewRole::Pilot } else { ActorCrewRole::Unspecified }.into(),
        seat_name: if seated { "Pilot seat" } else { "" }.into(),
        uec_balance: 123_456,
        crime_stat: 2,
        player_name: handle.to_owned(),
        location: Some(location(i)),
        tracked_contract: Some(contract(i)),
        ..Default::default()
    };
    let environment =
        ActorEnvironment { external_temperature: 21.0, ambient_radiation_rate: 0.0, breathable_atmosphere: true };
    ActorFrame { vitals: Some(vitals(i)), state: Some(state), environment: Some(environment) }
}

fn vitals(i: usize) -> ActorVitals {
    let health = match i {
        DOWNED..DEAD => 10.0,
        DEAD..RESPAWN => 0.0,
        _ => 100.0,
    };
    let percent = |current| Some(Gauge { current, max: 100.0 });
    ActorVitals {
        health: percent(health),
        oxygen: percent(98.0),
        hunger: percent(80.0),
        thirst: percent(60.0),
        body_temperature: Some(Gauge { current: 37.0, max: 42.0 }),
        heart_rate: 72.0,
        ..Default::default()
    }
}

fn place(name: &str) -> LocationName {
    LocationName { id: name.to_lowercase().replace(' ', "_"), display_name: name.to_owned() }
}

fn location(i: usize) -> ActorLocation {
    let (places, jurisdiction) = if i < RESPAWN {
        (["Stanton", "Crusader", "Orison"], "Crusader Industries")
    } else {
        (["Stanton", "ArcCorp", "Area18"], "ArcCorp")
    };
    ActorLocation {
        hierarchy: places.map(place).to_vec(),
        jurisdiction: Some(place(jurisdiction)),
        armistice_zone: i < SEATED.start,
    }
}

fn contract(i: usize) -> ActorContract {
    // The game only sends the details when they change.
    let details = (i == 4).then(|| ContractDetails {
        title: "Bounty: Kill Mid Risk Target".into(),
        current_objective: Some(ContractObjective { text: "Eliminate the target".into() }),
        objectives_completed: 0,
        objectives_total: 1,
        ..Default::default()
    });
    ActorContract { revision: 1, details }
}

/// The game stand-in from CIG's SDK. It listens on this PC only.
#[cfg(feature = "mock")]
pub async fn start(handle: &str) -> sc_telemetry_mock::MockServer {
    sc_telemetry_mock::MockServer::builder()
        .frames(frames(handle, crate::time::now_ms()))
        .interval(std::time::Duration::from_millis(FRAME_MS.into()))
        .passphrase(PASSPHRASE)
        .start()
        .await
}
