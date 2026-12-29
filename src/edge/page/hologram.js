// The hologram on the screen: one finger turns the ship, two fingers zoom and move it, and a tap picks a system. It
// draws only when something changed and stands still when nothing does, so it takes nothing from the game.
import { PARTS } from './components.js';
import { h } from './dom.js';
import { drawShip } from './drawn-ship.js';
import { shapeFromFolder } from './folder.js';
import { isLit, lamp, ship } from './frame.js';
import { HologramDrawing } from './gl.js';
import { systemsOf } from './systems.js';
import { update } from './ui.js';

const clamp = (value, least, most) => Math.max(least, Math.min(most, value));

// ---- How you look at the ship ----

export const VIEWS = {
  Front: { yaw: 0.86, pitch: 0.36, zoom: 1.6, x: 0, y: 0.05 },
  Top: { yaw: Math.PI, pitch: Math.PI / 2, zoom: 1.12, x: 0, y: 0 },
  Side: { yaw: Math.PI / 2, pitch: 0.06, zoom: 1.5, x: 0, y: 0.03 },
  Back: { yaw: Math.PI - 0.86, pitch: 0.36, zoom: 1.6, x: 0, y: 0.05 },
};
const TURNING_MS = 260;

/** Where you look from. Two drawings next to each other share one, so they turn together. */
export class Turntable {
  now = { ...VIEWS.Front };
  #followers = new Set();
  #turning = 0;

  /** Calls `redraw` after each change, until the function that this gives back is called. */
  follow(redraw) {
    this.#followers.add(redraw);
    return () => this.#followers.delete(redraw);
  }

  set(change) {
    Object.assign(this.now, change);
    this.#followers.forEach((redraw) => redraw());
  }

  /** Turns to one of VIEWS, the short way round. */
  turnTo(name) {
    const from = { ...this.now };
    const to = { ...VIEWS[name] };
    const round = Math.PI * 2;
    to.yaw = from.yaw + ((((to.yaw - from.yaw + Math.PI) % round) + round) % round) - Math.PI;
    const start = performance.now();
    const step = (time) => {
      const done = clamp((time - start) / TURNING_MS, 0, 1);
      const eased = 1 - (1 - done) ** 3;
      this.set(Object.fromEntries(Object.keys(to).map((key) => [key, from[key] + (to[key] - from[key]) * eased])));
      if (done < 1) this.#turning = requestAnimationFrame(step);
    };
    this.stop();
    this.#turning = requestAnimationFrame(step);
  }

  stop() {
    cancelAnimationFrame(this.#turning);
  }

  zoom(by) {
    this.set({ zoom: clamp(this.now.zoom * by, 0.6, 9) });
  }
}

// ---- Colors ----

const COLORS = {
  good: [0.5, 0.82, 0.52], off: [0.42, 0.46, 0.52], minor: [1, 0.68, 0.26], major: [1, 0.38, 0.3],
  unknown: [0.5, 0.58, 0.66], picked: [0.98, 0.98, 0.94], cargo: [0.42, 0.5, 0.58],
  glass: [0.86, 0.94, 1],
};
function hullColor(hull) {
  if (hull === null || hull >= 0.6) return [0.5, 0.75, 1];
  return hull >= 0.3 ? [1, 0.68, 0.32] : [1, 0.42, 0.36];
}

/** A color and a brightness for each of PARTS. `isDark` is the dark half of a flashing light. */
function lookOf({ systems, hull, isHit, picked, shields }, isDark) {
  const colorOf = (part) => {
    if (part === 'hull' || part === 'detail') return isHit ? COLORS.major : hullColor(hull);
    if (part === 'glass') return COLORS.glass;
    if (part === 'cargo') return COLORS.cargo;
    const state = systems.find((system) => system.name === part)?.state ?? 'unknown';
    return picked === part && (state === 'good' || state === 'unknown') ? COLORS.picked : COLORS[state];
  };
  const glowOf = (part) => {
    if (part === 'hull' || part === 'glass') return 1;
    if (part === 'detail') return 0.45;
    if (part === 'cargo') return 0.35;
    const { state = 'unknown', isFlashing } = systems.find((system) => system.name === part) ?? {};
    const isWeak = state === 'off' || state === 'unknown';
    return (picked && picked !== part ? 0.5 : 1) * (isWeak ? 0.6 : 1) * (isFlashing && isDark ? 0.35 : 1);
  };
  return { colors: new Float32Array(PARTS.flatMap(colorOf)), glow: new Float32Array(PARTS.map(glowOf)), shields };
}

/** What can be seen of a state. While this stays the same there is nothing to draw. */
const visible = ({ systems, hull, isHit, picked, shields }) =>
  JSON.stringify([
    systems.map(({ name, state, isFlashing }) => [name, state, isFlashing]),
    hullColor(hull),
    isHit,
    picked,
    shields.map(({ level, isStruck }) => [Math.round(level * 50), isStruck]),
  ]);

// ---- One canvas ----

const TAP_MS = 600;
const TAP_MOVES = 9;
/** How far from a part a tap may be, in pixels. */
const TAP_REACH = 46;
const FLASH_MS = 450;
/** Half the height of a ship that just fits, where 1 is half its longest way across. */
const TALL = 0.55;

class Stage {
  #canvas;
  #drawing;
  #options;
  #state = null;
  #asked = 0;
  #isDark = false;
  #ends = [];
  #fit = 1;
  #fingers = new Map();
  #tap = null;

