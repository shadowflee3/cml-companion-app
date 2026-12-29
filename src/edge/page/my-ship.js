// You and your own ship: the numbers, the picture, and every button.
import { allButtons } from './buttons.js';
import { h } from './dom.js';
import { engineering } from './engineering.js';
import { body, shipRing } from './figures.js';
import {
  QUANTUM_WORDS, clock, degrees, hydrogen, isLit, lamp, masterMode, metres, percent, quantumState, ratio, role,
  seatMode, shieldFaces, ship,
} from './frame.js';
import { smallHologram } from './hologram.js';
import { allReadings, contractSteps, countermeasures, graphicsMemory } from './readings.js';
import { layoutOf } from './ships.js';
import { hitBanner, lagCard, landingMeter } from './signals.js';
import { bar, choose, panel, pick, quiet, recall, row, rows, tone, trail, update } from './ui.js';
import { isDown, naturalView, obstacle, you } from './you.js';

// ---- Which view is open ----

/** The page follows you: your ship in a seat, your body on foot. A tap shows another view until that changes. */
let view = { for: null, shown: null };

export function shownView() {
  const natural = naturalView();
  if (view.for !== natural) view = { for: natural, shown: null };
  return view.shown ?? (natural === 'ship' ? recall('ship view', 'ship') : natural);
}

export function showView(name) {
  view.shown = name;
  if (name === 'ship' || name === 'engineering') choose('ship view', name);
  update();
}

const VIEWS = [['ship', 'Ship'], ['engineering', 'Engineering'], ['body', 'Body'], ['all', 'All']];

// ---- The parts of the views ----

export function heading(shown) {
  const now = ship(you.frame);
  const state = you.frame?.actor?.state;
  if (shown === 'body') {
    const place = { ON_FOOT: 'On foot', EVA: 'EVA', SEATED: 'In a seat' };
    const found = Object.keys(place).find((name) => state?.locomotion?.endsWith(name));
    return title(condition(), place[found]);
  }
  if (!now) {
    const note = you.frame ? 'You’re not in a seat' : you.last && 'Your last ship';
    return title(you.last?.name ?? 'My ship', note);
  }
  const landed = now.flight?.state?.is_landed && 'Landed';
  const facts = [role(you.frame), masterMode(you.frame), seatMode(you.frame), landed];
  return title(now.name, facts.filter(Boolean).join(', '));
}

const title = (name, note) =>
  h('div', { class: 'title' }, h('h1', null, name), h('p', { class: 'muted' }, note), hitBanner());

function condition() {
  const health = ratio(you.frame?.actor?.vitals?.health);
  if (isDown()) return 'Down';
  return { unknown: 'You', bad: 'Badly hurt', warn: 'Hurt', fine: 'Healthy' }[tone(health)];
}

export function figure(shown) {
  if (shown === 'body') {
    return h('div', { class: 'figure' }, body(ratio(you.frame?.actor?.vitals?.health), isDown()));
  }
  const now = ship(you.frame);
  if (!now) return h('div', { class: 'figure' }, quiet('Sit in a ship to see it here.'));
  const { hit } = you.flight;
  const inside = smallHologram(layoutOf(now), you.frame);
  return h(
    'div',
    { class: 'figure' },
    shipRing({
      hull: now.health ?? null,
      faces: shieldFaces(you.frame),
      struck: hit?.sides,
      isHit: isLit(lamp(you.frame, 'hit')) || hit?.what === 'hull',
      isEmpty: inside !== null,
    }),
    inside,
  );
}

const big = (number, unit) =>
  h('p', { class: 'number' }, h('b', null, number), h('span', { class: 'muted' }, ` ${unit}`));

/** The last 12 seconds of your speed. */
const speeds = { list: [], at: 0 };
function speedTrail(speed) {
  if (Date.now() - speeds.at > 280) {
    speeds.list = [...speeds.list.slice(-39), speed];
    speeds.at = Date.now();
  }
  const from = Math.min(...speeds.list);
  return trail(speeds.list, { from, to: Math.max(...speeds.list, from + 10), length: 40, look: 'calm' });
}

