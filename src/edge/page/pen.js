// Draws solid shapes as triangles and lines. Seven numbers make one corner of a triangle: its place, which way the skin
// faces there, and the part of the ship it belongs to. Seven numbers also make one line: its two ends, and the part.

const subtract = (a, b) => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
export const add = (a, b) => [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
const cross = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
export function unit(a) {
  const length = Math.hypot(...a) || 1;
  return [a[0] / length, a[1] / length, a[2] / length];
}
const times = (count, make) => Array.from({ length: count }, (_, i) => make(i));

export class Pen {
  triangles = [];
  lines = [];

  /** A triangle. Its skin is flat, unless a normal is given for each corner. */
  face(a, b, c, part, normals) {
    const flat = normals ? null : unit(cross(subtract(b, a), subtract(c, a)));
    [a, b, c].forEach((corner, i) => this.triangles.push(...corner, ...(flat ?? normals[i]), part));
  }

  edge(a, b, part) {
    this.lines.push(...a, ...b, part);
  }

  quad(a, b, c, d, part) {
    this.face(a, b, c, part);
    this.face(a, c, d, part);
  }

  loop(points, part) {
    points.forEach((point, i) => this.edge(point, points[(i + 1) % points.length], part));
  }

  /** Eight corners: four around one end, and four around the other in the same order. */
  block(from, to, part) {
    this.quad(from[3], from[2], from[1], from[0], part);
    this.quad(to[0], to[1], to[2], to[3], part);
    for (let i = 0; i < 4; i++) {
      const j = (i + 1) % 4;
      this.quad(from[i], from[j], to[j], to[i], part);
      this.edge(from[i], to[i], part);
    }
    this.loop(from, part);
    this.loop(to, part);
  }

  box([x, y, z], [width, height, length], part) {
    const end = (back) =>
      [[-1, -1], [1, -1], [1, 1], [-1, 1]].map(([right, up]) => [
        x + (right * width) / 2, y + (up * height) / 2, z + (back * length) / 2,
      ]);
    this.block(end(-1), end(1), part);
  }

  /** Ribs joined to one skin. `power` 2 is round, 6 nearly square. `every`: which ribs show as lines. */
  skin(ribs, power, part, corners = 20, every = 1) {
    const bend = (value) => Math.sign(value) * Math.abs(value) ** (2 / power);
    const rings = ribs.map(({ x = 0, y = 0, z, width, height }) =>
      times(corners, (i) => {
        const angle = ((i + 0.5) / corners) * Math.PI * 2;
        return [x + (bend(Math.cos(angle)) * width) / 2, y + (bend(Math.sin(angle)) * height) / 2, z];
      }),
    );
    const last = rings.length - 1;
    const normals = rings.map((ring, k) =>
      ring.map((_, i) => {
        const along = subtract(rings[Math.min(k + 1, last)][i], rings[Math.max(k - 1, 0)][i]);
        const around = subtract(ring[(i + 1) % corners], ring[(i + corners - 1) % corners]);
        return unit(cross(around, along));
      }),
    );
    for (let k = 0; k < last; k++) {
      for (let i = 0; i < corners; i++) {
        const j = (i + 1) % corners;
        const [a, b, c, d] = [rings[k][i], rings[k][j], rings[k + 1][j], rings[k + 1][i]];
        const [na, nb, nc, nd] = [normals[k][i], normals[k][j], normals[k + 1][j], normals[k + 1][i]];
        this.face(a, b, c, part, [na, nb, nc]);
        this.face(a, c, d, part, [na, nc, nd]);
        if (i % Math.round(corners / 8) === 0) this.edge(a, d, part);
      }
    }
    rings.forEach((ring, k) => {
      if (k % every === 0 || k === last) this.loop(ring, part);
    });
    for (const k of [0, last]) {
      const middle = [ribs[k].x ?? 0, ribs[k].y ?? 0, ribs[k].z];
      this.#lid(middle, rings[k], part, k > 0);
    }
  }

  /** Round around an axis. `steps` holds [distance along the axis, radius]. */
  round(middle, axis, steps, part, corners = 12) {
    const at = ([distance, radius], i) => {
      const angle = (i / corners) * Math.PI * 2;
      const [u, v] = [Math.cos(angle) * radius, Math.sin(angle) * radius];
      return add(middle, { x: [distance, u, v], y: [v, distance, u], z: [u, v, distance] }[axis]);
    };
    const rings = steps.map((step) => times(corners, (i) => at(step, i)));
    for (let k = 0; k + 1 < rings.length; k++) {
      for (let i = 0; i < corners; i++) {
        const j = (i + 1) % corners;
        this.quad(rings[k][i], rings[k][j], rings[k + 1][j], rings[k + 1][i], part);
      }
    }
    for (const k of [0, rings.length - 1]) {
      if (steps[k][1] > 0) this.#lid(at([steps[k][0], 0], 0), rings[k], part, k > 0);
    }
    steps.forEach((step, k) => {
      if (step[1] > 0) this.loop(rings[k], part);
    });
  }

  /** Closes the end of something round. */
  #lid(middle, ring, part, isFar) {
    ring.forEach((point, i) => {
      const next = ring[(i + 1) % ring.length];
      if (isFar) this.face(middle, point, next, part);
      else this.face(middle, next, point, part);
    });
  }

  ball(middle, radius, part, isHalf = false) {
    const steps = [];
    for (let i = isHalf ? 0 : -5; i <= 5; i++) {
      const angle = (i / 5) * (Math.PI / 2);
      steps.push([Math.sin(angle) * radius, Math.max(Math.cos(angle) * radius, 0)]);
    }
    this.round(middle, 'y', steps, part);
  }

  hoop(middle, radius, thickness, part, corners = 16) {
    const point = (i, k) => {
      const [around, inside] = [(i / corners) * Math.PI * 2, (k / 6) * Math.PI * 2];
      const distance = radius + Math.cos(inside) * thickness;
      return add(middle, [Math.cos(around) * distance, Math.sin(around) * distance, Math.sin(inside) * thickness]);
    };
    for (let i = 0; i < corners; i++) {
      for (let k = 0; k < 6; k++) this.quad(point(i, k), point(i, k + 1), point(i + 1, k + 1), point(i + 1, k), part);
    }
    this.loop(times(corners, (i) => point(i, 0)), part);
    this.loop(times(corners, (i) => point(i, 3)), part);
  }

  /** A flat blade such as a wing. Each end has its front and its back edge. `up` is the way it is thick. */
  blade([rootFront, rootBack], [tipFront, tipBack], thickness, part, up = [0, 1, 0]) {
    const move = (point, by) => add(point, up.map((value) => (value * by * thickness) / 2));
    const end = (front, back, by) => [move(front, -by), move(back, -by), move(back, by), move(front, by)];
    this.block(end(rootFront, rootBack, 1), end(tipFront, tipBack, 0.4), part);
  }

  /** An arm with four sides from one point to another. */
  arm(from, to, thickness, part) {
    const up = [0, thickness, 0];
    const side = unit(cross(subtract(to, from), up)).map((value) => value * thickness);
    const end = (point) => [
      subtract(subtract(point, side), up),
      add(subtract(point, up), side),
      add(add(point, side), up),
      subtract(add(point, up), side),
    ];
    this.block(end(from), end(to), part);
  }
}
