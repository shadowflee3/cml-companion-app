// A ship in its own shape, with the ship's systems inside: Sokren's hand-made drawing (drawing.js), or a model from the
// member's own folder (folder.js). Sokren's drawings show the guns and the engines. Where the other parts sit isn't in it, so they go where such parts usually are, on the side
// that the ship's data says, and always inside the hull.
import { COMPONENTS, USUAL_PLACES, alongOf, heightOf, partNumber, sideOf, spread } from './components.js';
import { drawingOf, shapeOf } from './drawing.js';
import { Pen } from './pen.js';
import { Room } from './room.js';
import { drawSchematic } from './schematic.js';

const THRUSTERS = partNumber('thrusters');
const WEAPONS = partNumber('weapons');
/** Pieces of guns this close together get one spot. */
const ONE_GUN = 0.09;

/**
 * Draws a ship in the shape `own` if there is one, else as Sokren drew it, else as our schematic. Gives the triangles and lines of the hull and of everything else, and `spots`: where each part sits, for the labels
 * and for a tap. All of it fits in a ball of size 1. x points to the left, y up and z to the front.
 */
export function drawShip(ship, own = null) {
  const drawing = own ? null : drawingOf(ship.class_name ?? '');
  const shape = own ?? (drawing && shapeOf(drawing));
  return shape ? new Drawn(ship, shape).finish() : drawSchematic(ship);
}

class Drawn {
  #parts = new Pen();
  #spots = [];
  #taken = [];

  constructor(ship, shape) {
    this.ship = ship;
    this.shape = shape;
    this.length = shape.half[2] * 2;
    this.room = new Room(shape.hull.triangles, shape.half, shape.isShell);
    this.body = this.room.body();
    this.#engines();
    this.#smallEngines();
    this.#weapons();
    this.#components();
  }

  #of(...kinds) {
    return this.ship.parts.filter((part) => kinds.includes(part.kind));
  }

  #spot(system, kind, place, radius) {
    this.#spots.push({ system, kind, place, radius });
  }

  #engines() {
    const [, , end] = this.shape.half;
    const drawn = this.shape.engines;
    const listed = this.#of('main').map((part) => ({
      place: this.room.onSkin([-sideOf(part) * this.body.width, heightOf(part) * this.body.height, -end]),
      radius: Math.min(this.body.width, this.body.height) * 0.2,
    }));
    for (const { place, radius } of drawn.length ? drawn : listed) {
      const nozzle = [[-0.9, 0.95], [-0.4, 0.85], [0.3, 0.65]].map(([d, r]) => [d * radius, r * radius]);
      this.#parts.round(place, 'z', nozzle, THRUSTERS, 14);
      this.#spot('thrusters', 'main', place, radius);
    }
  }

  /** What brakes, lifts and steers. The drawing doesn't show these, so they are small. */
  #smallEngines() {
    const [wide, high, long] = this.shape.half;
    const size = this.length * 0.006;
    const places = {
      retro: (part) => [-sideOf(part) * wide * 0.5, heightOf(part) * high, long * 0.6],
      vtol: (part) => [-sideOf(part) * this.body.width * 0.45, -high, alongOf(part) * long * 0.55],
      mav: (part) => {
        const reach = part.sides.includes('wing') || part.sides.includes('tip') ? 1 : 0.6;
        const along = alongOf(part) || (part.sides.includes('mid') ? 0 : -1);
        return [-sideOf(part) * wide * reach, heightOf(part) * high, along * long * 0.66];
      },
    };
    for (const part of this.#of('retro', 'vtol', 'mav').slice(0, 40)) {
      const place = this.room.onSkin(places[part.kind](part));
      const radius = part.kind === 'mav' ? size : size * 2.2;
      if (part.kind === 'mav') this.#parts.box(place, [radius * 2, radius * 2, radius * 2.6], THRUSTERS);
      else this.#parts.ball(place, radius, THRUSTERS);
      if (part.kind !== 'mav') this.#spot('thrusters', part.kind, place, radius);
    }
  }

  #weapons() {
    const { triangles, lines } = this.shape.weapons;
    for (const place of gatherSpots(triangles)) this.#spot('weapons', 'gun', place, ONE_GUN / 2);
    const [wide, high, long] = this.shape.half;
    const counts = {};
    const listed = this.#of('missile', ...(triangles.length ? [] : ['gun', 'turret', 'tool'])).slice(0, 24);
    for (const part of listed) {
      const place = `${part.kind} ${part.sides.join()}`;
      const n = counts[place] ?? 0;
      counts[place] = n + 1;
      const side = sideOf(part) || (n % 2 ? 1 : -1);
      const row = sideOf(part) ? n : Math.floor(n / 2);
      const isLow = part.kind === 'missile' || heightOf(part) < 0;
      const along = part.kind === 'missile' ? -0.1 : alongOf(part) * 0.6 || 0.2;
      const at = this.room.onSkin([
        -side * wide * (0.35 + row * 0.12), (isLow ? -1 : 0.5) * high, (along - row * 0.1) * long,
      ]);
      const length = this.length * (part.kind === 'missile' ? 0.02 : 0.035);
      this.#parts.round(at, 'z', [[-length, length * 0.16], [length, length * 0.16]], WEAPONS, 6);
      this.#spot('weapons', part.kind, at, length);
    }
    for (const value of triangles) this.#parts.triangles.push(value);
    for (const value of lines) this.#parts.lines.push(value);
  }

  #components() {
    const { width, height } = this.body;
    const unitSize = Math.max(this.length * 0.009, Math.min(Math.min(width, height) * 0.15, this.length * 0.04));
    for (const [kind, [usualZ, usualY]] of Object.entries(USUAL_PLACES)) {
      const all = this.#of(kind).slice(0, 8);
      for (const part of all) {
        const beside = all.filter((other) => sideOf(other) === sideOf(part));
        const k = beside.indexOf(part);
        const radius = unitSize * (0.72 + 0.14 * Math.min(4, part.size || 1));
        const behind = (sideOf(part) ? k : Math.floor(k / 3)) * 0.09;
        const z = ([-0.3, usualZ, 0.26][alongOf(part) + 1] - behind) * this.length;
        const side = sideOf(part) || spread(kind, k, beside.length);
        const y = this.room.middle(z) + (usualY + heightOf(part) * 0.6) * height * 0.24;
        const place = this.room.inside([-side * width * 0.27, y, z], radius, this.#taken);
        this.#taken.push({ place, radius: radius * 1.2 });
        COMPONENTS[kind](this.#parts, place, radius, partNumber(part.system));
        this.#spot(part.system, kind, place, radius * 1.3);
      }
    }
  }

  finish() {
    const packed = ({ triangles, lines }) => ({
      triangles: new Float32Array(triangles),
      lines: new Float32Array(lines),
    });
    return { hull: packed(this.shape.hull), parts: packed(this.#parts), spots: this.#spots, half: this.shape.half };
  }
}

/** One place for each gun or turret, from the triangles of all of them. */
function gatherSpots(triangles) {
  const guns = [];
  for (let i = 0; i < triangles.length; i += 7) {
    const point = triangles.slice(i, i + 3);
    const near = guns.find(({ sum, count }) => Math.hypot(...point.map((v, k) => v - sum[k] / count)) < ONE_GUN);
    if (near) {
      near.sum = near.sum.map((value, k) => value + point[k]);
      near.count++;
    } else {
      guns.push({ sum: point, count: 1 });
    }
  }
  return guns.map(({ sum, count }) => sum.map((value) => value / count));
}