  /**
   * `Drawing` is HologramDrawing or PlainDrawing. Without `turntable` the ship stands still, seen from `from`. `onTap`
   * gets the system that was tapped, or null. `onDrawn` gets the drawing, for what lies over it. `room` gives the width
   * that something else takes.
   */
  constructor(canvas, { Drawing, ...options }) {
    this.#canvas = canvas;
    this.#options = options;
    this.#drawing = new Drawing(canvas);
    const resized = new ResizeObserver(() => this.ask());
    resized.observe(canvas);
    this.#ends.push(() => resized.disconnect());
    this.#listen('webglcontextlost', () => options.onBroken());
    const flashing = setInterval(() => this.#flash(), FLASH_MS);
    this.#ends.push(() => clearInterval(flashing));
    if (options.turntable) this.#followFingers(options.turntable);
  }

  #listen(name, listener) {
    this.#canvas.addEventListener(name, listener);
    this.#ends.push(() => this.#canvas.removeEventListener(name, listener));
  }

  /** `state.ship` is what the drawing takes, and `state.look` what `lookOf` takes. */
  show(state) {
    const before = this.#state;
    this.#state = state;
    if (state.ship !== before?.ship) this.#drawing.setShip(state.ship);
    else if (state.look && visible(state.look) === visible(before.look)) return;
    this.ask();
  }

