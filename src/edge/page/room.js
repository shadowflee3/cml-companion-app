// Finds places in and on a hull, whatever its shape: looks straight down through it on a fine grid, and notes from
// where to where it is solid.

/** Cells from tail to nose. */
const CELLS = 120;
/** A skin that stands this upright has no top or bottom. */
const UPRIGHT = 0.02;

export class Room {
  #cell;
  /** Cells from the middle to each side, and to each end. */
  #reach;
  #columns = new Map();
  #skin = [];

  /**
   * `triangles` as pen.js draws them. `half` is half the width, height and length of the hull. `isShell`: the skin can
   * have holes and rooms, so everything between its lowest and its highest place counts as solid.
   */
  constructor(triangles, half, isShell = false) {
    this.#cell = (half[2] * 2) / CELLS;
    this.#reach = [half[0], half[2]].map((size) => Math.ceil(size / this.#cell));
    const crossings = new Map();
    for (let i = 0; i < triangles.length; i += 21) {
      const corners = [0, 7, 14].map((k) => triangles.slice(i + k, i + k + 3));
      const up = triangles[i + 4] + triangles[i + 11] + triangles[i + 18];
      this.#skin.push([0, 1, 2].map((k) => (corners[0][k] + corners[1][k] + corners[2][k]) / 3));
      if (Math.abs(up) > UPRIGHT * 3) this.#cross(corners, up > 0, crossings);
    }
    for (const [key, list] of crossings) {
      const solid = isShell ? [wholeOf(list)] : solidOf(list);
      if (solid.length) this.#columns.set(key, solid);
    }
  }

  #key(i, k) {
    return (i + this.#reach[0]) * 4096 + k + this.#reach[1];
  }

  /** Notes where a triangle is in each column of the grid that goes through it. */
  #cross([a, b, c], isTop, crossings) {
    const area = (b[0] - a[0]) * (c[2] - a[2]) - (c[0] - a[0]) * (b[2] - a[2]);
    if (!area) return;
    const range = (k) => {
      const values = [a[k], b[k], c[k]].map((value) => value / this.#cell);
      return [Math.ceil(Math.min(...values)), Math.floor(Math.max(...values))];
    };
    const [[fromX, toX], [fromZ, toZ]] = [range(0), range(2)];
    for (let i = fromX; i <= toX; i++) {
      for (let k = fromZ; k <= toZ; k++) {
        const [x, z] = [i * this.#cell, k * this.#cell];
        const u = ((x - a[0]) * (c[2] - a[2]) - (c[0] - a[0]) * (z - a[2])) / area;
        const v = ((b[0] - a[0]) * (z - a[2]) - (x - a[0]) * (b[2] - a[2])) / area;
        if (u < 0 || v < 0 || u + v > 1) continue;
        const key = this.#key(i, k);
        if (!crossings.has(key)) crossings.set(key, []);
        crossings.get(key).push([a[1] + u * (b[1] - a[1]) + v * (c[1] - a[1]), isTop]);
      }
    }
  }

  /** The thickest piece of hull above a cell, as [bottom, top], or null. */
  #thickest(i, k) {
    const solid = this.#columns.get(this.#key(i, k));
    return solid?.reduce((best, each) => (each[1] - each[0] > best[1] - best[0] ? each : best)) ?? null;
  }

  /** How wide and how high the body is: the middle value of all cuts across it. */
  body() {
    const cuts = [];
    for (let k = -this.#reach[1]; k <= this.#reach[1]; k++) {
      const middle = this.#thickest(0, k);
      if (!middle) continue;
      const height = middle[1] - middle[0];
      let i = 0;
      while (this.#isThick(i + 1, k, height * 0.35) && i < this.#reach[0]) i++;
      cuts.push({ height, width: (2 * i + 1) * this.#cell });
    }
    const halfway = (list) => list.sort((a, b) => a - b)[Math.floor(list.length / 2)] ?? this.#cell * 4;
    return { width: halfway(cuts.map((cut) => cut.width)), height: halfway(cuts.map((cut) => cut.height)) };
  }

  #isThick(i, k, least) {
    const solid = this.#thickest(i, k);
    return solid !== null && solid[1] - solid[0] >= least;
  }

  /** How high the middle of the hull is, at a distance along it. */
  middle(z) {
    const solid = this.#thickest(0, Math.round(z / this.#cell));
    return solid ? (solid[0] + solid[1]) / 2 : 0;
  }

  /**
   * The place nearest to `wanted` where something of this size is inside the hull and clear of what is `taken`. When it
   * fits nowhere, the place where the hull is thickest.
   */
  inside(wanted, radius, taken) {
    let [best, least] = [null, Infinity];
    const around = Math.max(1, Math.round((radius * 0.8) / this.#cell));
    for (let i = -this.#reach[0]; i <= this.#reach[0]; i++) {
      for (let k = -this.#reach[1]; k <= this.#reach[1]; k++) {
        for (const [bottom, top] of this.#columns.get(this.#key(i, k)) ?? []) {
          const [low, high] = [bottom + radius, top - radius];
          if (low > high) continue;
          const place = [i * this.#cell, Math.max(low, Math.min(high, wanted[1])), k * this.#cell];
          const overlap = (each) => Math.max(0, each.radius + radius - apart(each.place, place));
          const crowd = taken.reduce((sum, each) => sum + overlap(each), 0);
          const cost = apart(place, wanted) + crowd * 6;
          if (cost >= least || !this.#isWalled(i, k, around, place[1])) continue;
          [best, least] = [place, cost];
        }
      }
    }
    return best ?? this.#roomiest();
  }

  /** Whether the hull is also there on all four sides. */
  #isWalled(i, k, around, y) {
    return [[around, 0], [-around, 0], [0, around], [0, -around]].every(([di, dk]) =>
      this.#columns.get(this.#key(i + di, k + dk))?.some(([bottom, top]) => bottom < y && y < top),
    );
  }

  #roomiest() {
    let [best, most] = [[0, 0, 0], 0];
    for (let k = -this.#reach[1]; k <= this.#reach[1]; k++) {
      const solid = this.#thickest(0, k);
      if (!solid || solid[1] - solid[0] <= most) continue;
      most = solid[1] - solid[0];
      best = [0, (solid[0] + solid[1]) / 2, k * this.#cell];
    }
    return best;
  }

  /** The place on the skin nearest to `wanted`. */
  onSkin(wanted) {
    return this.#skin.reduce((a, b) => (apart(b, wanted) < apart(a, wanted) ? b : a));
  }
}

const apart = (a, b) => Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]);

function wholeOf(crossings) {
  const heights = crossings.map(([y]) => y);
  return [Math.min(...heights), Math.max(...heights)];
}

/** From the skins in one column, bottom to top: where the hull is solid. Bodies may overlap. */
function solidOf(crossings) {
  const solid = [];
  let [depth, bottom] = [0, 0];
  for (const [y, isTop] of crossings.sort((a, b) => a[0] - b[0])) {
    if (!isTop) {
      if (!depth) bottom = y;
      depth++;
    } else if (depth) {
      depth--;
      if (!depth) solid.push([bottom, y]);
    }
  }
  return solid;
}
