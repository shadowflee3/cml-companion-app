//! A short scripted flight for testing without the game: spawn at Orison, board a Cutlass Black,
//! quantum travel, take hull damage, power the engines down, leave the seat, get downed, die and
//! respawn at Area18.
//! Values such as aUEC and CrimeStat are set so tests can check that they never leave the PC.

use sc_telemetry_proto::v1::{
    countermeasures::CountermeasureType, game_event::GameEventType, ActorContract, ActorCrewRole, ActorEnvironment, ActorFrame,
    ActorLocation, ActorLocomotionState, ActorState, ActorVitals, ContractDetails, ContractObjective, Countermeasures,
    EventsFrame, FrameHeader, GameEvent, GameDebugInfo, GameFrame, GameState, Gauge, LocationName, QuantumTravelState, TelemetryStreamResponse,
    VehicleFlight, VehicleFlightInstruments, VehicleFrame, VehicleMasterMode, VehicleMasterModeState, VehicleQuantumTravel,
    VehiclePowerState, VehicleShields, VehicleState, WeaponState, WeaponsFrame,
};

pub const FRAME_COUNT: usize = 44;
const STEP_MS: i64 = 500;

fn name(s: &str) -> LocationName {
    LocationName { id: s.to_lowercase().replace(' ', "_"), display_name: s.to_owned() }
}

