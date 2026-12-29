// The engineering view of your own ship: the hologram with a label for each system. Beside it is everything that the
// game says about the one you picked, with its buttons.
import { keys, lastAnswer, readyLine } from './buttons.js';
import { draw, h } from './dom.js';
import { drawingOf } from './drawing.js';
import { shipRing } from './figures.js';
import { shapeFromFolder } from './folder.js';
import { FACE_NAMES, capital, isLit, lamp, quantumState, shieldFaces, ship } from './frame.js';
import { HologramDrawing } from './gl.js';
import { Turntable, VIEWS, broken, canDraw, drawingFor, stage } from './hologram.js';
import { closeLoader, isLoaderOpen, loaderPanel, openLoader, realShip } from './real-ship.js';
import { layoutOf } from './ships.js';
import { SYSTEMS, systemsOf } from './systems.js';
import { bar, chip, help, panel, quiet, row, rows, update } from './ui.js';
import { you } from './you.js';

/** The buttons for the systems, power first. */
const KEYS = [
  ...new Set([
    'v_power_toggle_weapons', 'v_power_toggle_shields', 'v_power_toggle_thrusters', 'v_power_toggle',
    ...SYSTEMS.flatMap((system) => system.actions),
  ]),
];

let picked = null;
function choosePart(name) {
  picked = name;
  closeLoader();
  update();
}

const turntable = new Turntable();

// ---- The hologram with its labels ----

const labels = new Map();
let lines = null;

/** The width that the labels take, so that the ship fits between them. */
function labelsWidth() {
  if (!lines?.clientWidth) return 0;
  const widest = (side) =>
    Math.max(0, ...SYSTEMS.filter((each) => each.side === side).map((each) => labels.get(each.name)?.offsetWidth ?? 0));
  return widest('left') + widest('right');
}

/** The lines from the labels to the parts. They follow the ship while it turns. */
function drawLines(drawing, { ship: { spots }, look }) {
  const frame = lines?.getBoundingClientRect();
  if (!frame?.width) return;
  const out = [];
  for (const { name, state } of look.systems) {
    const label = labels.get(name)?.getBoundingClientRect();
    const mine = spots.filter((spot) => spot.system === name);
    if (!label || !mine.length) continue;
    const isLeft = label.left + label.width / 2 < frame.left + frame.width / 2;
    const from = [(isLeft ? label.right : label.left) - frame.left, label.top + label.height / 2 - frame.top];
    const places = mine.map((spot) => ({ spot, at: drawing.project(spot.place) }));
    const main = places.filter(({ spot }) => !/retro|vtol|missile|qtank/.test(spot.kind));
    const distance = ({ at }) => Math.hypot(at[0] - from[0], at[1] - from[1]);
    const nearest = (main.length ? main : places).reduce((a, b) => (distance(b) < distance(a) ? b : a));
    const lookOfLine = picked === name ? 'picked' : picked ? `${state} weak` : state;
    const [x, y] = nearest.at.map((value) => value.toFixed(1));
    const bend = from[0] + (isLeft ? 18 : -18);
    out.push(
      h(
        'g',
        { key: name, class: lookOfLine },
        h('path', { d: `M${from[0].toFixed(1)} ${from[1].toFixed(1)}H${bend.toFixed(1)}L${x} ${y}` }),
        (picked === name ? places : [nearest]).map(({ at }) => h('circle', { cx: at[0], cy: at[1], r: 3.5 })),
      ),
    );
  }
  draw(lines, out);
}

const hologram = stage('hologram', {
  Drawing: HologramDrawing,
  turntable,
  onTap: choosePart,
  onDrawn: drawLines,
  room: labelsWidth,
  onBroken: broken,
});

const label = ({ name, label: text, state, text: words }) =>
  h(
    'button',
    {
      key: name,
      type: 'button',
      class: `label ${state}`,
      'aria-pressed': String(picked === name),
      onclick: () => choosePart(picked === name && !isLoaderOpen() ? null : name),
      made: (node) => {
        labels.set(name, node);
        return () => labels.delete(name);
      },
    },
    h('b', null, text),
    h('span', null, words),
  );

function holdLines(node) {
  lines = node;
  return () => {
    lines = null;
  };
}

