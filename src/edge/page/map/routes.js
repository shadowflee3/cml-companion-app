// Finds the ways between two places. A jump is a straight line, and no planet, moon or star may be in it. So a way is a
// list of jumps, and every stop is a place that you can pick in the game's own star map.
import { distance, stopFor } from './places.js';
import { flightTime, groundTime, readyTime } from './travel.js';

export const KINDS = ['fastest', 'quiet', 'clear'];

/** Never more jumps than this in one system. */
const MOST_JUMPS = 4;

/** Where a way can stop between its ends. */
const STOPS = ['planet', 'moon', 'station', 'relay', 'gateway'];

/**
 * The busy places. People who set traps wait on the straight lines between these. Mission stations aren't good to stop at
 * either.
 */
const BUSY = /^(Hurston|Crusader|ArcCorp|microTech|Everus Harbor|Seraphim Station|Baijini Point|Port Tressler|Levski|Nyx I|Checkmate|Orbituary|Ruin Station|.* Gateway|QV Breaker Station .*)$/;
/** A quiet way comes in at least this far from the lines that others take: the first of these that can be done. */
const ANGLES = [20, 12, 7];

const minus = (a, b) => ({ x: a.x - b.x, y: a.y - b.y, z: a.z - b.z });
const dot = (a, b) => a.x * b.x + a.y * b.y + a.z * b.z;
const size = (a) => Math.hypot(a.x, a.y, a.z);

/** How close the straight line from `a` to `b` passes to `middle`. */
export function passes(a, b, middle) {
  const way = minus(b, a);
  const out = minus(middle, a);
  const along = Math.max(0, Math.min(1, dot(out, way) / (dot(way, way) || 1)));
  return size(minus(out, { x: way.x * along, y: way.y * along, z: way.z * along }));
}

/** The angle at `at` between the ways to `a` and to `b`, in degrees. */
function angle(at, a, b) {
  const [one, two] = [minus(a, at), minus(b, at)];
  return (Math.acos(Math.max(-1, Math.min(1, dot(one, two) / (size(one) * size(two) || 1)))) * 180) / Math.PI;
}

/** How big a reported danger is taken to be, in kilometres round its place. */
const REACH = { planet: 20000, moon: 3000, star: 0 };
const reach = (place) => REACH[place.kind] ?? 1500;

export class Planner {
  constructor(places, drive) {
    this.places = places;
    this.drive = drive;
    this.stops = new Map();
    this.bodies = new Map();
  }

  stopsIn(system) {
    if (!this.stops.has(system)) {
      const here = this.places.all.filter((place) => place.system === system);
      this.stops.set(system, here.filter((place) => STOPS.includes(place.kind)));
      this.bodies.set(system, here.filter((place) => place.blocks > 0));
    }
    return this.stops.get(system);
  }

  /** Whether a planet, moon or star is in the way. The two ends can't be. */
  isBlocked(a, b) {
    return this.bodies.get(a.system).some((body) => body !== a && body !== b && passes(a, b, body) < body.blocks);
  }

  leg(from, to, isFirst) {
    const ready = readyTime(this.drive, isFirst);
    if (to.isGround) {
      // You come out over the side that you came from. The spot can be anywhere on the ball below.
      const km = to.parent.arrival * 1.2;
      return { from, to, km, isLocal: true, seconds: groundTime(km), ready };
    }
    const km = Math.max(1, distance(from, to) - to.arrival);
    const isLocal = to.parent === from || from.parent === to;
    return { from, to, km, isLocal, seconds: flightTime(this.drive, km), ready };
  }

  cost(from, to, isFirst) {
    const { seconds, ready } = this.leg(from, to, isFirst);
    return seconds + ready;
  }

  /** The quickest way inside one system, as a list of places. `isOpen(a, b)` can close a line. */
  quickest(from, to, isOpen = () => true) {
    if (from === to) return [from];
    const stops = [...new Set([from, to, ...this.stopsIn(from.system)])];
    const best = new Map([[from, { cost: 0, jumps: 0, before: null }]]);
    const open = new Set([from]);
    while (open.size) {
      const now = [...open].reduce((a, b) => (best.get(b).cost < best.get(a).cost ? b : a));
      open.delete(now);
      const { cost, jumps } = best.get(now);
      if (now === to) break;
      if (jumps === MOST_JUMPS) continue;
      for (const next of stops) {
        if (next === now || this.isBlocked(now, next) || !isOpen(now, next)) continue;
        const total = cost + this.cost(now, next, jumps === 0);
        if (total >= (best.get(next)?.cost ?? Infinity)) continue;
        best.set(next, { cost: total, jumps: jumps + 1, before: now });
        open.add(next);
      }
    }
    if (!best.has(to)) return null;
    const way = [];
    for (let each = to; each; each = best.get(each).before) way.unshift(each);
    return way;
  }