const LAMPS = [
  ['misl', 'Missile'], ['hit', 'Hit'], ['prox', 'Close object'], ['pwr', 'Power'], ['thr', 'Thrusters'],
  ['shld', 'Shields'], ['wpn', 'Weapons'], ['cool', 'Cooling'], ['qdrv', 'Quantum'], ['radr', 'Radar'],
];
function warnings() {
  if (!ship(you.frame).annunciators) return null;
  const lit = LAMPS.map(([name, label]) => [lamp(you.frame, name), label]).filter(([state]) => isLit(state));
  if (!lit.length) return h('p', { class: 'good lead' }, 'No ship warnings');
  return h(
    'div',
    { class: 'lamps', role: 'status' },
    lit.map(([state, label]) => h('b', { class: state.startsWith('MAJOR') ? 'bad' : 'warn' }, label)),
  );
}

/** `isShort`: only what matters most, for the Op tab. */
export function shipNumbers(isShort = false) {
  const now = ship(you.frame);
  if (!now) return [quiet('No ship readings while you are out of a seat.')];
  const instruments = now.flight?.instruments;
  const { weapons } = you.frame;
  const guns = weapons?.weapons ?? [];
  return [
    instruments && big(Math.round(instruments.speed ?? 0), 'm/s'),
    instruments && !isShort && speedTrail(instruments.speed ?? 0),
    h(
      'div',
      { class: 'bars' },
      bar('Hull', now.health ?? null),
      bar('Shields', now.shields ? now.shields.level ?? 0 : null),
      bar('Fuel', hydrogen(you.frame)),
      bar('Quantum', instruments?.quantum_fuel ?? null),
    ),
    warnings(),
    rows(
      instruments && [
        instruments.altitude !== undefined && row('Altitude', metres(instruments.altitude)),
        !isShort && row('Climb', `${Math.round(instruments.vertical_speed_indicator ?? 0)} m/s`),
        !isShort && row('Heading', degrees(instruments.heading)),
        row('G-force', gForce(instruments.g_meter, isShort)),
        instruments.boost && row('Boost', boost(instruments.boost)),
      ],
      guns.length > 0 && row('Guns ready', `${guns.filter((gun) => gun.ready_to_fire).length} of ${guns.length}`),
      row('Decoys, noise', countermeasures(weapons?.countermeasures)),
    ),
  ];
}

const gForce = (meter, isShort) =>
  `${(meter?.current ?? 0).toFixed(1)}${isShort || !meter?.max ? '' : `, most ${meter.max.toFixed(1)}`}`;
const boost = ({ reserves = 0, engaged }) => `${percent(reserves)}%${engaged ? ', on' : ''}`;

export function bodyNumbers(isShort = false) {
  const { vitals, environment, state } = you.frame.actor ?? {};
  const places = (state?.location?.hierarchy ?? []).map((place) => place.display_name).filter(Boolean);
  const health = ratio(vitals?.health);
  return [
    vitals &&
      h('div', { class: tone(health) }, big(health === null ? '—' : `${percent(health)}%`, 'health')),
    vitals &&
      h(
        'div',
        { class: 'bars' },
        bar('Water', ratio(vitals.thirst)),
        bar('Food', ratio(vitals.hunger)),
        bar('Oxygen', ratio(vitals.oxygen)),
      ),
    rows(
      vitals && [
        row('Heart', `${Math.round(vitals.heart_rate ?? 0)} a minute`),
        vitals.body_temperature && row('Body', `${Math.round(vitals.body_temperature.current ?? 0)} °C`),
      ],
      environment && [
        environment.breathable_atmosphere ? row('Air', 'Good to breathe') : row('Air', 'Keep your helmet on', 'warn'),
        row('Outside', `${Math.round(environment.external_temperature ?? 0)} °C`),
        environment.ambient_radiation_rate > 0 &&
          row('Radiation', environment.ambient_radiation_rate.toFixed(1), 'warn'),
      ],
      !isShort && vitals && [
        row('Gravity', `${(vitals.gravity ?? 0).toFixed(2)} G`),
        row('Pressure', `${(vitals.pressure ?? 0).toFixed(2)} atm`),
      ],
      row('Place', places.slice(isShort ? -1 : -2).reverse().join(', ')),
      !isShort && state?.location && [
        row('Law', state.location.jurisdiction?.display_name),
        row('Safe zone', state.location.armistice_zone ? 'Yes' : 'No'),
      ],
    ),
  ];
}

