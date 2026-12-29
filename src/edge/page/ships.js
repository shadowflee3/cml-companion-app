// What each ship is built from: its size, and the engines, guns and components with the side of the ship they sit on.
// The facts come from the Star Citizen Wiki (scripts/ship-list.py) and are part of the app, so nobody is asked.
import { update } from './ui.js';

/** Which of the ship's systems each kind of part belongs to. */
const SYSTEM_OF = {
  plant: 'power', cooler: 'cooling', shield: 'shields', drive: 'quantum', radar: 'radar', life: 'life',
  gravity: 'gravity', tank: 'fuel', qtank: 'fuel', main: 'thrusters', retro: 'thrusters', vtol: 'thrusters',
  mav: 'thrusters', gun: 'weapons', turret: 'weapons', missile: 'weapons', tool: 'weapons', pod: 'cargo',
};

let list = null;
const layouts = new Map();

async function load() {
  list = [];
  try {
    const answer = await fetch(new URL('ships.json', import.meta.url));
    list = await answer.json();
    layouts.clear();
    update();
  } catch {
    list = null;
  }
}

/** One line of ships.json with names for its values. */
export function unpack({ size: [length, width, height], parts, ...ship }) {
  return {
    ...ship,
    length,
    width,
    height,
    parts: parts.map(([kind, sides = '', name = '', size = 0, guns = 0]) => ({
      kind, system: SYSTEM_OF[kind], sides: sides.split(' '), name, size, guns,
    })),
  };
}

/** The ship that the game names, or null when the list doesn't have it (or isn't here yet). */
export function layoutOf({ name = '', class_name = '' }) {
  if (!list) {
    load();
    return null;
  }
  const key = `${class_name} ${name}`;
  if (!layouts.has(key)) {
    const is = (a, b) => a.toLowerCase() === b.toLowerCase();
    const found =
      list.find((ship) => ship.classes.some((each) => is(each, class_name))) ??
      list.find((ship) => name && is(ship.name, name));
    layouts.set(key, found ? { ...unpack(found), class_name } : null);
  }
  return layouts.get(key);
}
