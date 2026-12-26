// Every reading that the game sends, in plain words. The test in scripts/page-tests.mjs checks this list against the
// app's own list of fields (docs/telemetry-fields.txt), so nothing is forgotten when the game sends more.
import { h } from './dom.js';
import {
  QUANTUM_WORDS, capital, clock, degrees, masterMode, metres, movingPart, percent, quantumState, ratio, role, seatMode,
  word,
} from './frame.js';
import { panel, quiet, row, rows } from './ui.js';
import { you } from './you.js';

/** The value of a field. Undefined when it is empty, and null when even the part that it belongs to isn't there. */
function read(frame, path) {
  const names = path.split('.');
  const field = names.pop();
  let part = frame;
  for (const name of names) part = part?.[name];
  return part ? part[field] : null;
}

// Each of these turns a value into words. The game leaves out 0, "no" and empty texts, so undefined is one of those.
const yes = (value) => (value ? 'Yes' : 'No');
const on = (value) => (value ? 'On' : 'Off');
const text = (value) => value ?? '';
const share = (value) => `${percent(value ?? 0)}%`;
const number = (unit, digits = 0) => (value) => `${(value ?? 0).toFixed(digits)}${unit}`;
const metresOrNone = (value) => (value === undefined ? '' : metres(value));
const gauge = (value) => (value ? `${percent(ratio(value))}%` : '');
const time = (value) => (value ? new Date(value).toLocaleString() : '');
const name = (value) => text(value?.display_name);
/** The pilot can switch it (`enabled`), and it works right now (`active`). */
const setting = (value) => (value?.active ? 'On' : value?.enabled ? 'Off' : 'Not on this ship');
const LAMPS = {
  NOMINAL: 'Good', OFF: 'Off', MINOR_FLASHING: 'Minor, flashing', MINOR_ON: 'Minor', MAJOR_FLASHING: 'Major, flashing',
  MAJOR_ON: 'Major',
};
const light = (value) => LAMPS[word(value, 'ANNUNCIATOR_STATE')] ?? '';
/** Words from one of the game's own lists: `VEHICLE_TYPE_SPACESHIP` is "Spaceship". */
const oneOf = (start) => (value) => capital(word(value, start).replaceAll('_', ' ').toLowerCase());

const VEHICLE = 'vehicle.state';
const FLIGHT = `${VEHICLE}.flight`;
const PLACE = 'actor.state.location';
const DEBUG = 'game.debug';