function shipView(layout, systems) {
  const now = ship(you.frame);
  const { hit } = you.flight;
  const struck = hit?.sides ?? [];
  const faces = shieldFaces(you.frame) ?? [];
  const isHit = isLit(lamp(you.frame, 'hit')) || hit?.what === 'hull';
  const hull = now.health ?? null;
  const side = (name) => h('div', { class: name }, systems.filter((system) => system.side === name).map(label));
  const allLabels = h('div', { class: 'labels' }, side('left'), side('right'));
  if (!layout || !canDraw()) {
    return h(
      'div',
      { class: 'hologram flat', key: 'flat' },
      shipRing({ hull, faces, struck, isHit }),
      allLabels,
      h('p', { class: 'small muted' }, noDrawing()),
    );
  }
  const names = FACE_NAMES[faces.length] ?? [];
  const shields = faces.map((level, i) => ({ level, isStruck: struck.includes(names[i]) }));
  const state = { ship: drawingFor(layout), look: { systems, hull, isHit, picked, shields } };
  return h(
    'div',
    { class: 'hologram', key: 'hologram' },
    hologram.describe(state, { 'aria-label': `The ${layout.name}` }),
    h('svg', { class: 'lines', 'aria-hidden': 'true', isOwn: true, made: holdLines }),
    allLabels,
  );
}

const noDrawing = () => (canDraw() ? 'There’s no hologram for this ship yet.' : 'This screen can’t draw in 3D.');

// ---- What is beside it ----

const PART_NAMES = {
  plant: 'Power plant', cooler: 'Cooler', shield: 'Shield generator', drive: 'Quantum drive', radar: 'Radar',
  life: 'Life support', gravity: 'Gravity generator', tank: 'Hydrogen tank', qtank: 'Quantum tank',
  main: 'Main engine', retro: 'Braking engine', vtol: 'VTOL engine', mav: 'Steering thruster', gun: 'Gun',
  turret: 'Turret', missile: 'Missile rack', tool: 'Tool arm',
};

/** Where the parts of one line are: "front, both sides". */
function places(parts) {
  const has = (side) => parts.some((part) => part.sides.includes(side));
  const pair = (a, b, both) => (has(a) && has(b) ? both : has(a) ? a : has(b) && b);
  return [
    pair('front', 'rear', 'front and rear'), pair('top', 'bottom', 'top and bottom'),
    pair('left', 'right', 'both sides'),
  ];
}

/** Puts what is the same together. */
function groupBy(list, nameOf) {
  const groups = new Map();
  for (const each of list) {
    const name = nameOf(each);
    groups.set(name, [...(groups.get(name) ?? []), each]);
  }
  return [...groups.values()];
}

function fittedParts(system, layout) {
  const mine = layout?.parts.filter((part) => part.system === system) ?? [];
  if (!mine.length) return null;
  const groups = groupBy(mine, ({ kind, name, size }) => (name ? `${kind} ${name} ${size}` : kind));
  const line = (parts) => {
    const [{ kind, name, size }] = parts;
    const count = parts.length > 1 ? `${parts.length} x ` : '';
    const where = kind === 'mav' ? [] : places(parts);
    const facts = [name && size && `S${size}`, ...where].filter(Boolean).join(', ');
    return row(count + (name || PART_NAMES[kind]), facts || ' ');
  };
  return h('div', null, h('h3', null, 'Fitted from the factory'), rows(...groups.map(line)));
}

function guns() {
  const all = you.frame.weapons?.weapons ?? [];
  if (!all.length) return null;
  const line = (same) => {
    const ready = same.filter((gun) => gun.ready_to_fire).length;
    if (!same.some((gun) => gun.is_powered)) return row(same[0].name, 'No power', 'muted');
    return row(same[0].name, `${ready} of ${same.length} ready`, ready === same.length ? 'good' : 'warn');
  };
  return h('div', null, h('h3', null, 'Guns this seat controls'), rows(...groupBy(all, (gun) => gun.name).map(line)));
}

/** The numbers that belong to one system. */
const NUMBERS = {
  shields() {
    const faces = shieldFaces(you.frame) ?? [];
    return h('div', { class: 'bars' }, faces.map((level, i) => bar(capital(FACE_NAMES[faces.length][i]), level)));
  },
  fuel({ state }) {
    const { hydrogen_fuel = 0, quantum_fuel = null } = ship(you.frame).flight?.instruments ?? {};
    const isKnown = state !== 'unknown';
    return [
      h('div', { class: 'bars' }, bar('Hydrogen', isKnown ? hydrogen_fuel : null), bar('Quantum', quantum_fuel)),
      !isKnown && quiet('The game shows hydrogen only at the pilot seat with the engines on.'),
    ];
  },
  thrusters() {
    const boost = ship(you.frame).flight?.instruments?.boost;
    return boost && bar(boost.engaged ? 'Boost, on' : 'Boost', boost.reserves ?? 0);
  },
  weapons: guns,
  quantum() {
    if (quantumState(you.frame) !== 'ALIGNING') return null;
    const { spool_ratio = 0, calibration_ratio = 0 } = ship(you.frame).quantum_travel;
    return h('div', { class: 'bars' }, bar('Drive', spool_ratio), bar('Aim', calibration_ratio));
  },
};