  ask() {
    if (!this.#asked) this.#asked = requestAnimationFrame(() => this.#draw());
  }

  #draw() {
    this.#asked = 0;
    const canvas = this.#canvas;
    const { turntable, from, room, onDrawn } = this.#options;
    // Not sharper than this: it has to stay light beside a game.
    const sharp = Math.min(window.devicePixelRatio, 1.5);
    const [width, height] = [canvas.clientWidth, canvas.clientHeight].map((size) => Math.round(size * sharp));
    if (!width || !height || !this.#state) return;
    if (canvas.width !== width || canvas.height !== height) Object.assign(canvas, { width, height });
    const free = canvas.clientWidth - (room?.() ?? 0);
    // A ship with tall wings is higher than it is long.
    const isTall = Math.min(1, TALL / (this.#state.ship.half?.[1] ?? 0));
    this.#fit = turntable ? clamp(free / canvas.clientHeight / 1.5, 0.5, 1) * isTall : 1;
    const place = turntable?.now ?? from;
    const look = this.#state.look && lookOf(this.#state.look, this.#isDark);
    this.#drawing.draw({ ...place, zoom: place.zoom * this.#fit }, look);
    onDrawn?.(this.#drawing, this.#state);
  }

  #flash() {
    const isFlashing = this.#state?.look?.systems.some((system) => system.isFlashing);
    if (!isFlashing || document.hidden || matchMedia('(prefers-reduced-motion: reduce)').matches) return;
    this.#isDark = !this.#isDark;
    this.ask();
  }

  #followFingers(turntable) {
    this.#ends.push(turntable.follow(() => this.ask()));
    this.#listen('pointerdown', (event) => {
      this.#canvas.setPointerCapture(event.pointerId);
      turntable.stop();
      if (this.#fingers.size < 2) this.#fingers.set(event.pointerId, [event.clientX, event.clientY]);
      const isFirst = this.#fingers.size === 1;
      this.#tap = isFirst ? { x: event.clientX, y: event.clientY, at: event.timeStamp } : null;
    });
    this.#listen('pointermove', (event) => this.#move(event, turntable));
    this.#listen('pointerup', (event) => {
      const wasTap = this.#tap && event.timeStamp - this.#tap.at < TAP_MS;
      this.#release(event);
      if (wasTap) this.#options.onTap?.(this.#systemAt(event));
    });
    this.#listen('pointercancel', (event) => this.#release(event));
    this.#listen('wheel', (event) => {
      event.preventDefault();
      turntable.zoom(Math.exp(-event.deltaY * 0.0012));
    });
  }

  #release({ pointerId }) {
    this.#fingers.delete(pointerId);
    this.#tap = null;
  }

  #move(event, turntable) {
    if (!this.#fingers.has(event.pointerId)) return;
    const isStill = this.#tap && Math.hypot(event.clientX - this.#tap.x, event.clientY - this.#tap.y) < TAP_MOVES;
    if (isStill) return;
    this.#tap = null;
    const before = this.#grip();
    this.#fingers.set(event.pointerId, [event.clientX, event.clientY]);
    const after = this.#grip();
    const [dx, dy] = [after.x - before.x, after.y - before.y];
    const { yaw, pitch, x, y, zoom } = turntable.now;
    if (this.#fingers.size === 1) {
      turntable.set({ yaw: yaw + dx * 0.0085, pitch: clamp(pitch + dy * 0.0075, -Math.PI / 2, Math.PI / 2) });
      return;
    }
    if (before.apart > 20 && after.apart > 20) turntable.zoom((after.apart / before.apart) ** 1.15);
    const perPixel = 2 / Math.min(this.#canvas.clientWidth, this.#canvas.clientHeight) / zoom / this.#fit;
    turntable.set({ x: clamp(x + dx * perPixel, -1.6, 1.6), y: clamp(y - dy * perPixel, -1.2, 1.2) });
  }

  /** The middle between the fingers, and how far apart they are. */
  #grip() {
    const [a, b = a] = [...this.#fingers.values()];
    return { x: (a[0] + b[0]) / 2, y: (a[1] + b[1]) / 2, apart: Math.hypot(a[0] - b[0], a[1] - b[1]) };
  }

  #systemAt({ clientX, clientY }) {
    const { left, top } = this.#canvas.getBoundingClientRect();
    const { ship: shown, look } = this.#state;
    let [nearest, reach] = [null, TAP_REACH];
    for (const spot of shown.spots) {
      if (!look.systems.some((system) => system.name === spot.system)) continue;
      const [x, y] = this.#drawing.project(spot.place);
      // Guns and missiles are many and small, so they don't win from what is behind them.
      const bonus = spot.kind === 'gun' || spot.kind === 'missile' ? 0 : 8;
      const distance = Math.hypot(x - clientX + left, y - clientY + top) - bonus;
      if (distance < reach) [nearest, reach] = [spot.system, distance];
    }
    return nearest;
  }

  end() {
    cancelAnimationFrame(this.#asked);
    this.#ends.forEach((end) => end());
    this.#drawing.end();
  }
}

/** A canvas that lives as long as it is on the page. `describe` gives its element, with the state to show. */
export function stage(name, options) {
  let running = null;
  let newest = null;
  const made = (canvas) => {
    try {
      running = new Stage(canvas, options);
      running.show(newest);
    } catch {
      options.onBroken();
    }
    return () => {
      running?.end();
      running = null;
    };
  };
  return {
    describe(state, props) {
      newest = state;
      running?.show(state);
      return h('canvas', { key: name, made, role: 'img', ...props });
    },
  };
}

// ---- Whether this browser can draw it at all ----

let isBroken = false;
export const canDraw = () => !isBroken;
export function broken() {
  isBroken = true;
  update();
}

const drawings = new WeakMap();
/** The drawing of a ship. It is made once, and again when a model from your own folder comes or goes. */
export function drawingFor(layout) {
  const model = shapeFromFolder(layout);
  if (drawings.get(layout)?.model !== model) drawings.set(layout, { model, drawing: drawShip(layout, model) });
  return drawings.get(layout).drawing;
}

const small = stage('small hologram', {
  Drawing: HologramDrawing,
  from: { ...VIEWS.Top, zoom: 0.66 },
  onBroken: broken,
});

/** The ship from above, inside the shield ring. Null when there is no drawing of it. */
export function smallHologram(layout, frame) {
  if (!layout || !canDraw()) return null;
  const look = {
    systems: systemsOf(frame, layout),
    hull: ship(frame).health ?? null,
    isHit: isLit(lamp(frame, 'hit')),
    picked: null,
    shields: [],
  };
  return small.describe({ ship: drawingFor(layout), look }, { class: 'small-hologram', 'aria-hidden': 'true' });
}
