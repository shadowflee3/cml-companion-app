// Our own drawing of a ship, made from facts: its length, width and height, whether it has wings, fins and wheels, and
// which engines, guns and components it has. It isn't the ship's real shape. Parts are on the side that the ship's data
// says; the others sit where such parts usually are, from nose to tail.
import { Pen, unit } from './pen.js';

export const PARTS = [
  'hull', 'power', 'cooling', 'shields', 'quantum', 'radar', 'life', 'gravity', 'fuel', 'weapons', 'thrusters', 'cargo',
];
const partNumber = (system) => PARTS.indexOf(system);
const HULL = partNumber('hull');
const THRUSTERS = partNumber('thrusters');
const WEAPONS = partNumber('weapons');
const CARGO = partNumber('cargo');

const clamp = (value, least, most) => Math.max(least, Math.min(most, value));
const BOTH_SIDES = [-1, 1];

/** How the hull gets thinner from tail to nose: [how far along, width, height]. */
const HULLS = {
  dart: [
    [0, 0.5, 0.6], [0.06, 0.72, 0.8], [0.22, 0.95, 0.95], [0.42, 1, 1], [0.6, 0.86, 0.94], [0.74, 0.62, 0.74],
    [0.87, 0.38, 0.46], [0.96, 0.18, 0.22], [1, 0.05, 0.08],
  ],
  wedge: [
    [0, 0.72, 0.7], [0.05, 0.9, 0.88], [0.25, 1, 1], [0.5, 0.96, 1], [0.68, 0.82, 0.86], [0.82, 0.62, 0.62],
    [0.93, 0.42, 0.4], [1, 0.24, 0.2],
  ],
  blunt: [
    [0, 0.78, 0.78], [0.04, 0.94, 0.94], [0.3, 1, 1], [0.62, 1, 1], [0.78, 0.92, 0.92], [0.9, 0.76, 0.72],
    [0.97, 0.56, 0.5], [1, 0.42, 0.36],
  ],
};
function hullKind({ ground, job, length }) {
  if (ground || job === 'work') return HULLS.blunt;
  if (job === 'carry') return HULLS.wedge;
  return length >= 70 ? HULLS.wedge : HULLS.dart;
}

/** Where a part sits: -1, 0 or 1 from left to right, from bottom to top, and from rear to front. */
const sideOf = ({ sides }) => (sides.includes('left') ? -1 : sides.includes('right') ? 1 : 0);
const heightOf = ({ sides }) => (sides.includes('top') ? 1 : sides.includes('bottom') ? -1 : 0);
const alongOf = ({ sides }) => (sides.includes('front') ? 1 : sides.includes('rear') ? -1 : 0);

/**
 * Gives the triangles and lines of the hull and of everything else, and `spots`: where each part sits, for the labels
 * and for a tap. All of it fits in a ball of size 1. x points to the left, y up and z to the front.
 */
export function drawShip(ship) {
  const plan = new Plan(ship);
  if (ship.ground) plan.groundHull();
  else plan.hullAndCockpit();
  if (plan.hasPods) plan.pods();
  plan.wingsAndFins();
  if (ship.ground) plan.wheels();
  plan.mainEngines();
  plan.smallEngines();
  plan.guns();
  plan.turrets();
  plan.missiles();
  plan.tools();
  plan.components();
  plan.cargo();
  return plan.finish();
}

class Plan {
  hull = new Pen();
  parts = new Pen();
  spots = [];
  #counts = new Map();

