// The buttons. `action` is the game's own name for what a button does. The game has a list of what may be pressed, and
// the app has a shorter one (actions.rs). `on` and `now` are read back from the game, so a lit button is what the ship
// really does, not what was pressed.
import { QUANTUM_WORDS, capital, masterMode, movingPart, quantumState, role, seatMode, ship } from './frame.js';

// Each of these gives a function that reads a frame. It answers true, false, or null when the game doesn't say.
const setting = (name) => (frame) => {
  const settings = ship(frame)?.flight?.settings;
  return settings ? settings[name]?.active === true : null;
};
const power = (name) => (frame) => {
  const systems = ship(frame)?.power;
  return systems ? systems[name] === true : null;
};
const aim = (name) => (frame) => {
  const settings = frame?.weapons?.settings;
  return settings ? settings[name] === true : null;
};
const door = (name, state) => (frame) => {
  const doors = ship(frame)?.doors;
  return doors?.[name] ? doors[name] === state : null;
};
const isOut = (name) => (frame) => {
  const place = movingPart(frame, name);
  return place && place !== 'In';
};
const inMaster = (mode) => (frame) => (ship(frame) ? masterMode(frame) === mode : null);
const inSeat = (mode) => (frame) => (ship(frame) ? seatMode(frame) === mode : null);
const not = (read) => (frame) => {
  const value = read(frame);
  return value === null ? null : !value;
};
const say = (read, yes, no) => (frame) => {
  const value = read(frame);
  return value === null ? null : value ? yes : no;
};
const where = (name) => (frame) => movingPart(frame, name);

const isOpen = door('open_state', 'DOOR_OPEN_STATE_OPENED');
const isLocked = door('lock_state', 'DOOR_LOCK_STATE_LOCKED');
const lights = (frame) => (ship(frame) ? ship(frame).lights_enabled === true : null);
const nightVision = (frame) => {
  const settings = ship(frame)?.flight?.settings;
  if (!settings && !frame?.turret) return null;
  return settings?.flight_light_amplification === true || frame.turret?.light_amplification === true;
};
const advancedHud = (frame) => {
  const settings = ship(frame)?.flight?.settings;
  const mode = masterMode(frame) === 'NAV' ? 'nav' : 'scm';
  return settings ? settings[`advanced_hud_enabled_${mode}`] === true : null;
};
const isJumping = (frame) => {
  const state = quantumState(frame);
  return state ? state === 'ALIGNING' || state === 'TRAVELING' : null;
};

/**
 * `sure` asks for a second tap, because one wrong touch can hurt. `hold` is how long the game's key is held, in
 * milliseconds.
 */
