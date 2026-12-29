// The state of each system of the ship, from the game's own readings.
// The game says whether a system has power, and has a warning light for most of them. It says nothing about a single
// part: not which cooler, and not how damaged. So all parts of a system have the same color.
// A warning light isn't the same as damage: the lights for weapons and thrusters are often on in a ship with a whole
// hull. So the page says "warning", never "damaged".
import { QUANTUM_WORDS, hydrogen, lamp, percent, quantumState, ship } from './frame.js';

/**
 * `power` is the switch that the game reports, `lamp` its warning light, `actions` the buttons that belong to it.
 * `side` is where its label goes. The ship points to the right at first, so what sits at the back is on the left.
 */
export const SYSTEMS = [
  {
    name: 'quantum',
    label: 'Quantum drive',
    side: 'left',
    lamp: 'qdrv',
    actions: ['v_toggle_qdrive_engagement', 'v_master_mode_set_nav'],
  },
  { name: 'power', label: 'Power plant', side: 'left', power: 'powerplants', lamp: 'pwr', actions: ['v_power_toggle'] },
  { name: 'cooling', label: 'Coolers', side: 'left', power: 'coolers', lamp: 'cool', actions: [] },
  { name: 'fuel', label: 'Fuel', side: 'left', actions: [] },
  {
    name: 'thrusters',
    label: 'Thrusters',
    side: 'left',
    power: 'engines',
    lamp: 'thr',
    actions: ['v_power_toggle_thrusters', 'v_vtol_toggle', 'v_ifcs_vector_decoupling_toggle'],
  },
  {
    name: 'weapons',
    label: 'Weapons',
    side: 'right',
    power: 'weapons',
    lamp: 'wpn',
    actions: ['v_power_toggle_weapons', 'v_weapon_gimbals_state_toggle', 'v_weapon_staggered_fire_toggle'],
  },
  {
    name: 'shields',
    label: 'Shields',
    side: 'right',
    power: 'shield_generators',
    lamp: 'shld',
    actions: ['v_power_toggle_shields'],
  },
  { name: 'gravity', label: 'Gravity', side: 'right', power: 'gravity_generators', actions: [] },
  { name: 'life', label: 'Life support', side: 'right', power: 'life_support', actions: [] },
  {
    name: 'radar',
    label: 'Radar',
    side: 'right',
    power: 'sensors',
    lamp: 'radr',
    actions: ['v_invoke_ping', 'v_scanning_trigger_scan', 'v_set_scan_mode'],
  },
];

/** Each system that this ship has, with its `state` (good, off, minor, major or unknown) and the words for it. */
export function systemsOf(frame, layout) {
  const now = ship(frame);
  if (!now) return [];
  const isAlways = ({ name }) => name === 'fuel' || name === 'thrusters';
  const has = ({ name }) => !layout || layout.parts.some((part) => part.system === name);
  return SYSTEMS.filter((system) => isAlways(system) || has(system)).map((system) => {
    const light = system.lamp ? lamp(frame, system.lamp) : '';
    const [state, text] = system.name === 'fuel' ? fuel(frame) : stateOf(frame, system, light);
    return { ...system, state, text, isFlashing: light.endsWith('FLASHING') };
  });
}

function fuel(frame) {
  const level = hydrogen(frame);
  if (level === null) return ['unknown', 'Not known here'];
  return [level < 0.15 ? 'major' : level < 0.3 ? 'minor' : 'good', `${percent(level)}%`];
}

function stateOf(frame, { name, power }, light) {
  const switches = ship(frame).power;
  const isOn = power && switches ? switches[power] === true : null;
  if (light.startsWith('MAJOR')) return ['major', 'Major warning'];
  if (light.startsWith('MINOR')) return ['minor', isOn === false ? 'Off, minor warning' : 'Minor warning'];
  if (isOn === false) return ['off', 'Off'];
  const drive = name === 'quantum' && quantumState(frame);
  if (drive) return [drive === 'OFF' ? 'off' : 'good', QUANTUM_WORDS[drive] ?? 'Ready'];
  // The switch and the light don't always agree (coolers that are on, with their light off). Then the switch counts.
  if (isOn) return ['good', 'On'];
  if (light === 'OFF') return ['off', 'Off'];
  return light === 'NOMINAL' ? ['good', 'On'] : ['unknown', 'No reading'];
}