  constructor(ship) {
    const { length: L, width: W, height: H, ground, wings, fins, job } = ship;
    this.ship = ship;
    this.isWinged = wings > 0;
    const isSmall = L < 32;
    const isBig = L >= 70;

    this.hullWidth = W * (isSmall ? 0.62 : 0.46);
    if (this.isWinged) this.hullWidth = clamp(W * 0.27, L * 0.1, L * 0.3);
    if (ground) this.hullWidth = W * 0.62;
    const share = fins || wings === 4 ? 0.56 : 0.74;
    this.hullHeight = ground ? H * 0.42 : Math.min(H * share, this.hullWidth * (isBig ? 1 : 1.15));
    this.lift = ground ? -H * 0.02 : 0;
    this.shape = hullKind(ship);

    // Wide ships without wings have a pod on each side, which carries the engines.
    const enginesAtSides = this.of('main').some(sideOf);
    this.hasPods = !this.isWinged && !ground && (enginesAtSides || W > this.hullWidth * 1.7);
    this.podWidth = this.hasPods ? ((W - this.hullWidth) / 2) * 0.72 : 0;
    this.podX = this.hasPods ? W / 2 - this.podWidth / 2 : 0;
    this.podHeight = this.hasPods ? Math.min(H * 0.55, this.podWidth * 1.5) : 0;
    this.podLength = L * (job === 'carry' ? 0.86 : 0.62);
    this.podZ = job === 'carry' ? 0 : -L * 0.13;
    this.podY = -H * 0.04;

    this.wingY = this.lift - this.hullHeight * 0.06;

    const most = this.hasPods ? this.podWidth * 0.36 : this.hullHeight * 0.42;
    const engines = this.of('main').length;
    const usual = Math.sqrt(this.hullWidth * this.hullHeight) * (engines > 4 ? 0.2 : 0.26);
    this.engine = clamp(usual, L * 0.012, most);
  }

  of(...kinds) {
    return this.ship.parts.filter((part) => kinds.includes(part.kind));
  }

  /** How many parts asked for this name before. */
  count(name) {
    const before = this.#counts.get(name) ?? 0;
    this.#counts.set(name, before + 1);
    return before;
  }

  spot(system, kind, place, radius) {
    this.spots.push({ system, kind, place, radius });
  }

  /** The hull at a place along the ship: half its width, half its height, and how high its middle is. */
  at(z) {
    const t = clamp(z / this.ship.length + 0.5, 0, 1);
    const i = Math.max(1, this.shape.findIndex((step) => step[0] >= t));
    const [a, b] = [this.shape[i - 1], this.shape[i]];
    const k = (t - a[0]) / (b[0] - a[0] || 1);
    return {
      x: (this.hullWidth / 2) * (a[1] + (b[1] - a[1]) * k),
      y: (this.hullHeight / 2) * (a[2] + (b[2] - a[2]) * k),
      middle: this.#middle(t),
    };
  }