export const GROUPS = [
  {
    name: 'Flight',
    list: [
      { action: 'v_flightready', label: 'Flight ready' },
      { action: 'v_toggle_landing_system', label: 'Landing gear', on: isOut('gear'), now: where('gear') },
      { action: 'v_master_mode_set_scm', label: 'SCM mode', on: inMaster('SCM') },
      { action: 'v_master_mode_set_nav', label: 'NAV mode', on: inMaster('NAV') },
      { action: 'v_lights', label: 'Lights', on: lights },
      { action: 'v_vtol_toggle', label: 'VTOL', on: isOut('vtol'), now: where('vtol') },
      { action: 'v_transform_cycle', label: 'Wings', on: isOut('transformation'), now: where('transformation') },
      { action: 'v_ifcs_vector_decoupling_toggle', label: 'Decoupled', on: not(setting('ifcs_coupled')) },
      { action: 'v_ifcs_throttle_swap_mode', label: 'Cruise control', on: setting('ifcs_cruise_mode') },
      { action: 'v_ifcs_toggle_gforce_safety', label: 'G-force limit', on: setting('ifcs_g_safe') },
      { action: 'v_ifcs_speed_limiter_toggle', label: 'Speed limiter', on: setting('ifcs_speed_limiter') },
      { action: 'v_ifcs_speed_limiter_up', label: 'Limit up' },
      { action: 'v_ifcs_speed_limiter_down', label: 'Limit down' },
      { action: 'v_ifcs_gravity_compensation_toggle', label: 'Gravity hold', on: setting('ifcs_gravity_compensation') },
      { action: 'v_ifcs_wind_compensation_toggle', label: 'Wind hold', on: setting('ifcs_wind_compensation') },
      { action: 'v_ifcs_proximity_assist_toggle', label: 'Proximity assist', on: setting('ifcs_proximity_assist') },
      { action: 'v_ifcs_stability_toggle', label: 'Stability', on: setting('ifcs_stability') },
      { action: 'v_ifcs_toggle_esp', label: 'ESP', on: setting('ifcs_esp') },
      { action: 'v_ifcs_command_toggle', label: 'Command mode', on: setting('ifcs_command_behaviour') },
      { action: 'v_ifcs_core_toggle', label: 'Flight computer', on: setting('ifcs_core'), sure: true },
      { action: 'v_flight_advanced_hud_toggle', label: 'Advanced HUD', on: advancedHud },
      { action: 'v_light_amplification_toggle', label: 'Night vision', on: nightVision },
      { action: 'v_ifcs_reset_gmeter_max', label: 'Reset max G' },
    ],
  },
  {
    name: 'Travel',
    list: [
      {
        action: 'v_toggle_qdrive_engagement',
        label: 'Quantum jump',
        on: isJumping,
        now: (frame) => QUANTUM_WORDS[quantumState(frame)] ?? null,
      },
      { action: 'v_starmap', label: 'Star map' },
      { action: 'v_atc_request', label: 'Ask to land' },
      { action: 'v_atc_loading_area_request', label: 'Loading area' },
      { action: 'v_toggle_docking_request', label: 'Ask to dock' },
      { action: 'v_target_hail', label: 'Hail target' },
    ],
  },
  {
    name: 'Power and doors',
    list: [
      { action: 'v_power_toggle', label: 'All power', on: power('powerplants'), sure: true },
      { action: 'v_power_toggle_thrusters', label: 'Thrusters', on: power('engines'), sure: true },
      { action: 'v_power_toggle_shields', label: 'Shields', on: power('shield_generators'), sure: true },
      { action: 'v_power_toggle_weapons', label: 'Weapon power', on: power('weapons') },
      { action: 'v_toggle_all_doors', label: 'All doors', on: isOpen, now: say(isOpen, 'Open', 'Closed'), sure: true },
      { action: 'v_open_all_doors', label: 'Open doors', sure: true },
      { action: 'v_close_all_doors', label: 'Close doors' },
      { action: 'v_toggle_all_doorlocks', label: 'Door locks', on: isLocked, now: say(isLocked, 'Locked', 'Unlocked') },
      { action: 'v_lock_all_doors', label: 'Lock doors' },
      { action: 'v_unlock_all_doors', label: 'Unlock doors' },
      { action: 'v_toggle_all_portlocks', label: 'Port locks' },
      { action: 'v_lock_all_ports', label: 'Lock ports' },
      { action: 'v_unlock_all_ports', label: 'Unlock ports' },
    ],
  },
  {
    name: 'Seat and scan',
    list: [
      { action: 'v_set_flight_mode', label: 'Flight', on: inSeat('Flying') },
      { action: 'v_set_guns_mode', label: 'Guns', on: inSeat('Guns') },
      { action: 'v_set_scan_mode', label: 'Scanning', on: inSeat('Scanning') },
      { action: 'v_set_quantum_mode', label: 'Quantum', on: inSeat('Quantum') },
      { action: 'v_set_mining_mode', label: 'Mining', on: inSeat('Mining') },
      { action: 'v_set_salvage_mode', label: 'Salvage', on: inSeat('Salvage') },
      { action: 'v_set_refuel_mode', label: 'Refuelling', on: inSeat('Refuelling') },
      { action: 'v_operator_mode_cycle_back', label: 'Mode before' },
      { action: 'v_operator_mode_cycle_forward', label: 'Next mode' },
      { action: 'v_invoke_ping', label: 'Ping' },
      { action: 'v_scanning_trigger_scan', label: 'Scan', hold: 1500 },
      { action: 'v_inc_scan_focus_level', label: 'Focus in' },
      { action: 'v_dec_scan_focus_level', label: 'Focus out' },
      { action: 'v_enter_remote_turret_1', label: 'Turret 1' },
      { action: 'v_enter_remote_turret_2', label: 'Turret 2' },
      { action: 'v_enter_remote_turret_3', label: 'Turret 3' },
    ],
  },
  {
    name: 'Weapons',
    list: [
      {
        action: 'v_weapon_gimbals_state_toggle',
        label: 'Gimbals',
        on: not(aim('gimbals_locked')),
        now: say(aim('gimbals_locked'), 'Locked', 'Free'),
      },
      { action: 'v_weapon_staggered_fire_toggle', label: 'Staggered fire', on: aim('staggered_fire') },
      {
        action: 'v_weapon_pip_toggle_lead_lag',
        label: 'Aim pip',
        on: aim('use_lag_pips'),
        now: say(aim('use_lag_pips'), 'Lag', 'Lead'),
      },
      { action: 'v_weapon_pip_combination_type_toggle', label: 'Single pip', on: aim('use_single_pips') },
      { action: 'v_weapon_pip_prec_line_toggle', label: 'Precision lines', on: aim('precision_lines') },
      { action: 'v_weapon_pip_fade_toggle', label: 'Fading pip', on: aim('use_fading_pips') },
      { action: 'v_weapon_ui_scale_toggle', label: 'Bigger aim view', on: aim('magnified_ui') },
    ],
  },
  {
    name: 'Mining',
    list: [
      { action: 'v_toggle_mining_laser_type', label: 'Laser type' },
      { action: 'v_mining_use_consumable1', label: 'Consumable 1' },
      { action: 'v_mining_use_consumable2', label: 'Consumable 2' },
      { action: 'v_mining_use_consumable3', label: 'Consumable 3' },
      { action: 'v_mining_use_permanent_modifier', label: 'Module' },
    ],
  },
  {
    name: 'Salvage',
    list: [
      { action: 'v_salvage_toggle_gimbal_mode', label: 'Gimbal' },
      { action: 'v_salvage_reset_gimbal', label: 'Centre gimbal' },
      { action: 'v_salvage_focus_all_heads', label: 'All heads' },
      { action: 'v_salvage_focus_left', label: 'Left head' },
      { action: 'v_salvage_focus_right', label: 'Right head' },
      { action: 'v_salvage_focus_fracture', label: 'Fracture' },
      { action: 'v_salvage_focus_disintegrate', label: 'Disintegrate' },
      { action: 'v_salvage_increase_beam_spacing', label: 'Beams wider' },
      { action: 'v_salvage_decrease_beam_spacing', label: 'Beams closer' },
      { action: 'v_salvage_toggle_beam_spacing_axis', label: 'Beam direction' },
      { action: 'v_salvage_cycle_modifiers_focused', label: 'Next module' },
      { action: 'v_salvage_cycle_modifiers_left', label: 'Left module' },
      { action: 'v_salvage_cycle_modifiers_right', label: 'Right module' },
      { action: 'v_salvage_cycle_modifiers_structural', label: 'Hull module' },
      { action: 'tractor_beam_vehicle_increase_distance', label: 'Tractor out' },
      { action: 'tractor_beam_vehicle_decrease_distance', label: 'Tractor in' },
    ],
  },
  {
    name: 'Me',
    list: [
      { action: 'mobiglas', label: 'mobiGlas' },
      { action: 'pc_pit_inventory', label: 'Inventory' },
      { action: 'toggle_flashlight', label: 'Flashlight' },
      { action: 'visor_wipe', label: 'Wipe visor' },
      { action: 'toggleEquipHelmet', label: 'Helmet on or off', sure: true },
    ],
  },
  { name: 'Emotes', list: emotes() },
];

