// What the readings say about lag, hits and landing. Plain functions: they take the game's frames and give an answer,
// or null when the game didn't send enough to say anything.
import { FACE_NAMES, capital, isLit, lamp, movingPart, quantumState, ship } from './frame.js';

// ---- Lag: you or the server ----

/** How many samples are kept, one a second. */
const KEEP = 60;
const SAMPLE_EVERY_MS = 950;

/** Needs Game Telemetry Debug Info in the game's options. */
function sampleOf(frame) {
  const debug = frame.game?.debug;
  if (!debug?.fps) return null;
  const { network, server, vram } = debug;
  return {
    pc: debug.fps,
    processor: Math.max(debug.main_thread_ms ?? 0, debug.render_thread_ms ?? 0),
    graphics: debug.gpu_ms ?? 0,
    memory: vram?.budget_mb ? (vram.used_mb ?? 0) / vram.budget_mb : null,
    connection: network ? network.ping_ms ?? 0 : null,
    loss: network?.packet_loss_percent ?? 0,
    server: server ? server.fps ?? 0 : null,
    longest: server?.max_frame_time_ms ?? 0,
  };
}

// Levels: 0 is fine, 1 is slow, 2 is bad.
const below = (value, slow, bad) => (value < bad ? 2 : value < slow ? 1 : 0);
const above = (value, slow, bad) => (value > bad ? 2 : value > slow ? 1 : 0);

/** The answer first, then the three places that lag can come from. Null without samples. */
export function lagOf(samples) {
  if (!samples.length) return null;
  const last = samples.slice(-4);
  const now = last[last.length - 1];
  const mean = (name) => {
    const values = last.map((sample) => sample[name]).filter((value) => value !== null);
    return values.length ? values.reduce((sum, value) => sum + value, 0) / values.length : null;
  };
  const row = (key, name, level, value, note) => ({
    key, name, level, value, note, trail: samples.map((sample) => sample[key]).filter((v) => v !== null),
  });

  const [fps, ping, loss, server] = ['pc', 'connection', 'loss', 'server'].map(mean);
  const busiest = now.processor >= now.graphics ? 'processor' : 'graphics card';
  const isKnown = now.processor + now.graphics > 0;
  const note = now.memory > 1.02 ? 'graphics memory is full' : isKnown ? `${busiest} is busiest` : '';
  const rows = [row('pc', 'Your PC', below(fps, 40, 25), `${Math.round(fps)} FPS`, note)];
  if (ping !== null) {
    const level = Math.max(above(ping, 150, 250), above(loss, 2, 5));
    const lost = loss >= 0.05 ? `${loss.toFixed(1)}% lost` : 'nothing lost';
    rows.push(row('connection', 'Connection', level, `${Math.round(ping)} ms`, lost));
  }
  if (server !== null) {
    const pause = now.longest > 250 ? `longest pause ${(now.longest / 1000).toFixed(1)} s` : 'at best 30';
    rows.push(row('server', 'Server', below(server, 15, 8), `${Math.round(server)} FPS`, pause));
  }
  return { ...verdict(rows), rows };
}

function verdict(rows) {
  const named = { pc: 'your PC', connection: 'your connection', server: 'the server' };
  // The worst first. The server wins a tie, because you can do nothing about it.
  const slow = rows
    .filter((row) => row.level)
    .sort((a, b) => b.level - a.level || Number(b.key === 'server') - Number(a.key === 'server'));
  if (!slow.length) return { level: 0, title: 'All smooth', short: 'Smooth' };
  const [worst, ...others] = slow;
  const rest = others.map((row) => named[row.key]);
  let title;
  if (!rest.length) {
    title = worst.level === 2 ? `It’s ${named[worst.key]}` : `${capital(named[worst.key])} is slow`;
    if (worst.key === 'server') title += ', not you';
    if (worst.key === 'pc') title += ', not the server';
  } else if (worst.level > others[0].level) {
    title = `Mostly ${named[worst.key]}, and ${rest.join(' and ')} ${rest.length > 1 ? 'are' : 'is'} slow too`;
  } else {
    title = `${capital([named[worst.key], ...rest].join(' and '))} are slow`;
  }
  const short = { pc: 'PC slow', connection: 'Connection slow', server: 'Server slow' }[worst.key];
  return { level: worst.level, title, short };
}

// ---- Hits ----

/** Smaller changes are rounding. */
const REAL_LOSS = 0.004;

/** What hit the ship between two frames. The game doesn't say where, so the side is worked out from the shields. */
export function hitBetween(before, after) {
  const [a, b] = [ship(before), ship(after)];
  if (!a || !b || a.class_name !== b.class_name) return null;
  const lampCameOn = isLit(lamp(after, 'hit')) && !isLit(lamp(before, 'hit'));
  // Shields also go down when they lose power or the ship changes its master mode.
  const hasPower = a.power?.shield_generators && b.power?.shield_generators;
  const isSteady = hasPower && a.master_mode?.mode === b.master_mode?.mode;
  const [from, to] = [a.shields?.faces ?? [], b.shields?.faces ?? []];
  if (isSteady && from.length && from.length === to.length) {
    const lost = from.map((level, i) => level - to[i]);
    const [most, least] = [Math.max(...lost), Math.min(...lost)];
    if (from.length === 1 && most >= REAL_LOSS) return { what: 'shield', sides: [] };
    // All sides alike is the generator. One side up while another goes down is the pilot who moves the shield.
    const isOneSided = most - Math.max(0, least) > most * 0.35;
    const isMoved = -least >= most * 0.4 && !lampCameOn;
    if (most >= REAL_LOSS && isOneSided && !isMoved) {
      return { what: 'shield', sides: FACE_NAMES[from.length].filter((_, i) => lost[i] >= most * 0.6) };
    }
  }
  if (a.health - b.health >= REAL_LOSS) return { what: 'hull', sides: [] };
  return lampCameOn ? { what: 'hit', sides: [] } : null;
}

