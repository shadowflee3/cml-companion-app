// Org mates on the map: where the game says they are. The game gives the name of a place and no position. In a jump it gives
// the target and how far that still is, so they can stand on the line there. Whatever doesn't add up isn't drawn: then the
// list says that they jump, and the picture leaves them out.
import { distance } from './places.js';

/** How far a jump is by the game, as a part of what the map says. Outside of this they left from somewhere else. */
const FITS = { least: 0.8, most: 1.03 };

/**
 * `people` hold `name`, `path` (the game's names from the system down) and, while they jump, `jump`: `to` (a name), `from` (a
 * path), and in metres `left` and `total`. Gives for each `name`, `system`, and either `place`, or `from`, `to` and `part`.
 * `said` is the game's word for a place that the map doesn't know.
 */
export const matesOn = (places, people) =>
  people.map(({ name, path, jump }) => {
    const { system, place } = places.find(path);
    if (!jump) return { name, system, place, said: place || system ? null : path.at(-1), isJump: false };
    const target = jump.to ? places.anywhere(jump.to, system) : null;
    const to = target && (!system || target.system === system) ? target : null;
    const from = jump.from ? places.find(jump.from).place : null;
    const mate = { name, system: system ?? to?.system ?? null, place: null, to, said: jump.to, isJump: true };
    // From a moon down to its ground: on the map that is all the same place.
    if (to?.isGround && from && [from, from.parent].includes(to.parent)) return { ...mate, place: to.parent };
    if (!to || !from || from === to || from.system !== to.system || jump.left === null) return mate;
    const metres = Math.max(1, distance(from, to) - to.arrival) * 1000;
    const total = (jump.total ?? jump.left) / metres;
    if (total < FITS.least || total > FITS.most) return mate;
    return { ...mate, from, to, part: Math.max(0, Math.min(1, 1 - jump.left / metres)) };
  });

/** Those who are at one place, or jump to one, together. The system you are in comes first, and then the biggest. */
export function crowds(mates, system) {
  const all = new Map();
  for (const mate of mates) {
    const { place, to, said, isJump } = mate;
    const key = ['mates', isJump ? 'to' : 'at', (isJump ? to : place)?.id ?? said ?? mate.system].join(' ');
    if (!all.has(key)) all.set(key, { ...mate, key, names: [] });
    const crowd = all.get(key);
    crowd.names.push(mate.name);
    if (!crowd.from && mate.from) Object.assign(crowd, { from: mate.from, part: mate.part });
  }
  const isAway = (crowd) => (crowd.system === system ? 0 : 1);
  return [...all.values()].sort((a, b) => isAway(a) - isAway(b) || b.names.length - a.names.length || a.names[0].localeCompare(b.names[0]));
}