function emotes() {
  const names =
    'wave salute greet agree disagree cheer clap laugh dance point come wait sit bow flex taunt launch attention ' +
    'atease angry bored blah burp chicken cry failure flirt gasp gloat rude sleep smell threaten whistle';
  const plain = {
    agree: 'Yes', disagree: 'No', come: 'Come here', atease: 'At ease', failure: 'Fail', launch: 'Launch it',
  };
  return names.split(' ').map((name) => ({ action: `emote_${name}`, label: plain[name] ?? capital(name) }));
}

export const CONTROLS = new Map(GROUPS.flatMap((group) => group.list.map((control) => [control.action, control])));

const QUICK = [
  'v_flightready', 'v_toggle_landing_system', 'v_lights', 'v_atc_request', 'v_master_mode_set_scm',
  'v_master_mode_set_nav', 'v_toggle_qdrive_engagement', 'v_starmap', 'v_ifcs_vector_decoupling_toggle',
  'v_power_toggle_weapons', 'v_invoke_ping', 'mobiglas',
];

/** Ships with a job of their own, by name. The buttons for that job come first in them. */
const JOBS = [
  {
    group: 'Mining',
    ships: /mole|prospector|golem|\broc\b|_roc|orion|arrastra/i,
    quick: [
      'v_set_mining_mode', 'v_toggle_mining_laser_type', 'v_mining_use_consumable1', 'v_mining_use_consumable2',
      'v_mining_use_consumable3', 'v_mining_use_permanent_modifier',
    ],
  },
  {
    group: 'Salvage',
    ships: /vulture|reclaimer|fortune|salvation/i,
    quick: [
      'v_set_salvage_mode', 'v_salvage_toggle_gimbal_mode', 'v_salvage_focus_all_heads', 'v_salvage_focus_fracture',
      'v_salvage_focus_disintegrate',
    ],
  },
];

