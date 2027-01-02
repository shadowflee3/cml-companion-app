// How long a jump takes. The game speeds a ship up and slows it down in two stages, and in between the drive goes at its
// full speed. The way to work that out is known from players who timed it, and it fits real jumps of our members within
// about 3%. drives.json holds each drive's own numbers, from the Star Citizen Wiki.

/** Before a jump: turning to the target. */
const AIM_S = 8;
/** To a spot on the ground the game flies a slow curve, whatever the drive. Read from real jumps. */
const GROUND = { start: 28, speed: 400 };

export const unpackDrives = ({ drives, ships }) => ({
  ships,
  drives: drives.map(([name, size, speed, first, second, spool, cooldown]) => ({
    name, size, speed, first, second, spool, cooldown,
  })),
});

/** Seconds in quantum for `km` kilometres. */
export function flightTime({ speed, first, second }, km) {
  // The push grows evenly from `first` to `second` until the drive is at full speed, after `rise` seconds.
  const rise = (2 * speed) / (first + second);
  const way = (t) => (first * t * t) / 2 + ((second - first) * t * t * t) / (6 * rise);
  const cruise = km - 2 * way(rise);
  if (cruise >= 0) return 2 * rise + cruise / speed;
  let [low, high] = [0, rise];
  for (let i = 0; i < 40; i++) {
    const middle = (low + high) / 2;
    if (2 * way(middle) < km) low = middle;
    else high = middle;
  }
  return 2 * high;
}

export const groundTime = (km) => GROUND.start + km / GROUND.speed;

/** Getting ready: only the first jump of a route doesn't have to wait for the drive to cool down. */
export const readyTime = (drive, isFirst) => drive.spool + AIM_S + (isFirst ? 0 : drive.cooldown);

/** The ship's own drive when it is new. Null when the list doesn't have the ship. */
export function stockDrive({ drives, ships }, shipClass) {
  return drives[ships[shipClass]] ?? null;
}

/** Two readings of the speed count as the same within this part of it. */
const SAME = 0.004;

/**
 * Tells the drive from a real jump: at full speed every drive has its own. `readings` hold `at` in milliseconds and `left`,
 * the metres that are left. The speed has to stay the same for a while, or the ship is still speeding up.
 */
export function driveFrom(readings, { drives }, size) {
  if (readings.length < 3) return null;
  const last = readings.at(-1);
  const middle = readings.findLast((each) => last.at - each.at >= 4000);
  const start = middle && readings.findLast((each) => middle.at - each.at >= 4000);
  if (!start) return null;
  const speed = (a, b) => (a.left - b.left) / (b.at - a.at);
  const [before, now] = [speed(start, middle), speed(middle, last)];
  if (Math.abs(before - now) > now * SAME) return null;
  const off = (drive) => Math.abs(drive.speed - now) / now;
  const found = drives.filter((drive) => drive.size === size && off(drive) < SAME).sort((a, b) => off(a) - off(b));
  // Two drives can have one speed. Then it can't be told.
  return found.length === 1 ? found[0] : null;
}

/** 200 seconds are "3 min". */
export function minutes(seconds) {
  if (seconds < 55) return `${Math.max(5, Math.round(seconds / 5) * 5)} s`;
  const all = Math.round(seconds / 60);
  return all < 60 ? `${all} min` : `${Math.floor(all / 60)} h ${all % 60} min`;
}

export function far(km) {
  if (km >= 1e8) return `${Math.round(km / 1e6)} Gm`;
  if (km >= 1e5) return `${(km / 1e6).toFixed(km >= 1e7 ? 0 : 1)} Gm`;
  return `${Math.round(km).toLocaleString('en-US')} km`;
}