export function hitText({ what, sides }) {
  if (sides.length) return `Hit from the ${sides.join(' and ')}`;
  return { hull: 'Hull damaged', shield: 'Shield hit', hit: 'You were hit' }[what];
}

// ---- Landing ----

/** How hard a touchdown is, by its speed in metres a second. The game gives no such numbers: this scale is our own. */
export const TOUCHDOWNS = [
  { name: 'Feather', upTo: 1, level: 0 },
  { name: 'Gentle', upTo: 3, level: 0 },
  { name: 'Bumpy', upTo: 6, level: 1 },
  { name: 'Hard', upTo: 12, level: 2 },
  { name: 'Crunch', upTo: 24, level: 2 },
];
export const touchdown = (fall) => TOUCHDOWNS.find((step) => fall < step.upTo) ?? TOUCHDOWNS[TOUCHDOWNS.length - 1];

/** Where a speed is on the scale, from 0 to 1. Every step of the scale is as wide as the others. */
export function alongScale(fall) {
  const at = TOUCHDOWNS.findIndex((step) => fall < step.upTo);
  if (at < 0) return 1;
  const from = at ? TOUCHDOWNS[at - 1].upTo : 0;
  return (at + (fall - from) / (TOUCHDOWNS[at].upTo - from)) / TOUCHDOWNS.length;
}

const isLanded = (frame) => ship(frame)?.flight?.state?.is_landed === true;
const fallOf = (frame) => Math.max(0, -(ship(frame)?.flight?.instruments?.vertical_speed_indicator ?? 0));

/** A ship that is about to touch down: how fast it falls, how high it is, and whether the gear is still in. */
export function landingOf(frame) {
  const now = ship(frame);
  const instruments = now?.flight?.instruments;
  if (!instruments || isLanded(frame) || now.type === 'VEHICLE_TYPE_GROUND') return null;
  if (['ALIGNING', 'TRAVELING'].includes(quantumState(frame))) return null;
  // Without ground below, the height is 0 and the app leaves it out.
  const height = instruments.radar_altitude;
  const fall = fallOf(frame);
  const gear = movingPart(frame, 'gear');
  if (!height || height > Math.min(400, Math.max(60, fall * 15))) return null;
  const isSlow = (instruments.speed ?? 0) < 50 && fall > 0.2;
  if (gear !== 'Out' && gear !== 'Moving' && !isSlow) return null;
  return { fall, height, seconds: fall > 0.3 ? height / fall : null, gearIsIn: gear === 'In' };
}

// ---- From one reading to the next ----

const HIT_SHOWS_MS = 2500;
const LANDED_SHOWS_MS = 12000;
/** Frames further apart than this aren't compared: something was missed in between. */
const TOGETHER_MS = 1500;

export const NOTHING = {
  frame: null, at: 0, samples: [], sampledAt: 0, hit: null, landing: null, landingAt: 0, falls: [], landed: null,
};

/** Takes in a new frame. Gives what is to be shown about lag, hits and landing. */
export function watch(seen, frame, at) {
  if (!frame) return NOTHING;
  const isNext = seen.frame && at - seen.at < TOGETHER_MS;
  const now = { ...seen, frame, at };

  const sample = sampleOf(frame);
  if (!sample) {
    now.samples = [];
  } else if (at - seen.sampledAt >= SAMPLE_EVERY_MS) {
    now.samples = [...seen.samples.slice(1 - KEEP), sample];
    now.sampledAt = at;
  }

  const hit = isNext && hitBetween(seen.frame, frame);
  if (hit) now.hit = { ...hit, sides: hit.sides.length ? hit.sides : recentSides(seen.hit, at), at };
  else if (seen.hit && at - seen.hit.at >= HIT_SHOWS_MS) now.hit = null;

  const landing = landingOf(frame);
  if (landing) Object.assign(now, { landing, landingAt: at });
  else if (isLanded(frame) || !ship(frame) || at - seen.landingAt > HIT_SHOWS_MS) now.landing = null;

  // The touchdown itself is between two frames, so the fastest fall of the moment before it counts.
  now.falls = [...seen.falls.filter((fall) => at - fall.at < 900), { speed: fallOf(frame), at }];
  if (isNext && ship(seen.frame) && !isLanded(seen.frame) && isLanded(frame)) {
    now.landed = { fall: Math.max(...now.falls.map((fall) => fall.speed)), at };
  } else if (seen.landed && (at - seen.landed.at > LANDED_SHOWS_MS || !ship(frame))) {
    now.landed = null;
  }
  return now;
}

/** A shot that only shows on the hull came from where the shots just before it came from. */
function recentSides(hit, at) {
  return hit && at - hit.at < 1200 ? hit.sides : [];
}