/** What is in Quick until you change it. */
export function quickFor(shipName) {
  return [...(JOBS.find((job) => job.ships.test(shipName))?.quick ?? []), ...QUICK];
}

/** The kinds of buttons, in the order that fits: what this ship is for first, what it can't do last. */
export function groupsFor(shipName, onFoot) {
  const job = JOBS.find((each) => each.ships.test(shipName))?.group;
  const last = JOBS.map((each) => each.group).filter((group) => group !== job);
  const rest = GROUPS.map((group) => group.name).filter((name) => name !== job && !last.includes(name));
  const all = ['Quick', ...(job ? [job] : []), ...rest, ...last];
  return onFoot ? ['Me', 'Emotes', ...all.filter((name) => name !== 'Me' && name !== 'Emotes')] : all;
}

/** Whether there is any use in showing a button: the game offers it, and the ship has the part it moves. */
export function isOffered(actions, frame, action) {
  if (actions.size && !actions.has(action)) return false;
  const parts = role(frame) === 'Pilot' ? ship(frame)?.flight?.state : null;
  if (parts && action === 'v_vtol_toggle') return Boolean(parts.vtol);
  if (parts && action === 'v_transform_cycle') return Boolean(parts.transformation);
  return true;
}

/** The few buttons on the Op tab. The game has no button that moves power around, so power is on or off. */
export const AT_HAND = {
  ship: [
    {
      name: 'Flight',
      list: [
        'v_toggle_landing_system', 'v_lights', 'v_toggle_qdrive_engagement', 'v_master_mode_set_scm',
        'v_master_mode_set_nav', 'v_ifcs_vector_decoupling_toggle',
      ],
    },
    { name: 'Power', list: ['v_power_toggle_weapons', 'v_power_toggle_thrusters', 'v_power_toggle_shields'] },
    {
      name: 'Aim',
      list: ['v_weapon_pip_toggle_lead_lag', 'v_weapon_pip_combination_type_toggle', 'v_weapon_gimbals_state_toggle'],
    },
  ],
  body: [
    {
      name: 'Gear',
      list: ['mobiglas', 'pc_pit_inventory', 'v_starmap', 'toggle_flashlight', 'toggleEquipHelmet', 'visor_wipe'],
    },
    {
      name: 'Signs',
      list: ['emote_wave', 'emote_salute', 'emote_point', 'emote_come', 'emote_agree', 'emote_disagree'],
    },
  ],
};

/** What you read after a press that didn't work, by the word that the app gives. */
export const ANSWERS = {
  not_now: 'The game can’t do that now. You may need another seat or mode.',
  blocked: 'The game blocked it. Close the menu, or wait until the scene is over.',
  rate_limited: 'Too fast. Tap again.',
  actions_off: 'In the game options, set Game Telemetry Actions to Yes.',
  not_connected: 'The app isn’t connected to the game.',
  not_offered: 'This version of the game doesn’t have that button.',
  not_allowed: 'The app doesn’t allow that button.',
  no_touch: 'Tap the button itself.',
  no_answer: 'The app didn’t answer. Is it still running?',
  failed: 'That didn’t work. Try again.',
};