/** A line is a name, a field, and how it reads. A function in place of the field gets the whole frame. */
export const READINGS = [
  {
    title: 'Ship',
    lines: [
      ['Name', `${VEHICLE}.name`, text],
      ['Maker', `${VEHICLE}.manufacturer`, text],
      ['Kind', `${VEHICLE}.type`, oneOf('VEHICLE_TYPE')],
      ['Class', `${VEHICLE}.class_name`, text],
      ['Hull', `${VEHICLE}.health`, (value) => (value === undefined ? '' : share(value))],
      ['Shields', `${VEHICLE}.shields.level`, share],
      ['Shield sides', `${VEHICLE}.shields.faces`, (faces = []) => faces.map(share).join(', ')],
      ['Mode', `${VEHICLE}.master_mode.mode`, () => masterMode(you.frame) ?? ''],
      ['Mode is ready', `${VEHICLE}.master_mode.spooled`, yes],
      ['Lights', `${VEHICLE}.lights_enabled`, on],
      ['Doors', `${VEHICLE}.doors.open_state`, oneOf('DOOR_OPEN_STATE')],
      ['Door locks', `${VEHICLE}.doors.lock_state`, oneOf('DOOR_LOCK_STATE')],
    ],
  },
  {
    title: 'Flight',
    lines: [
      ['Speed', `${FLIGHT}.instruments.speed`, number(' m/s')],
      ['Climb', `${FLIGHT}.instruments.vertical_speed_indicator`, number(' m/s', 1)],
      ['Heading', `${FLIGHT}.instruments.heading`, degrees],
      ['Above sea level', `${FLIGHT}.instruments.altitude`, metresOrNone],
      ['Above the ground', `${FLIGHT}.instruments.radar_altitude`, metresOrNone],
      ['Air around the ship', `${FLIGHT}.instruments.atmospheric_density`, number(' kg/m³', 2)],
      ['G-force', `${FLIGHT}.instruments.g_meter.current`, number(' G', 1)],
      ['Highest G-force', `${FLIGHT}.instruments.g_meter.max`, number(' G', 1)],
      ['Hydrogen', `${FLIGHT}.instruments.hydrogen_fuel`, share],
      ['Quantum fuel', `${FLIGHT}.instruments.quantum_fuel`, (value) => (value === undefined ? '' : share(value))],
      ['Boost left', `${FLIGHT}.instruments.boost.reserves`, share],
      ['Boost', `${FLIGHT}.instruments.boost.engaged`, on],
      ['Boost thrust', `${FLIGHT}.instruments.boost.output`, share],
      ['Boost is used up', `${FLIGHT}.instruments.boost.critical`, yes],
      ['Landed', `${FLIGHT}.state.is_landed`, yes],
      ['Landing gear', `${FLIGHT}.state.gear`, () => movingPart(you.frame, 'gear') ?? ''],
      ['VTOL', `${FLIGHT}.state.vtol`, () => movingPart(you.frame, 'vtol') ?? ''],
      ['Wings', `${FLIGHT}.state.transformation`, () => movingPart(you.frame, 'transformation') ?? ''],
    ],
  },
  {
    title: 'Quantum travel',
    lines: [
      ['Drive', `${VEHICLE}.quantum_travel.state`, () => QUANTUM_WORDS[quantumState(you.frame)] ?? ''],
      ['Spooled up', `${VEHICLE}.quantum_travel.spool_ratio`, share],
      ['Lined up', `${VEHICLE}.quantum_travel.calibration_ratio`, share],
      ['Going to', `${VEHICLE}.quantum_travel.destination`, name],
      ['Time left', `${VEHICLE}.quantum_travel.eta_seconds`, (value) => (value ? clock(value) : '')],
      ['Way left', `${VEHICLE}.quantum_travel.remaining_distance_m`, metresOrNone],
    ],
  },
  {
    title: 'Power',
    lines: [
      ['Power plants', `${VEHICLE}.power.powerplants`, on],
      ['Engines', `${VEHICLE}.power.engines`, on],
      ['Weapons', `${VEHICLE}.power.weapons`, on],
      ['Shield generators', `${VEHICLE}.power.shield_generators`, on],
      ['Shield emitters', `${VEHICLE}.power.shield_emitters`, on],
      ['Coolers', `${VEHICLE}.power.coolers`, on],
      ['Life support', `${VEHICLE}.power.life_support`, on],
      ['Gravity', `${VEHICLE}.power.gravity_generators`, on],
      ['Radar', `${VEHICLE}.power.sensors`, on],
    ],
  },
  {
    title: 'Warning lights',
    lines: [
      ['Missile', `${VEHICLE}.annunciators.misl`, light],
      ['Hit', `${VEHICLE}.annunciators.hit`, light],
      ['Close object', `${VEHICLE}.annunciators.prox`, light],
      ['Power', `${VEHICLE}.annunciators.pwr`, light],
      ['Thrusters', `${VEHICLE}.annunciators.thr`, light],
      ['Shields', `${VEHICLE}.annunciators.shld`, light],
      ['Weapons', `${VEHICLE}.annunciators.wpn`, light],
      ['Cooling', `${VEHICLE}.annunciators.cool`, light],
      ['Quantum drive', `${VEHICLE}.annunciators.qdrv`, light],
      ['Radar', `${VEHICLE}.annunciators.radr`, light],
    ],
  },
  {
    title: 'Weapons',
    lines: [
      ['Group', 'weapons.preset_name', text],
      ['Group number', 'weapons.preset_index', (value) => String((value ?? 0) + 1)],
      ['Decoys and noise', 'weapons.countermeasures', countermeasures],
      ['Gimbals locked', 'weapons.settings.gimbals_locked', yes],
      ['Staggered fire', 'weapons.settings.staggered_fire', on],
      ['Lag pips', 'weapons.settings.use_lag_pips', on],
      ['Single pip', 'weapons.settings.use_single_pips', on],
      ['Fading pips', 'weapons.settings.use_fading_pips', on],
      ['Precision lines', 'weapons.settings.precision_lines', on],
      ['Bigger aim view', 'weapons.settings.magnified_ui', on],
      ['Set convergence', 'weapons.settings.fallback_convergence_distance', on],
      ['Turret night vision', 'turret.light_amplification', on],
    ],
    // One line for each gun.
    more: ['weapons.weapons', (guns = []) => guns.map((gun) => [gun.name, gunState(gun)])],
  },
  {
    title: 'Flight settings',
    lines: [
      ['Flight computer', `${FLIGHT}.settings.ifcs_core`, setting],
      ['Coupled', `${FLIGHT}.settings.ifcs_coupled`, setting],
      ['Stability', `${FLIGHT}.settings.ifcs_stability`, setting],
      ['Cruise control', `${FLIGHT}.settings.ifcs_cruise_mode`, setting],
      ['Speed limiter', `${FLIGHT}.settings.ifcs_speed_limiter`, setting],
      ['G-force limit', `${FLIGHT}.settings.ifcs_g_safe`, setting],
      ['No G limit in boost', `${FLIGHT}.settings.ifcs_g_safe_disabled_by_boost`, yes],
      ['Space brake boosts', `${FLIGHT}.settings.ifcs_spacebreak_enables_boost`, yes],
      ['ESP', `${FLIGHT}.settings.ifcs_esp`, setting],
      ['Gravity hold', `${FLIGHT}.settings.ifcs_gravity_compensation`, setting],
      ['Wind hold', `${FLIGHT}.settings.ifcs_wind_compensation`, setting],
      ['Proximity assist', `${FLIGHT}.settings.ifcs_proximity_assist`, setting],
      ['Landing assist', `${FLIGHT}.settings.ifcs_proximity_assist_landing`, setting],
      ['Command mode', `${FLIGHT}.settings.ifcs_command_behaviour`, setting],
      ['Advanced HUD, SCM', `${FLIGHT}.settings.advanced_hud_enabled_scm`, on],
      ['Advanced HUD, NAV', `${FLIGHT}.settings.advanced_hud_enabled_nav`, on],
      ['HUD labels', `${FLIGHT}.settings.advanced_hud_labels`, on],
      ['Flight path', `${FLIGHT}.settings.course_prediction`, on],
      ['Night vision', `${FLIGHT}.settings.flight_light_amplification`, on],
    ],
  },
  {
    title: 'You',
    lines: [
      ['Name', 'actor.state.player_name', text],
      ['You are', 'actor.state.locomotion', oneOf('ACTOR_LOCOMOTION_STATE')],
      ['Role', 'actor.state.crew_role', () => role(you.frame) ?? ''],
      ['Seat', 'actor.state.seat_name', text],
      ['Seat mode', 'actor.state.operator_mode', () => seatMode(you.frame) ?? ''],
      ['Money', 'actor.state.uec_balance', (value) => `${(value ?? 0).toLocaleString()} aUEC`],
      ['CrimeStat', 'actor.state.crime_stat', (value) => String(value ?? 0)],
      ['Place', `${PLACE}.hierarchy`, (places = []) => places.map(name).filter(Boolean).reverse().join(', ')],
      ['Law', `${PLACE}.jurisdiction`, name],
      ['Safe zone', `${PLACE}.armistice_zone`, yes],
    ],
  },
  {
    title: 'Your body',
    lines: [
      ['Health', 'actor.vitals.health', gauge],
      ['Oxygen', 'actor.vitals.oxygen', gauge],
      ['Food', 'actor.vitals.hunger', gauge],
      ['Water', 'actor.vitals.thirst', gauge],
      ['Heart', 'actor.vitals.heart_rate', number(' a minute')],
      ['Body', 'actor.vitals.body_temperature', (value) => (value ? `${Math.round(value.current ?? 0)} °C` : '')],
      ['Drugs', 'actor.vitals.intoxication_level', (value) => ['None', 'A little', 'A lot', 'Overdose'][value ?? 0]],
      ['Gravity', 'actor.vitals.gravity', number(' G', 2)],
      ['Pressure', 'actor.vitals.pressure', number(' atm', 2)],
      ['Outside', 'actor.environment.external_temperature', number(' °C')],
      ['Radiation', 'actor.environment.ambient_radiation_rate', number('', 1)],
      ['Air is good to breathe', 'actor.environment.breathable_atmosphere', yes],
    ],
  },
  {
    // The game sends the contract only when it changes. The app keeps it.
    title: 'Contract',
    lines: [
      ['Contract', 'actor.state.tracked_contract', () => text(you.contract?.title)],
      ['From', 'actor.state.tracked_contract', () => text(you.contract?.giver)],
      ['Do now', 'actor.state.tracked_contract', () => text(you.contract?.objective)],
      ['Steps done', 'actor.state.tracked_contract', () => (you.contract ? contractSteps(you.contract) : '')],
      ['Ends', 'actor.state.tracked_contract', () => time(you.contract?.ends_ms)],
    ],
  },
  {
    title: 'Your PC and the server',
    lines: [
      ['Frames a second', `${DEBUG}.fps`, number('')],
      ['One frame', `${DEBUG}.frame_time_ms`, number(' ms', 1)],
      ['Main thread', `${DEBUG}.main_thread_ms`, number(' ms', 1)],
      ['Render thread', `${DEBUG}.render_thread_ms`, number(' ms', 1)],
      ['Graphics card', `${DEBUG}.gpu_ms`, number(' ms', 1)],
      ['Graphics memory', `${DEBUG}.vram`, graphicsMemory],
      ['Ping', `${DEBUG}.network.ping_ms`, number(' ms')],
      ['Lost on the way', `${DEBUG}.network.packet_loss_percent`, number('%', 1)],
      ['Coming in', `${DEBUG}.network.bits_per_second_in`, speed],
      ['Going out', `${DEBUG}.network.bits_per_second_out`, speed],
      ['Server frames', `${DEBUG}.server.fps`, number(' a second')],
      ['Shortest frame', `${DEBUG}.server.min_frame_time_ms`, number(' ms')],
      ['Longest frame', `${DEBUG}.server.max_frame_time_ms`, number(' ms')],
      ['Slow frames', `${DEBUG}.server.hitch_count`, number('')],
      ['Game server', `${DEBUG}.shard_name`, text],
      ['Universe clock', `${DEBUG}.universe_time_unix_ms`, time],
      ['Game clock', 'header.game_time_unix_ms', time],
      ['The game is', 'game.state', oneOf('GAME_STATE')],
      ['Game mode', 'game.game_mode', text],
      ['Menu open', 'game.menu_open', yes],
    ],
  },
];

