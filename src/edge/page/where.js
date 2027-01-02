// The way from you to someone else, from two exact positions that the game gave. Everything here is plain arithmetic.
//
// The game's positions stand still among the stars, and planets turn: a spot on Daymar moves 200 metres a second that
// way. So a spot is turned with its planet until the time of your own position before the two are compared.
import { BODIES } from './bodies.js';

const HOUR_MS = 3600000;
const TURN = 2 * Math.PI;
/** A place belongs to a planet or moon up to this many times its radius from the middle. */
const REACH = 2;

const from = (place, middle) => ({ x: place.x - middle.x, y: place.y - middle.y, z: place.z - middle.z });
const length = ({ x, y, z }) => Math.hypot(x, y, z);
const toDegrees = (angle) => (angle * 180) / Math.PI;

/** The planet or moon that a place is on or near. Null in open space. */
export function bodyAt(place) {
  const near = BODIES.map((body) => ({ body, times: length(from(place, body)) / body.radius }));
  const [first] = near.filter(({ times }) => times < REACH).sort((a, b) => a.times - b.times);
  return first?.body ?? null;
}

/** Turns a place, seen from the middle of its planet, by the time that passed. Seen from the north it goes left. */
function turned({ x, y, z }, { hours }, ms) {
  const angle = hours ? (ms / (hours * HOUR_MS)) * TURN : 0;
  const [cos, sin] = [Math.cos(angle), Math.sin(angle)];
  return { x: x * cos - y * sin, y: x * sin + y * cos, z };
}

const height = (place, body) => length(from(place, body)) - body.radius;

/** Your height by the numbers in bodies.js can't be further from what the game says than this. Then they are wrong. */
const MOST_WRONG = 20000;

/**
 * The way from `own` to `spot`. Both have x, y, z and `at`, in milliseconds. `altitude` is what the game says for your
 * ship at that time, if it does. Gives:
 * - `body`: the planet or moon to go to first, when you aren't there yet;
 * - `bearing` in degrees from north, `distance` along the ground, and `above`: how much higher they are than you;
 * - or only `distance`, in open space, and wherever a bearing would be a guess.
 */
export function wayTo(spot, own, altitude = null) {
  const body = bodyAt(spot);
  if (!body) return { distance: length(from(spot, own)) };
  if (bodyAt(own) !== body) return { body };
  const you = from(own, body);
  const them = turned(from(spot, body), body, own.at - spot.at);
  const straight = length(from(them, you));
  if (altitude !== null && Math.abs(height(own, body) - altitude) > MOST_WRONG) return { distance: straight };

  const [latitude, theirs] = [you, them].map((place) => Math.asin(place.z / length(place)));
  const east = Math.atan2(them.y, them.x) - Math.atan2(you.y, you.x);
  const bearing = Math.atan2(
    Math.sin(east) * Math.cos(theirs),
    Math.cos(latitude) * Math.sin(theirs) - Math.sin(latitude) * Math.cos(theirs) * Math.cos(east),
  );
  // The angle between the two, seen from the middle. This way of working it out stays exact for places close together.
  const [a, b] = [you, them].map((place) => length(place));
  const chord = Math.hypot(them.x / b - you.x / a, them.y / b - you.y / a, them.z / b - you.z / a);
  const distance = 2 * Math.asin(Math.min(1, chord / 2)) * body.radius;
  return { bearing: (toDegrees(bearing) + 360) % 360, distance, above: b - a };
}

const COMPASS = ['north', 'north-east', 'east', 'south-east', 'south', 'south-west', 'west', 'north-west'];
export const compass = (bearing) => COMPASS[Math.round(bearing / 45) % 8];

/** How far to turn to face `bearing`: right is above 0, left is below. */
export const turnTo = (bearing, heading) => ((bearing - heading + 540) % 360) - 180;

const STRAIGHT = 5;
export function turnText(angle) {
  const size = Math.round(Math.abs(angle));
  if (size <= STRAIGHT) return 'Straight ahead';
  if (size > 180 - STRAIGHT) return 'Turn around';
  return `Turn ${angle > 0 ? 'right' : 'left'} ${size}\u00b0`;
}