/** While you jump, or line up for it. */
export function jump() {
  const travel = ship(you.frame)?.quantum_travel;
  const state = quantumState(you.frame);
  if (state !== 'ALIGNING' && state !== 'TRAVELING') return null;
  const to = travel.destination?.display_name;
  const left = [
    travel.eta_seconds && `Out in ${clock(travel.eta_seconds)}`,
    travel.remaining_distance_m && `${metres(travel.remaining_distance_m)} left`,
  ];
  const ready = [`Drive ${percent(travel.spool_ratio ?? 0)}%`, `aim ${percent(travel.calibration_ratio ?? 0)}%`];
  return h(
    'div',
    { class: 'card jump', role: 'status' },
    h('b', null, `${QUANTUM_WORDS[state]}${to ? ` to ${to}` : ''}`),
    h('p', null, (state === 'TRAVELING' ? left.filter(Boolean) : ready).join(', ')),
  );
}

const SYSTEMS = {
  powerplants: 'Power plants', engines: 'Engines', weapons: 'Weapons', shield_generators: 'Shields', coolers: 'Coolers',
  life_support: 'Life support', gravity_generators: 'Gravity', sensors: 'Radar',
};
function systems() {
  const power = ship(you.frame)?.power;
  if (!power) return null;
  const list = Object.entries(SYSTEMS);
  return h(
    'div',
    null,
    h('h2', null, 'Systems'),
    h('div', { class: 'rows two' }, list.map(([name, label]) => onOff(label, power[name]))),
  );
}
const onOff = (label, isOn) => row(label, isOn ? 'On' : 'Off', isOn ? 'good' : 'warn');

function pcAndServer() {
  const { contract } = you;
  const debug = you.frame.game?.debug;
  const steps = contract && contractSteps(contract);
  return [
    h('div', null, h('h2', null, 'Lag'), lagCard()),
    rows(
      contract && row('Contract', contract.title + (steps ? ` (${steps})` : '')),
      row('Do now', contract?.objective),
      row('Game server', debug?.shard_name),
      row('Graphics memory', graphicsMemory(debug?.vram)),
    ),
  ];
}

// ---- The tab ----

export function myShip() {
  const shown = shownView();
  const head = h('div', { class: 'head' }, heading(shown), pick('What to show', VIEWS, shown, showView));
  if (!you.frame) {
    return h(
      'div',
      { class: 'columns waiting', key: 'waiting' },
      panel({ label: 'You' }, heading('ship'), quiet(obstacle()?.more ?? 'Waiting for the game…')),
      panel({ label: 'Buttons' }, allButtons(false)),
    );
  }
  if (shown === 'all') return h('div', { class: 'columns one', key: shown }, allReadings(head));
  if (shown === 'engineering') {
    return h('div', { class: 'columns engineering', key: shown }, engineering(head));
  }
  const isBody = shown === 'body';
  return h(
    'div',
    { class: 'columns you', key: shown },
    panel({ label: 'You' }, head, figure(shown)),
    panel({ label: isBody ? 'Your body' : 'Flight', look: 'scroll' }, isBody ? bodyNumbers() : shipNumbers()),
    panel({ label: 'Systems and server', look: 'scroll' }, jump(), landingMeter(), pcAndServer(), systems()),
    panel({ label: 'Buttons' }, allButtons(isBody)),
  );
}