/** What this page doesn't show, because it says nothing to a person. */
export const LEFT_OUT = [
  'header.sequence', // counts the frames
  'force_feedback', // shakes joysticks
  'events.events.type', // shown on the Info tab, as "You sat down in ..."
  'actor.state.tracked_contract.revision', // counts changes
  `${DEBUG}.shard_id`, // the name is there
];

export function graphicsMemory(value) {
  return value ? `${((value.used_mb ?? 0) / 1024).toFixed(1)} of ${((value.budget_mb ?? 0) / 1024).toFixed(0)} GB` : '';
}
function speed(value) {
  return `${((value ?? 0) / 1e6).toFixed(2)} Mbit/s`;
}
export function contractSteps({ done, total }) {
  return total ? `${done ?? 0} of ${total}` : '';
}
export function countermeasures(pods = []) {
  const amount = (kind) =>
    pods.filter((pod) => pod.type === `COUNTERMEASURE_TYPE_${kind}`).reduce((sum, pod) => sum + (pod.amount ?? 0), 0);
  return pods.length ? `${amount('DECOY')}, ${amount('NOISE')}` : '';
}
function gunState(gun) {
  const state = gun.ready_to_fire ? 'Ready' : gun.is_powered ? 'Not ready' : 'No power';
  return gun.contained_in_preset ? `${state}, in the group` : state;
}

function section({ title, lines, more }) {
  const list = lines.map(([label, path, show]) => {
    const value = read(you.frame, path);
    return value === null ? null : row(label, show(value));
  });
  if (more) list.push(...more[1](read(you.frame, more[0]) ?? undefined).map(([label, value]) => row(label, value)));
  const isEmpty = !list.some(Boolean);
  return h('div', { class: 'card', key: title }, h('h2', null, title), isEmpty ? quiet('Nothing now.') : rows(...list));
}

/** The whole reading on one screen, for whoever wants to see it all. */
export function allReadings(head) {
  const cards = h('div', { class: 'readings' }, READINGS.map(section));
  return panel({ label: 'All readings' }, head, h('div', { class: 'scroll' }, cards));
}