  /** The nose hangs a little. */
  #middle(t) {
    return this.lift + (t > 0.6 ? -(t - 0.6) * this.hullHeight * 0.35 : 0);
  }

  // ---- The hull ----

  groundHull() {
    const { length: L, width: W, height: H } = this.ship;
    const rib = (z, width, height, y) => ({ z: z * L, width, height, y });
    const chassis = [[-0.48, 0.8], [-0.44, 1], [0.36, 1], [0.47, 0.72]];
    const cabin = [[-0.3, 0.8], [-0.24, 0.95], [0.06, 1], [0.24, 0.5]];
    this.hull.skin(chassis.map(([z, k]) => rib(z, W * 0.66 * k, H * 0.34 * k, -H * 0.06)), 5, HULL, 16);
    this.hull.skin(
      cabin.map(([z, k]) => rib(z, W * 0.56 * Math.sqrt(k), H * 0.48 * k, H * 0.1 + H * 0.2 * k)), 4, HULL, 16,
    );
  }

  hullAndCockpit() {
    const { length: L, job } = this.ship;
    const roundness = { fight: 2.6, other: 2.3 }[job] ?? 4.5;
    const ribs = this.shape.map(([t, width, height]) => ({
      z: (t - 0.5) * L,
      width: this.hullWidth * width,
      height: this.hullHeight * height,
      y: this.#middle(t),
    }));
    this.hull.skin(ribs, roundness, HULL);
    if (L >= 45) this.#bridge();
    else this.#canopy();
  }

  #bridge() {
    const { length: L, height: H, job } = this.ship;
    const z = (job === 'carry' ? 0.3 : 0.02) * L;
    const { x, y, middle } = this.at(z);
    const width = x * 0.9;
    const height = Math.min(H * 0.24, y * 0.8);
    const base = y + middle - height * 0.2;
    const across = (half, up, along) => [[-half, up, along], [half, up, along]];
    const [rearTop, frontTop] = [y + middle + height, y + middle + height * 0.7];
    this.hull.block(
      [...across(width, base, z - L * 0.1), ...across(width * 0.8, rearTop, z - L * 0.08).reverse()],
      [...across(width * 0.8, base, z + L * 0.07), ...across(width * 0.55, frontTop, z + L * 0.03).reverse()],
      HULL,
    );
  }

  #canopy() {
    const { length: L, job } = this.ship;
    const z = (job === 'work' || job === 'carry' ? 0.33 : 0.17) * L;
    const { x, y, middle } = this.at(z);
    const half = L * (L < 32 ? 0.12 : 0.08);
    const ribs = [-1, -0.6, 0, 0.6, 1].map((t) => {
      const round = Math.sqrt(1.02 - t * t);
      return { z: z + t * half, width: x * 1.15 * round, height: y * 1.1 * round, y: middle + y * 0.72 };
    });
    this.hull.skin(ribs, 2, HULL, 12, 2);
  }

  pods() {
    const { length: L } = this.ship;
    const shape = [[0, 0.7], [0.06, 0.95], [0.5, 1], [0.8, 0.85], [1, 0.4]];
    for (const side of BOTH_SIDES) {
      const ribs = shape.map(([t, k]) => ({
        x: side * this.podX,
        y: this.podY,
        z: this.podZ + (t - 0.5) * this.podLength,
        width: this.podWidth * k,
        height: this.podHeight * k,
      }));
      this.hull.skin(ribs, 3.4, HULL, 16);
      for (const z of [-0.3 * L, 0.12 * L]) {
        const from = side * this.at(z).x * 0.8;
        const to = side * (this.podX - this.podWidth * 0.3);
        const size = [Math.abs(to - from), this.podHeight * 0.34, L * 0.1];
        this.hull.box([(from + to) / 2, this.podY, z], size, HULL);
      }
    }
  }

  wingsAndFins() {
    const { length: L, width: W, height: H, wings, fins, job } = this.ship;
    const { hullWidth, hullHeight, wingY } = this;
    for (const side of BOTH_SIDES) {
      if (wings === 2) {
        const sweep = { fight: 0.2, other: 0.26 }[job] ?? 0.1;
        const [root, tip] = [side * hullWidth * 0.36, (side * W) / 2];
        const tipY = wingY - H * 0.05;
        this.hull.blade(
          [[root, wingY, L * 0.12], [root, wingY, -L * 0.3]],
          [[tip, tipY, -L * (sweep - 0.1)], [tip, tipY, -L * (sweep + 0.08)]],
          Math.min(H * 0.07, L * 0.025),
          HULL,
        );
      }
      for (const up of wings === 4 ? BOTH_SIDES : []) {
        const [root, tip] = [side * hullWidth * 0.34, (side * W) / 2];
        const rootY = wingY + up * hullHeight * 0.22;
        this.hull.blade(
          [[root, rootY, L * 0.08], [root, rootY, -L * 0.28]],
          [[tip, (up * H) / 2, L * 0.02], [tip, (up * H) / 2, -L * 0.2]],
          L * 0.022,
          HULL,
        );
      }
    }
    // Each fin: which side, and whether it points up or down.
    const places = [
      [],
      [[0, 1]],
      [[-1, 1], [1, 1]],
      [[-1, 1], [1, 1], [0, -1]],
      [[-1, 1], [1, 1], [-1, -1], [1, -1]],
    ];
    for (const [side, up] of places[fins] ?? []) {
      const [root, tip] = [side * hullWidth * 0.36, side * hullWidth * 0.36 + side * hullWidth * 0.22];
      const rootY = this.lift + up * hullHeight * 0.3;
      const tipY = up * H * (up > 0 ? 0.5 : 0.42);
      this.hull.blade(
        [[root, rootY, -L * 0.2], [root, rootY, -L * 0.42]],
        [[tip, tipY, -L * 0.36], [tip, tipY, -L * 0.47]],
        L * 0.016,
        HULL,
        [1, 0, 0],
      );
    }
  }

  /** How high the wing is at a distance from the middle. */
  #wingHeight(x, up) {
    const { width: W, height: H, wings } = this.ship;
    const root = this.hullWidth * 0.34;
    const k = clamp((Math.abs(x) - root) / (W / 2 - root), 0, 1);
    if (wings !== 4) return this.wingY - H * 0.05 * k;
    return this.wingY * (1 - k) + (up || 1) * (this.hullHeight * 0.22 * (1 - k) + (H / 2) * k);
  }

  wheels() {
    const { length: L, width: W, height: H } = this.ship;
    const count = this.ship.wheels || 4;
    const radius = H * 0.27;
    const axles = Math.ceil(count / 2);
    for (let i = 0; i < count; i++) {
      const side = i % 2 ? 1 : -1;
      const z = axles > 1 ? L * (0.32 - (0.64 * Math.floor(i / 2)) / (axles - 1)) : 0;
      const y = -H / 2 + radius;
      const tyre = [[-0.35, 0.7], [-0.3, 1], [0.3, 1], [0.35, 0.7]].map(([d, r]) => [d * radius, r * radius]);
      this.hull.round([side * (W / 2 - radius * 0.35), y, z], 'x', tyre, HULL, 14);
      const axle = [[-W * 0.42, radius * 0.14], [W * 0.42, radius * 0.14]];
      if (side > 0) this.hull.round([0, y, z], 'x', axle, HULL, 6);
    }
  }

  // ---- Engines ----

  mainEngines() {
    const { length: L } = this.ship;
    const { engine, hullWidth, isWinged, hasPods } = this;
    const all = this.of('main');
    const inTheMiddle = all.filter((part) => !sideOf(part));
    for (const part of all) {
      const side = sideOf(part);
      const isMid = part.sides.includes('mid');
      const beside = all.filter(
        (other) =>
          sideOf(other) === side && heightOf(other) === heightOf(part) && other.sides.includes('mid') === isMid,
      );
      const isInPod = hasPods && side !== 0;
      let x = (inTheMiddle.indexOf(part) - (inTheMiddle.length - 1) / 2) * engine * 2.3;
      if (side) {
        const from = isInPod ? this.podX : isWinged ? hullWidth * 0.5 + engine * 1.05 : hullWidth * 0.27;
        x = side * from + (beside.indexOf(part) - (beside.length - 1) / 2) * engine * 1.1;
      }
      const y = this.lift + (isInPod ? this.podY : 0) + heightOf(part) * engine * 1.25;
      if (side && isWinged) {
        const housing = [[-0.47, 0.95], [-0.42, 1.1], [-0.25, 1.15], [-0.08, 1], [0, 0.7]];
        const ribs = housing.map(([t, k]) => ({ x, y, z: t * L, width: engine * 2 * k, height: engine * 2 * k }));
        this.hull.skin(ribs, 2.4, HULL, 12);
      }
      const z = isInPod ? this.podZ - this.podLength / 2 : -L * 0.47;
      const nozzle = [[-1.5, 1.02], [-0.9, 0.92], [0, 0.7], [0.25, 0.5]].map(([d, r]) => [d * engine, r * engine]);
      this.parts.round([x, y, z], 'z', nozzle, THRUSTERS, 14);
      this.spot('thrusters', 'main', [x, y, z - engine * 0.6], engine * 1.2);
    }
  }

  smallEngines() {
    this.of('retro').slice(0, 8).forEach((part) => this.#retro(part));
    this.of('vtol').slice(0, 8).forEach((part) => this.#vtol(part));
    this.of('mav').slice(0, 28).forEach((part) => this.#thruster(part));
  }

  #retro(part) {
    const { length: L } = this.ship;
    const side = sideOf(part);
    const radius = this.engine * 0.45;
    let [x, z] = [this.at(0.34 * L).x * 0.7, 0.34 * L];
    if (this.hasPods) [x, z] = [this.podX, this.podZ + this.podLength * 0.47];
    else if (this.isWinged) [x, z] = [this.hullWidth * 0.5 + this.engine * 1.05, 0.02 * L];
    const y = heightOf(part) * radius * 1.6;
    const steps = [[-radius, radius * 0.6], [radius * 0.6, radius]];
    this.parts.round([side * x, y + (side ? 0 : this.at(z).y * 0.6), z], 'z', steps, THRUSTERS, 10);
    this.spot('thrusters', 'retro', [side * x, y, z], radius);
  }

  #vtol(part) {
    const { length: L } = this.ship;
    const side = sideOf(part);
    const radius = this.engine * 0.62;
    const z = (alongOf(part) || (side ? 0 : 0.2)) * L * 0.27;
    const hull = this.at(z);
    const x = side * (this.hasPods ? this.podX : hull.x * 0.8);
    const y = this.hasPods && side ? this.podY - this.podHeight * 0.42 : hull.middle - hull.y * 0.85;
    this.parts.round([x, y, z], 'y', [[-radius * 0.8, radius], [radius * 0.5, radius * 0.75]], THRUSTERS, 12);
    this.spot('thrusters', 'vtol', [x, y, z], radius);
  }

  #thruster(part) {
    const { length: L, width: W, height: H, wings } = this.ship;
    const side = sideOf(part);
    const up = heightOf(part);
    const along = alongOf(part) || (part.sides.includes('mid') ? 0 : -0.4);
    const isOnWing = part.sides.includes('wing') && this.isWinged;
    const radius = clamp(this.engine * 0.2, L * 0.005, L * 0.0105);
    const size = [radius * 2, radius * 2, radius * 2.6];
    if (isOnWing) {
      const x = side * W * 0.34;
      const y = this.#wingHeight(x, up) + (wings === 4 ? 0 : up * H * 0.05);
      this.parts.box([x, y, (-0.08 + along * 0.05) * L - L * 0.02], size, THRUSTERS);
      return;
    }
    const z = along * 0.33 * L;
    const hull = this.at(z);
    const y = hull.middle + (up || (side ? 0 : 1)) * hull.y * 0.8;
    this.parts.box([side ? this.#flank(side, z) : 0, y, z], size, THRUSTERS);
  }

  /** The outside of the ship at one side. */
  #flank(side, z) {
    const isAtPod = this.hasPods && Math.abs(z - this.podZ) < this.podLength / 2;
    return side * (isAtPod ? this.podX + this.podWidth * 0.42 : this.at(z).x * 0.92);
  }

  // ---- Weapons ----

  guns() {
    const { length: L, width: W, wings } = this.ship;
    const all = this.of('gun');
    for (const part of all) {
      const place = part.sides.join();
      const has = (side) => part.sides.includes(side);
      const n = this.count(`gun ${place}`);
      const length = clamp((part.size || 2) * 0.95, L * 0.05, L * 0.17);
      const radius = length * 0.055;
      // Two guns at the same place in the middle stand next to each other.
      const isPair = !sideOf(part) && all.filter((other) => other.sides.join() === place).length > 1;
      const side = sideOf(part) || (isPair ? (n % 2 ? 1 : -1) : 0);
      const row = sideOf(part) ? n : Math.floor(n / 2);
      const isOnWing = has('wing') && this.isWinged;

      let z = L * 0.16 - row * L * 0.09;
      if (has('wing')) z = -L * 0.02;
      else if (has('front')) z = L * 0.3;
      const hull = this.at(z);
      let x = side * (hull.x + radius * 1.6);
      if (has('tip') && this.isWinged) x = side * W * 0.485;
      else if (isOnWing) x = side * W * (0.33 - row * 0.06);
      let y = hull.middle + (has('top') ? 1 : -1) * hull.y * 0.95;
      if (isOnWing) y = this.#wingHeight(x, heightOf(part)) - (wings === 4 ? 0 : radius * 2);
      else if (side) y = hull.middle - hull.y * 0.25;

      const barrel = [[-length * 0.35, radius * 1.7], [0, radius * 1.7], [0, radius], [length, radius * 0.8]];
      this.parts.round([x, y, z], 'z', barrel, WEAPONS, 8);
      this.spot('weapons', 'gun', [x, y, z + length * 0.4], length * 0.4);
    }
  }

  turrets() {
    const { length: L } = this.ship;
    for (const part of this.of('turret')) {
      const n = this.count(`turret ${part.sides.join()}`);
      const guns = part.guns || 1;
      const radius = clamp(L * 0.026 + guns * L * 0.002, L * 0.02, this.hullHeight * 0.3);
      const side = sideOf(part);
      const along = alongOf(part);
      const z = along ? along * L * (along > 0 ? 0.36 : 0.4) : -L * 0.04 - n * L * 0.16;
      const hull = this.at(z);
      const up = heightOf(part) || (side ? 0 : along > 0 ? -1 : 1);
      const x = side * (this.hasPods ? this.podX : hull.x * 0.95);
      let y = hull.middle + up * hull.y * 0.96;
      if (up && this.hasPods && side) y = this.podY + (up * this.podHeight) / 2;

      if (up >= 0) {
        this.parts.ball([x, y, z], radius, WEAPONS, up > 0);
      } else {
        const bowl = [[-1, 0], [-0.8, 0.6], [-0.3, 0.95], [0, 1]].map(([d, r]) => [d * radius, r * radius]);
        this.parts.round([x, y, z], 'y', bowl, WEAPONS, 12);
      }
      const barrels = Math.min(4, guns);
      const barrel = [[0, radius * 0.13], [radius * 2.6, radius * 0.1]];
      const toTheRear = barrel.map(([d, r]) => [-d, r]).reverse();
      for (let i = 0; i < barrels; i++) {
        const next = (i - (barrels - 1) / 2) * radius * 0.55;
        const muzzle = [x + next, y + (up ? up * radius * 0.45 : 0), z];
        this.parts.round(muzzle, 'z', along < 0 ? toTheRear : barrel, WEAPONS, 6);
      }
      this.spot('weapons', 'turret', [x, y + up * radius * 0.4, z], radius * 1.3);
    }
  }

  missiles() {
    const { length: L, width: W, height: H, wings } = this.ship;
    for (const part of this.of('missile').slice(0, 16)) {
      const has = (side) => part.sides.includes(side);
      const n = this.count(`missile ${part.sides.join()}`);
      const side = sideOf(part) || (n % 2 ? 1 : -1);
      const row = sideOf(part) ? n : Math.floor(n / 2);
      const length = clamp((part.size || 2) * 0.8, L * 0.035, L * 0.1);
      let x = side * this.#flank(1, 0) * 0.6;
      let z = L * (0.06 - row * 0.12);
      let y = this.hasPods ? this.podY - this.podHeight * 0.5 : this.at(z).middle - this.at(z).y * 0.98;
      if (this.isWinged && (has('wing') || wings === 4)) {
        x = side * W * (has('tip') ? 0.4 : 0.24 + row * 0.055);
        z = -L * 0.06;
        y = this.#wingHeight(x, heightOf(part)) - H * 0.035;
      }
      const body = [[-length / 2, length * 0.09], [length * 0.35, length * 0.09], [length * 0.55, 0]];
      this.parts.round([x, y, z], 'z', body, WEAPONS, 6);
      this.spot('weapons', 'missile', [x, y, z], length * 0.4);
    }
  }

  /** A mining or salvage head on an arm. */
  tools() {
    const { length: L, width: W, height: H } = this.ship;
    const { hullHeight } = this;
    for (const part of this.of('tool')) {
      const side = sideOf(part);
      const n = this.count(`tool ${part.sides.join()}`);
      const radius = clamp(L * 0.022, hullHeight * 0.07, hullHeight * 0.2);
      let root = [0, -hullHeight * 0.2 - n * radius * 3, L * 0.42];
      let head = [0, -hullHeight * 0.34 - n * radius * 3, L * 0.5 - radius];
      if (side) {
        root = [this.#flank(side, L * 0.16), 0, L * 0.16];
        head = [side * (W / 2 - radius), -H * 0.08, L * 0.3];
      }
      this.parts.arm(root, head, radius * 0.45, WEAPONS);
      const steps = [[-1.2, 0.7], [0, 1], [1, 0.8], [1.5, 0.35]].map(([d, r]) => [d * radius, r * radius]);
      this.parts.round(head, 'z', steps, WEAPONS, 10);
      this.spot('weapons', 'tool', head, radius * 1.4);
    }
  }

  // ---- What is inside ----

  components() {
    const { length: L } = this.ship;
    const { hullWidth, hullHeight } = this;
    const unitSize = clamp(Math.min(hullWidth, hullHeight) * 0.15, L * 0.011, L * 0.045);
    for (const [kind, [usualZ, usualY]] of Object.entries(USUAL_PLACES)) {
      const all = this.of(kind).slice(0, 8);
      for (const part of all) {
        const along = alongOf(part);
        const beside = all.filter((other) => sideOf(other) === sideOf(part));
        const k = beside.indexOf(part);
        const radius = unitSize * (0.72 + 0.14 * Math.min(4, part.size || 1));
        const behind = (sideOf(part) ? k : Math.floor(k / 3)) * 0.09;
        const z = clamp((along > 0 ? 0.26 : along < 0 ? -0.3 : usualZ) - behind, -0.4, 0.4) * L;
        const hull = this.at(z);
        const side = sideOf(part) || spread(kind, k, beside.length);
        const x = clamp(side * hullWidth * 0.27, -hull.x * 0.72, hull.x * 0.72);
        const height = (usualY + heightOf(part) * 0.6) * hullHeight * 0.24;
        const place = [x, hull.middle + clamp(height, -hull.y * 0.7, hull.y * 0.7), z];
        COMPONENTS[kind](this.parts, place, radius, partNumber(part.system));
        this.spot(part.system, kind, place, radius * 1.3);
      }
    }
  }

  /** Ore and fuel pods outside, or the hold as an open frame. */
  cargo() {
    const { length: L, cargo, ground } = this.ship;
    const { hullWidth, hullHeight } = this;
    const pods = this.of('pod').slice(0, 12);
    const size = clamp(Math.min(hullWidth * 0.42, hullHeight * 0.5), L * 0.03, L * 0.13);
    pods.forEach((part, i) => {
      const side = sideOf(part) || (pods.length > 2 ? (i % 2 ? 1 : -1) : 0);
      const row = sideOf(part) ? this.count(`pod ${side}`) : Math.floor(i / 2);
      const z = alongOf(part) ? alongOf(part) * L * 0.22 : L * 0.12 - row * size * 1.18;
      const hull = this.at(z);
      const place = [side * (hull.x + size * 0.32), hull.middle - hull.y * (side ? 0.5 : 0.9), z];
      this.parts.box(place, [size, size, size * 1.08], CARGO);
      this.spot('cargo', 'pod', place, size * 0.5);
    });
    if (!pods.length && cargo > 0 && !ground) {
      const [width, height] = [hullWidth * 0.62, hullHeight * 0.5];
      // One SCU is a box of 1.25 metres, so 1.95 cubic metres.
      const length = clamp((cargo * 1.95) / (width * height), L * 0.05, L * 0.4);
      const frame = new Pen();
      frame.box([0, this.lift - hullHeight * 0.12, -L * 0.06], [width, height, length], CARGO);
      this.parts.lines.push(...frame.lines);
    }
  }

  // ---- To its real length, width and height, and then into a ball of size 1 ----

  finish() {
    const { length: L, width: W, height: H } = this.ship;
    const real = [W, H, L];
    const half = Math.hypot(...real) / 2;
    const [low, high] = [[...Array(3).fill(Infinity)], [...Array(3).fill(-Infinity)]];
    const { triangles } = this.hull;
    for (let i = 0; i < triangles.length; i += 7) {
      for (let k = 0; k < 3; k++) {
        low[k] = Math.min(low[k], triangles[i + k]);
        high[k] = Math.max(high[k], triangles[i + k]);
      }
    }
    const middle = real.map((_, k) => (low[k] + high[k]) / 2);
    // The width is turned round: left is where x is highest when you look at the ship from behind.
    const scale = real.map((size, k) => ((k ? 1 : -1) * clamp(size / (high[k] - low[k]), 0.6, 1.7)) / half);

    const move = (list, corners) => {
      const moved = new Float32Array(list);
      for (let i = 0; i < moved.length; i += 7) {
        for (let n = 0; n < corners * 3; n++) moved[i + n] = (moved[i + n] - middle[n % 3]) * scale[n % 3];
      }
      return moved;
    };
    const turnNormals = (list) => {
      for (let i = 3; i < list.length; i += 7) {
        list.set(unit([list[i] / scale[0], list[i + 1] / scale[1], list[i + 2] / scale[2]]), i);
      }
      return list;
    };
    return {
      hull: { triangles: turnNormals(move(this.hull.triangles, 1)), lines: move(this.hull.lines, 2) },
      parts: { triangles: turnNormals(move(this.parts.triangles, 1)), lines: move(this.parts.lines, 2) },
      spots: this.spots.map(({ place, radius, ...spot }) => ({
        ...spot,
        place: place.map((value, k) => (value - middle[k]) * scale[k]),
        radius: radius * Math.min(...scale.map(Math.abs)),
      })),
      half: real.map((size) => size / 2 / half),
    };
  }
}

/** Where a component goes when the ship's data doesn't say: how far along, and how high. */
const USUAL_PLACES = {
  radar: [0.37, 0.1], life: [0.22, -0.7], shield: [0.1, 0.9], gravity: [0.02, -1.1], cooler: [-0.07, 0.35],
  tank: [-0.03, -0.75], plant: [-0.2, 0.55], qtank: [-0.24, -0.95], drive: [-0.34, 0],
};

/** Several of a kind stand next to each other. */
function spread(kind, k, count) {
  if (count === 2) return k ? 0.62 : -0.62;
  if (count > 2) return [-0.7, 0, 0.7][k % 3];
  return kind === 'life' ? 0.5 : 0;
}

const scaled = (radius, steps) => steps.map(([distance, r]) => [distance * radius, r * radius]);

function tank(length) {
  return (pen, place, r, part) => {
    const steps = [[-length, 0.31], [-length * 0.82, 0.62], [length * 0.82, 0.62], [length, 0.31]];
    pen.round(place, 'z', scaled(r, steps), part, 10);
  };
}

/** The look of each kind of component. */
const COMPONENTS = {
  plant(pen, place, r, part) {
    const steps = [[-1.3, 0.55], [-1, 1], [-0.35, 1], [-0.3, 0.72], [0.3, 0.72], [0.35, 1], [1, 1], [1.3, 0.55]];
    pen.round(place, 'z', scaled(r, steps), part, 12);
  },
  cooler(pen, [x, y, z], r, part) {
    for (const t of [-0.75, -0.25, 0.25, 0.75]) pen.box([x, y, z + t * r], [r * 1.7, r * 1.5, r * 0.28], part);
    pen.box([x, y, z], [r * 0.8, r * 0.7, r * 1.9], part);
  },
  shield(pen, place, r, part) {
    pen.ball(place, r * 0.72, part);
    pen.hoop(place, r * 1.12, r * 0.12, part);
  },
  drive(pen, [x, y, z], r, part) {
    pen.hoop([x, y, z - r * 0.5], r * 1.05, r * 0.26, part);
    pen.hoop([x, y, z + r * 0.5], r * 1.05, r * 0.26, part);
    pen.round([x, y, z], 'z', scaled(r, [[-1.4, 0.25], [-0.4, 0.55], [0.4, 0.55], [1.4, 0.25]]), part, 10);
  },
  radar(pen, [x, y, z], r, part) {
    pen.round([x, y, z], 'z', scaled(r, [[-0.5, 0.3], [0, 0.35], [0.7, 1.15]]), part, 14);
    pen.ball([x, y, z + r * 0.8], r * 0.25, part);
  },
  life(pen, place, r, part) {
    pen.round(place, 'y', scaled(r, [[-1.1, 0.35], [-0.75, 0.7], [0.75, 0.7], [1.1, 0.35]]), part, 12);
  },
  gravity(pen, place, r, part) {
    pen.round(place, 'y', scaled(r, [[-0.25, 1.2], [0.25, 1.2]]), part, 16);
    pen.round(place, 'y', scaled(r, [[0.25, 0.5], [0.55, 0.35]]), part, 10);
  },
  tank: tank(2.4),
  qtank: tank(1.7),
};