pub fn frames(handle: &str, start_ms: i64) -> Vec<TelemetryStreamResponse> {
    (0..FRAME_COUNT)
        .map(|i| {
            let t = start_ms + i as i64 * STEP_MS;
            let in_game = i >= 3;
            let seated = (6..30).contains(&i);
            let ev = match i {
                3 => Some(GameEventType::ActorSpawn),
                6 => Some(GameEventType::ActorEnterSeat),
                30 => Some(GameEventType::ActorLeaveSeat),
                31 => Some(GameEventType::ActorDowned),
                33 => Some(GameEventType::ActorDead),
                38 => Some(GameEventType::ActorRespawn),
                _ => None,
            };
            let hp = if i < 31 { 100.0 } else if i < 33 { 10.0 } else if i < 38 { 0.0 } else { 100.0 };
            let (hier, jur) = if i < 38 {
                (vec![name("Stanton"), name("Crusader"), name("Orison")], name("Crusader Industries"))
            } else {
                (vec![name("Stanton"), name("ArcCorp"), name("Area18")], name("ArcCorp"))
            };
            let vehicle = seated.then(|| VehicleFrame {
                state: Some(VehicleState {
                    name: "Drake Cutlass Black".into(),
                    class_name: "DRAK_Cutlass_Black".into(),
                    manufacturer: "Drake Interplanetary".into(),
                    health: Some((1.0 - (i as f32 - 6.0) * 0.024).clamp(0.0, 1.0)),
                    shields: Some(VehicleShields { level: 1.0 - (i % 5) as f32 * 0.1, faces: vec![0.9, 0.7, 0.8, 0.8] }),
                    flight: Some(VehicleFlight {
                        instruments: Some(VehicleFlightInstruments {
                            speed: 180.0,
                            hydrogen_fuel: 0.9 - (i as f32 - 6.0) * 0.02,
                            quantum_fuel: Some(0.8 - if i >= 20 { 0.3 } else { 0.0 }),
                            ..Default::default()
                        }),
                        ..Default::default()
                    }),
                    // Engines off for the last seconds in the seat (fuel then reads 0 in the game).
                    power: Some(VehiclePowerState {
                        powerplants: true,
                        engines: i < 26,
                        weapons: true,
                        coolers: true,
                        life_support: true,
                        gravity_generators: true,
                        sensors: true,
                        shield_generators: true,
                        shield_emitters: true,
                    }),
                    master_mode: Some(VehicleMasterModeState { mode: VehicleMasterMode::Scm as i32, spooled: true }),
                    quantum_travel: Some(VehicleQuantumTravel {
                        state: if (12..20).contains(&i) { QuantumTravelState::Traveling as i32 } else { QuantumTravelState::Idle as i32 },
                        destination: (12..20).contains(&i).then(|| name("Port Tressler")),
                        eta_seconds: (12..20).contains(&i).then(|| (20 - i) as f32 * 6.0),
                        remaining_distance_m: (12..20).contains(&i).then(|| (20 - i) as f64 * 1.5e9),
                        ..Default::default()
                    }),
                    ..Default::default()
                }),
            });
            TelemetryStreamResponse {
                header: Some(FrameHeader { sequence: 1000 + i as u64, game_time_unix_ms: t }),
                game: Some(GameFrame {
                    state: if in_game { GameState::InGame as i32 } else { GameState::Loading as i32 },
                    game_mode: "SC_Default".into(),
                    // As sent with "Game Telemetry Debug Info" on.
                    debug: Some(GameDebugInfo { shard_id: Some("pub_use1b_mock_042".into()), shard_name: Some("US East 042".into()), ..Default::default() }),
                    ..Default::default()
                }),
                actor: in_game.then(|| ActorFrame {
                    vitals: Some(ActorVitals {
                        health: Some(Gauge { current: hp, max: 100.0 }),
                        oxygen: Some(Gauge { current: 98.0, max: 100.0 }),
                        heart_rate: 72.0,
                        hunger: Some(Gauge { current: 80.0, max: 100.0 }),
                        thirst: Some(Gauge { current: 60.0, max: 100.0 }),
                        body_temperature: Some(Gauge { current: 37.0, max: 42.0 }),
                        ..Default::default()
                    }),
                    environment: Some(ActorEnvironment { external_temperature: 21.0, ambient_radiation_rate: 0.0, breathable_atmosphere: true }),
                    state: Some(ActorState {
                        locomotion: if seated { ActorLocomotionState::Seated as i32 } else { ActorLocomotionState::OnFoot as i32 },
                        crew_role: if seated { ActorCrewRole::Pilot as i32 } else { 0 },
                        seat_name: if seated { "Pilot seat".into() } else { String::new() },
                        uec_balance: 123_456,
                        crime_stat: 2,
                        player_name: handle.to_owned(),
                        location: Some(ActorLocation { hierarchy: hier, jurisdiction: Some(jur), armistice_zone: i < 6 }),
                        tracked_contract: Some(ActorContract {
                            revision: 1,
                            details: (i == 4).then(|| ContractDetails {
                                title: "Bounty: Kill Mid Risk Target".into(),
                                current_objective: Some(ContractObjective { text: "Eliminate the target".into() }),
                                objectives_completed: 0,
                                objectives_total: 1,
                                ..Default::default()
                            }),
                        }),
                        ..Default::default()
                    }),
                    ..Default::default()
                }),
                vehicle,
                weapons: seated.then(|| WeaponsFrame {
                    preset_name: "All Weapons".into(),
                    weapons: vec![
                        WeaponState { name: "CF-337 Panther".into(), is_powered: true, ready_to_fire: true, contained_in_preset: true },
                        WeaponState { name: "CF-337 Panther".into(), is_powered: true, ready_to_fire: i < 25, contained_in_preset: true },
                    ],
                    countermeasures: vec![
                        Countermeasures { r#type: CountermeasureType::Decoy as i32, amount: 12 },
                        Countermeasures { r#type: CountermeasureType::Noise as i32, amount: 4 },
                    ],
                    ..Default::default()
                }),
                events: ev.map(|e| EventsFrame { events: vec![GameEvent { r#type: e as i32 }] }),
                ..Default::default()
            }
        })
        .collect()
}

#[cfg(feature = "mock")]
pub async fn start(handle: &str) -> sc_telemetry_mock::MockServer {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
    sc_telemetry_mock::MockServer::builder()
        .frames(frames(handle, now))
        .interval(std::time::Duration::from_millis(STEP_MS as u64))
        .passphrase("mock")
        .start()
        .await
}
