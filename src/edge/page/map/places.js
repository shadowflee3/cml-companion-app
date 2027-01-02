// The places on the star map. places.json holds facts from the Star Citizen Wiki (scripts/place-list.py): each line is a
// name, a kind, a system, the place it belongs to, and x, y and z in kilometres. Stars, planets and moons have more: the
// radius, how far out a jump to them ends, and how close another jump may pass.

export const SYSTEMS = ['Stanton', 'Pyro', 'Nyx'];
const BODIES = ['star', 'planet', 'moon'];
const ON_THE_GROUND = ['city', 'outpost'];

/** The two ends of each jump point, by system. */
const TUNNELS = [
  ['Stanton', 'Pyro Gateway', 'Pyro', 'Stanton Gateway'],
  ['Stanton', 'Nyx Gateway', 'Nyx', 'Stanton Gateway'],
  ['Pyro', 'Nyx Gateway', 'Nyx', 'Pyro Gateway'],
];

const plain = (text) => String(text ?? '').toLowerCase().replace(/[^a-z0-9]+/g, ' ').trim();

export class Places {
  constructor(lines) {
    this.all = lines.map(([name, kind, system, parent, x, y, z, radius = 0, arrival = 0, blocks = 0, ...ring], id) => ({
      id, name, kind, system: SYSTEMS[system], parent, x, y, z, radius, arrival, blocks, ring, children: [], plain: plain(name),
    }));
    for (const place of this.all) {
      place.parent = this.all[place.parent] ?? null;
      place.parent?.children.push(place);
      place.isBody = BODIES.includes(place.kind);
    }
    for (const place of this.all) place.isGround = ['planet', 'moon'].includes(place.parent?.kind) && ON_THE_GROUND.includes(place.kind);
    this.tunnels = TUNNELS.map(([a, from, b, to]) => [this.named(a, from), this.named(b, to)]);
  }

  star(system) {
    return this.all.find((place) => place.kind === 'star' && place.system === system);
  }

  named(system, name) {
    const wanted = plain(name);
    return this.all.find((place) => place.system === system && place.plain === wanted) ?? null;
  }

  /**
   * Where the game says you are: `path` goes from the system down, like Stanton System, Stanton, Crusader, Yela. Gives the
   * smallest place that the map knows, and the system. The game has more places than the map.
   */
  find(path) {
    const names = (path ?? []).filter(Boolean);
    const system = SYSTEMS.find((each) => names.slice(0, 2).some((name) => plain(name).split(' ')[0] === plain(each)));
    if (!system) return { system: null, place: null };
    for (const name of [...names].reverse()) {
      const place = this.named(system, name);
      if (place) return { system, place: place.kind === 'star' ? null : place };
    }
    return { system, place: null };
  }

  /** A name without its system, as in a danger report. The system you are in comes first. */
  anywhere(name, system) {
    const found = this.all.filter((place) => place.plain === plain(name) && place.kind !== 'star');
    return found.find((place) => place.system === system) ?? found[0] ?? null;
  }

  /** Places whose name has every word of `text`. Names that begin with it come first, and big places before small ones. */
  search(text, system) {
    const words = plain(text).split(' ').filter(Boolean);
    if (!words.length) return [];
    const score = (place) => {
      const isFound = words.every((word) => place.plain.includes(word)) || place.plain.replaceAll(' ', '').includes(words.join(''));
      if (place.kind === 'star' || !isFound) return null;
      const isStart = place.plain.startsWith(words[0]) ? 0 : place.plain.includes(` ${words[0]}`) ? 1 : 2;
      return isStart * 100 + (place.system === system ? 0 : 50) + ORDER.indexOf(place.kind);
    };
    return this.all
      .map((place) => ({ place, points: score(place) }))
      .filter(({ points }) => points !== null)
      .sort((a, b) => a.points - b.points || a.place.name.localeCompare(b.place.name))
      .map(({ place }) => place);
  }
}

/** The order of kinds in a list. */
export const ORDER = ['star', 'planet', 'moon', 'city', 'station', 'gateway', 'outpost', 'asteroid', 'relay'];

const WORDS = {
  planet: 'Planet', moon: 'Moon', city: 'City', station: 'Station', gateway: 'Jump point', outpost: 'Outpost',
  asteroid: 'Asteroid base', relay: 'Comm array',
};

/** What a place is, in a few words: "Moon of Crusader". */
export function about({ kind, parent, system }) {
  if (kind === 'gateway') return `Jump point station in ${system}`;
  if (!parent || parent.kind === 'star') return `${WORDS[kind]} in ${system}`;
  const link = kind === 'moon' || kind === 'planet' ? 'of' : ON_THE_GROUND.includes(kind) ? 'on' : 'near';
  return `${WORDS[kind]} ${link} ${parent.name}`;
}

/** The planet or moon that you jump to first for a place on its ground. Any other place is its own stop. */
export const stopFor = (place) => (place.isGround ? place.parent : place);

/** The place itself, and all it belongs to. */
export function chain(place) {
  const all = [];
  for (let each = place; each; each = each.parent) all.push(each);
  return all;
}

export const distance = (a, b) => Math.hypot(a.x - b.x, a.y - b.y, a.z - b.z);

/** Planets and moons from the middle out, and all else by name. */
export const inOrder = (list) =>
  [...list].sort((a, b) =>
    a.isBody && b.isBody
      ? distance(a, a.parent) - distance(b, b.parent)
      : a.name.localeCompare(b.name, 'en', { numeric: true }),
  );