function details(system, layout) {
  const { name, label: title, state, text, actions } = system;
  const isWarning = (state === 'minor' || state === 'major') && name !== 'fuel';
  return [
    h('div', { class: 'head' }, h('h2', { class: 'big' }, title), chip('All systems', () => choosePart(null))),
    h('p', { class: `lead ${state}`, role: 'status' }, text),
    isWarning &&
      h('p', { class: 'small muted' }, 'This is the ship’s warning light. It can also come on without damage.'),
    actions.length > 0 && [readyLine(), keys(actions)],
    h('div', { class: 'scroll stack', key: name }, NUMBERS[name]?.(system), fittedParts(name, layout)),
    lastAnswer(),
  ];
}

/** Nothing picked: what warns, and the buttons for all systems. */
function overview(systems, layout) {
  const now = ship(you.frame);
  const warnings = systems.filter(({ state }) => state === 'minor' || state === 'major');
  const count = warnings.length === 1 ? '1 warning' : `${warnings.length} warnings`;
  return [
    h('h2', { class: 'big' }, warnings.length ? count : 'No ship warnings'),
    warnings.length > 0 &&
      h(
        'div',
        { class: 'keys' },
        warnings.map(({ name, label: title, state, text }) =>
          h(
            'button',
            { type: 'button', class: `key ${state}`, key: name, onclick: () => choosePart(name) },
            h('b', null, title),
            h('span', null, text),
          ),
        ),
      ),
    h(
      'div',
      { class: 'bars' },
      bar('Hull', now.health ?? null),
      bar('Shields', now.shields ? now.shields.level ?? 0 : null),
    ),
    readyLine(),
    h('div', { class: 'scroll stack' }, keys(KEYS)),
    lastAnswer(),
    h(
      'div',
      { class: 'chips' },
      layout && canDraw() && chip('Official ship models', openLoader, { look: 'outline' }),
      aboutView(layout),
    ),
  ];
}

/** Whose shape the blue ship has. */
function aboutShape(layout) {
  const estimate = 'The parts inside are real. Where each one sits is our estimate.';
  if (shapeFromFolder(layout)) {
    return [
      h('p', null, h('b', null, 'The blue ship is a model from the folder that you picked on this PC.')),
      h('p', null, 'It stays on this PC. The design of the ship belongs to Cloud Imperium.'),
      h('p', null, estimate),
    ];
  }
  if (drawingOf(layout.class_name)) {
    return [
      h('p', null, h('b', null, 'The blue ship is a fan-made drawing, not a model from the game.')),
      h(
        'p',
        null,
        'Sokren drew it by hand for SC Telemetry Deck (MPL 2.0, github.com/Sokren/sc-telemetry-deck). The design of ' +
          'the ship belongs to Cloud Imperium.',
      ),
      h('p', null, estimate),
    ];
  }
  const size = [layout.length, layout.width, layout.height].map(Math.round).join(' x ');
  return [
    h('p', null, h('b', null, 'The blue ship is our schematic, not the ship’s real shape.')),
    h('p', null, `Its size (${size} m), engines, guns and parts are real. Where a part sits is our estimate.`),
  ];
}

function aboutView(layout) {
  if (!layout || !canDraw()) {
    return help('About this view', h('p', null, noDrawing(), ' Tap a system for its parts and buttons.'));
  }
  return help(
    'About this view',
    aboutShape(layout),
    h('p', null, 'The game reports each system as a whole, not each part. Tap a system for its parts and buttons.'),
    h('p', null, 'One finger turns the ship. Two fingers zoom and move it.'),
    h(
      'p',
      { class: 'small muted' },
      'Ship data: Star Citizen Wiki, api.star-citizen.wiki. Unofficial, not made or endorsed by Cloud Imperium.',
    ),
  );
}

// ---- The view ----

export function engineering(head) {
  const now = ship(you.frame);
  if (!now) return panel({ label: 'Engineering' }, head, quiet('Sit in a ship to see its systems here.'));
  const layout = layoutOf(now);
  const systems = systemsOf(you.frame, layout);
  const chosen = systems.find((system) => system.name === picked);
  const isDrawn = layout && canDraw();
  const real = isDrawn && realShip(layout, turntable);
  let beside = overview(systems, layout);
  if (isLoaderOpen()) beside = loaderPanel(layout);
  else if (chosen) beside = details(chosen, layout);
  return [
    panel(
      { label: 'Engineering' },
      head,
      h('div', { class: real ? 'pair' : 'single' }, real, shipView(layout, systems)),
      isDrawn &&
        h(
          'div',
          { class: 'chips' },
          Object.keys(VIEWS).map((name) => chip(name, () => turntable.turnTo(name))),
          h('p', { class: 'hint' }, 'One finger turns, two zoom and move.'),
        ),
    ),
    panel({ label: isLoaderOpen() ? 'Official ship models' : chosen?.label ?? 'Systems', look: 'stack' }, beside),
  ];
}