  /** Goes by one quiet place, so that it comes in from another side than most ships. Null when there is none. */
  quiet(from, to, isOpen = () => true) {
    if (from === to) return [from];
    const stops = this.stopsIn(from.system);
    const busy = stops.filter((place) => BUSY.test(place.name) && place !== to && place !== from);
    const sides = stops.filter((place) => !BUSY.test(place.name) && place !== to && place !== from);
    const canJump = (a, b) => !this.isBlocked(a, b) && isOpen(a, b);
    const ways = sides
      .filter((side) => canJump(from, side) && canJump(side, to))
      .map((side) => ({
        side,
        off: Math.min(...[from, ...busy].map((other) => angle(to, side, other))),
        cost: this.cost(from, side, true) + this.cost(side, to, false),
      }))
      .sort((a, b) => a.cost - b.cost);
    for (const least of ANGLES) {
      const found = ways.find(({ off }) => off >= least);
      if (found) return [from, found.side, to];
    }
    return null;
  }

  /** The systems on the way, each with where you come in and where you leave. */
  systems(from, to) {
    if (from.system === to.system) return [[from, to]];
    const { tunnels } = this.places;
    const straight = tunnels.map((pair) => (pair[0].system === from.system ? pair : [pair[1], pair[0]]));
    const [out, into] = straight.find(([a, b]) => a.system === from.system && b.system === to.system);
    return [[from, out], [into, to]];
  }

  /**
   * One way from `from` to `to`. `kind` is fastest, quiet (away from the usual lines) or clear (past every danger).
   * `dangers` hold a `place`. Gives the jumps, how long they take, and the dangers it goes past or ends in.
   */
  way(kind, from, to, dangers = []) {
    const [start, end] = [stopFor(from), stopFor(to)];
    const isIn = (danger, place) => danger.place === place || distance(danger.place, place) < reach(danger.place);
    const near = (a, b, danger) =>
      danger.place.system === a.system && passes(a, b, danger.place) < reach(danger.place);

    const jumps = [];
    for (const [first, last] of this.systems(start, end)) {
      // Where you start and where you have to go can't be gone round.
      const others = dangers.filter((danger) => !isIn(danger, first) && !isIn(danger, last));
      const isOpen = (a, b) => !others.some((danger) => near(a, b, danger));
      // A way that has to end in a danger comes in from the side.
      const endsBadly = kind === 'clear' && dangers.some((danger) => isIn(danger, last));
      const stops =
        kind === 'fastest' ? this.quickest(first, last)
        : kind === 'quiet' ? this.quiet(first, last, isOpen) ?? this.quiet(first, last)
        : (endsBadly && this.quiet(first, last, isOpen)) || this.quickest(first, last, isOpen);
      if (!stops) return null;
      if (jumps.length) jumps.push({ from: jumps.at(-1).to, to: first, isTunnel: true, km: 0, seconds: 0, ready: 0 });
      stops.slice(1).forEach((stop, i) => jumps.push(this.leg(stops[i], stop, !jumps.length)));
      // You were at the jump point already.
      if (!jumps.length) jumps.push({ from: first, to: first, isHere: true, km: 0, seconds: 0, ready: 0 });
    }
    const list = jumps.filter((jump) => !jump.isHere);
    if (to !== end) list.push(this.leg(end, to, !list.length));
    const passed = dangers.filter((danger) =>
      list.some((jump) => !jump.isTunnel && !jump.to.isGround && near(jump.from, jump.to, danger)),
    );
    return {
      kind,
      from,
      to,
      jumps: list,
      seconds: list.reduce((sum, jump) => sum + jump.seconds + jump.ready, 0),
      km: list.reduce((sum, jump) => sum + jump.km, 0),
      hasTunnel: list.some((jump) => jump.isTunnel),
      passed: passed.filter((danger) => !isIn(danger, start) && !isIn(danger, end)),
      inside: dangers.filter((danger) => isIn(danger, end) || danger.place === to),
    };
  }
}

export const isSame = (a, b) =>
  a && b && a.jumps.length === b.jumps.length && a.jumps.every((jump, i) => jump.to === b.jumps[i].to);
