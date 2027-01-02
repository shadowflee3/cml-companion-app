// Follows your ship: where it is on the map, and how far you got on the way that you picked. The game sends the name of
// the place you are at, and in a jump how far it still is. It sends no position, so this doesn't guess one.
import { stopFor } from './places.js';

/** A jump that ends this long before its time, in seconds, was cut short. */
const EARLY_S = 5;
/** You count as somewhere else after this long there. */
const SETTLED_MS = 5000;

/** `path`, `quantum`, `to`, `left` and `eta` come from the game: see `source` in map.js. */
export class Track {
  constructor(places) {
    this.places = places;
    this.system = null;
    /** The last place that the game named. */
    this.place = null;
    this.since = 0;
    /** While you jump: where from and where to, `total` and `left` in metres, and `ends` in milliseconds. */
    this.jump = null;
    /** The last jump that ended, until the next one: `to`, and whether you got there. */
    this.ended = null;
    /** Readings of the jump, for driveFrom in travel.js. */
    this.readings = [];
  }

  take(you, at) {
    if (!you) {
      this.jump = null;
      return;
    }
    const { system, place } = this.places.find(you.path);
    if (you.quantum === 'TRAVELING') this.goOn(you, system, at);
    else if (this.jump) this.stop(at);
    if (system) this.system = system;
    if (place && place !== this.place && !this.jump) {
      this.place = place;
      this.since = at;
    }
  }

  goOn({ to, left, eta }, system, at) {
    const target = to ? this.places.anywhere(to, system ?? this.system) : null;
    if (this.jump && target && this.jump.to && target !== this.jump.to) this.stop(at);
    if (!this.jump) {
      this.jump = { from: this.place, to: target, total: left ?? 0, left: left ?? 0, ends: null };
      this.ended = null;
      this.readings = [];
    }
    const { jump } = this;
    jump.to ??= target;
    if (left > 0) {
      jump.left = left;
      jump.total = Math.max(jump.total, left);
      if (this.readings.at(-1)?.left !== left) this.readings = [...this.readings.slice(-80), { at, left }];
    }
    if (eta >= 0) jump.ends = at + eta * 1000;
  }

  stop(at) {
    const { to, ends } = this.jump;
    const isThere = ends !== null && ends - at < EARLY_S * 1000;
    this.ended = { to, isThere, at };
    if (isThere && to) {
      this.place = to;
      this.since = at;
    }
    this.jump = null;
  }
}

/** The way that you started: a way from routes.js, and the number of the jump you are at. */
export class Guide {
  constructor(way, at, now = 0) {
    this.way = way;
    this.at = at;
    this.now = now;
  }

  get jump() {
    return this.way.jumps[this.now] ?? null;
  }

  get isDone() {
    return this.now >= this.way.jumps.length;
  }

  /** Seconds for what is left, with the running jump counted by the game's own time. */
  secondsLeft(track, at) {
    const rest = this.way.jumps.slice(this.now + (track.jump ? 1 : 0));
    const running = track.jump?.ends ? Math.max(0, (track.jump.ends - at) / 1000) : 0;
    return rest.reduce((sum, jump) => sum + jump.seconds + jump.ready, running);
  }

  /** Takes in where you are. Says 'next' when a stop is reached, 'lost' when you are off the way, or null. */
  follow(track, at) {
    if (this.isDone || track.jump) return null;
    const { ended, place } = track;
    const { jumps } = this.way;
    const isAt = (jump) => place === jump.to || (place?.isGround && place.parent === jump.to);
    // The furthest stop that you are at. A way can go by a place twice only by going back, and none does.
    let reached = jumps.findLastIndex((jump, i) => i >= this.now && isAt(jump));
    const isFresh = ended && ended.at > this.at && ended.isThere;
    if (reached < 0 && isFresh && (!ended.to || ended.to === this.jump.to)) reached = this.now;
    if (reached >= 0) {
      this.now = reached + 1;
      this.at = at;
      return 'next';
    }
    if (!place || at - track.since < SETTLED_MS || track.since < this.at) return null;
    const near = new Set([this.jump.from, this.jump.to].flatMap((each) => [each, each.parent]));
    return near.has(place) || near.has(stopFor(place)) || near.has(place.parent) ? null : 'lost';
  }
}
