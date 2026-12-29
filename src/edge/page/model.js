// Reads a 3D model of a ship that you picked on your own PC, such as one from RSI's official Fan Kit, and turns it the
// right way round. The model itself isn't changed: every triangle stays, and no color, line or effect is added, as the
// kit's guidelines ask. The kit is a zip with OpenCTM files (raw, MG1 or MG2). These functions run in a worker
// (model-worker.js), and nothing here sends anything anywhere.

const BROKEN = 'broken model';

// ---- The zip ----

const text = (bytes) => new TextDecoder().decode(bytes);
const LARGEST_FILE = 900e6;

/** The files in a zip, each with its name and a function that reads it. The zip is only read where it has to be. */
export async function readZip(zip) {
  const view = async (from, to) => new DataView(await zip.slice(from, to).arrayBuffer());
  const { count, size, start } = await findList(zip, view);
  const list = await view(start, start + size);
  const files = [];
  for (let i = 0, at = 0; i < count && at + 46 <= list.byteLength; i++) {
    const [nameLength, moreLength, noteLength] = [28, 30, 32].map((place) => list.getUint16(at + place, true));
    const isPacked = list.getUint16(at + 10, true) === 8;
    const isReadable = isPacked || list.getUint16(at + 10, true) === 0;
    const sum = list.getUint32(at + 16, true);
    const more = at + 46 + nameLength;
    const [full, packed, place] = sizes(list, at, more, more + moreLength);
    const name = text(new Uint8Array(list.buffer, at + 46, nameLength));
    at = more + moreLength + noteLength;
    if (name.endsWith('/') || /(^|\/)(\.|__MACOSX)/.test(name) || !isReadable || full > LARGEST_FILE) continue;
    files.push({
      name,
      async read() {
        const head = await view(place, place + 30);
        const from = place + 30 + head.getUint16(26, true) + head.getUint16(28, true);
        const bytes = zip.slice(from, from + packed);
        return isPacked ? unpackGzip(bytes, sum, full) : bytes.arrayBuffer();
      },
    });
  }
  return files;
}

/**
 * The browser unpacks the file, and checks it. iCUE's browser can't do that with a file out of a zip, only with a gzip
 * file. That holds the same bytes, between a fixed start and the checksum and size that the zip has in its list.
 */
function unpackGzip(bytes, sum, size) {
  const start = new Uint8Array([31, 139, 8, 0, 0, 0, 0, 0, 0, 0]);
  const end = new DataView(new ArrayBuffer(8));
  end.setUint32(0, sum, true);
  end.setUint32(4, size, true);
  const gzip = new Blob([start, bytes, end.buffer]);
  return new Response(gzip.stream().pipeThrough(new DecompressionStream('gzip'))).arrayBuffer();
}

/** The end of a zip says where its list of files is. */
async function findList(zip, view) {
  const tail = await view(Math.max(0, zip.size - 65557), zip.size);
  let end = tail.byteLength - 22;
  while (end >= 0 && tail.getUint32(end, true) !== 0x06054b50) end--;
  if (end < 0) throw new Error('not a zip');
  const count = tail.getUint16(end + 10, true);
  const [size, start] = [tail.getUint32(end + 12, true), tail.getUint32(end + 16, true)];
  // A very large zip keeps its real numbers in a second list.
  if (end >= 20 && tail.getUint32(end - 20, true) === 0x07064b50) {
    const place = Number(tail.getBigUint64(end - 12, true));
    const [longCount, longSize, longStart] = await view(place, place + 56).then((long) =>
      [32, 40, 48].map((at) => Number(long.getBigUint64(at, true))),
    );
    return { count: longCount, size: longSize, start: longStart };
  }
  return { count, size, start };
}

/** The full size, the packed size and the place of a file. Very large ones are in the extra part of the entry. */
function sizes(list, at, from, to) {
  const found = [24, 20, 42].map((place) => list.getUint32(at + place, true));
  for (let part = from; part + 4 <= to; part += 4 + list.getUint16(part + 2, true)) {
    if (list.getUint16(part, true) !== 1) continue;
    let next = part + 4;
    return found.map((value) => {
      if (value !== 0xffffffff) return value;
      next += 8;
      return Number(list.getBigUint64(next - 8, true));
    });
  }
  return found;
}

// ---- LZMA, which packs the numbers in an OpenCTM file ----

const chances = (count) => new Uint16Array(count).fill(1024);

/** Reads single bits, each with the chance that it had so far. */
class BitReader {
  #bytes;
  #at;
  #end;
  #range = 0xffffffff;
  #code = 0;

  constructor(bytes, from, length) {
    this.#bytes = bytes;
    this.#at = from + 1;
    this.#end = from + length;
    for (let i = 0; i < 4; i++) this.#code = ((this.#code << 8) | bytes[this.#at++]) >>> 0;
  }

  #refill() {
    if (this.#range >= 0x1000000) return;
    this.#range = (this.#range << 8) >>> 0;
    this.#code = ((this.#code << 8) | (this.#at < this.#end ? this.#bytes[this.#at] : 0)) >>> 0;
    if (++this.#at > this.#end + 8) throw new Error(BROKEN);
  }

  bit(model, i) {
    const bound = Math.imul(this.#range >>> 11, model[i]) >>> 0;
    const isOne = this.#code >= bound;
    if (isOne) {
      this.#range = (this.#range - bound) >>> 0;
      this.#code = (this.#code - bound) >>> 0;
      model[i] -= model[i] >> 5;
    } else {
      this.#range = bound;
      model[i] += (2048 - model[i]) >> 5;
    }
    this.#refill();
    return isOne ? 1 : 0;
  }

  /** A number of `count` bits, the highest first. */
  number(model, count) {
    let found = 1;
    for (let i = 0; i < count; i++) found = (found << 1) | this.bit(model, found);
    return found - (1 << count);
  }

  /** The same, the lowest first. */
  reversed(model, from, count) {
    let [found, value] = [1, 0];
    for (let i = 0; i < count; i++) {
      const bit = this.bit(model, from + found);
      found = (found << 1) | bit;
      value |= bit << i;
    }
    return value;
  }

  /** Bits that are as likely 0 as 1. */
  even(count) {
    let value = 0;
    for (let i = 0; i < count; i++) {
      this.#range >>>= 1;
      const isOne = this.#code >= this.#range;
      if (isOne) this.#code = (this.#code - this.#range) >>> 0;
      value = (value << 1) | (isOne ? 1 : 0);
      this.#refill();
    }
    return value >>> 0;
  }
}

const lengthModel = () => ({
  choice: chances(2),
  low: Array.from({ length: 16 }, () => chances(8)),
  middle: Array.from({ length: 16 }, () => chances(8)),
  high: chances(256),
});
function readLength(bits, { choice, low, middle, high }, place) {
  if (!bits.bit(choice, 0)) return 2 + bits.number(low[place], 3);
  if (!bits.bit(choice, 1)) return 10 + bits.number(middle[place], 3);
  return 18 + bits.number(high, 8);
}

/**
 * Unpacks LZMA as OpenCTM uses it: five bytes of settings, no mark at the end, and a size that is known. Written after
 * the LZMA specification, which is in the public domain. The names are the ones used there.
 */
export function unpackLzma(bytes, from, length, size) {
  const out = new Uint8Array(size);
  if (!size) return out;
  const settings = bytes[from];
  const lc = settings % 9;
  const lp = Math.floor(settings / 9) % 5;
  const pb = Math.floor(settings / 45);
  const bits = new BitReader(bytes, from + 5, length);

  const literal = chances(0x300 << (lc + lp));
  const [isMatch, isRepLong] = [chances(192), chances(192)];
  const [isRep, isRep0, isRep1, isRep2] = [chances(12), chances(12), chances(12), chances(12)];
  const slots = Array.from({ length: 4 }, () => chances(64));
  const [special, align] = [chances(128), chances(16)];
  const [matchLength, repLength] = [lengthModel(), lengthModel()];

  let at = 0;
  let state = 0;
  let distances = [0, 0, 0, 0];
  const copyOne = () => {
    if (distances[0] >= at) throw new Error(BROKEN);
    out[at] = out[at - distances[0] - 1];
    at++;
  };

  const readLiteral = () => {
    const before = at ? out[at - 1] : 0;
    const table = 0x300 * (((at & ((1 << lp) - 1)) << lc) + (before >> (8 - lc)));
    let found = 1;
    if (state >= 7) {
      let expected = out[at - distances[0] - 1];
      while (found < 0x100) {
        const guess = (expected >> 7) & 1;
        expected <<= 1;
        const bit = bits.bit(literal, table + ((1 + guess) << 8) + found);
        found = (found << 1) | bit;
        if (guess !== bit) break;
      }
    }
    while (found < 0x100) found = (found << 1) | bits.bit(literal, table + found);
    out[at++] = found & 0xff;
    state = state < 4 ? 0 : state < 10 ? state - 3 : state - 6;
  };

  const readDistance = (count) => {
    const slot = bits.number(slots[Math.min(count - 2, 3)], 6);
    if (slot < 4) return slot;
    const more = (slot >> 1) - 1;
    const start = ((2 | (slot & 1)) << more) >>> 0;
    if (slot < 14) return start + bits.reversed(special, start - slot, more);
    return (start + bits.even(more - 4) * 16 + bits.reversed(align, 0, 4)) >>> 0;
  };

  while (at < size) {
    const place = at & ((1 << pb) - 1);
    if (!bits.bit(isMatch, (state << 4) + place)) {
      readLiteral();
      continue;
    }
    let count;
    if (!bits.bit(isRep, state)) {
      count = readLength(bits, matchLength, place);
      distances = [readDistance(count), ...distances.slice(0, 3)];
      state = state < 7 ? 7 : 10;
      if (distances[0] === 0xffffffff) break;
    } else {
      let which = 0;
      if (bits.bit(isRep0, state)) which = bits.bit(isRep1, state) ? 2 + bits.bit(isRep2, state) : 1;
      else if (!bits.bit(isRepLong, (state << 4) + place)) {
        state = state < 7 ? 9 : 11;
        copyOne();
        continue;
      }
      distances = [distances[which], ...distances.filter((_, i) => i !== which)];
      count = readLength(bits, repLength, place);
      state = state < 7 ? 8 : 11;
    }
    while (count-- && at < size) copyOne();
  }
  return out;
}

// ---- OpenCTM ----

/** Reads numbers and marks one after the other. */
class FileReader {
  #view;
  #at = 0;

  constructor(buffer) {
    this.#view = new DataView(buffer);
  }

  skip(bytes) {
    this.#at += bytes;
  }

  whole() {
    this.#at += 4;
    return this.#view.getInt32(this.#at - 4, true);
  }

  decimal() {
    this.#at += 4;
    return this.#view.getFloat32(this.#at - 4, true);
  }

  word() {
    this.#at += 4;
    return text(new Uint8Array(this.#view.buffer, this.#at - 4, 4));
  }

  expect(mark) {
    if (this.word() !== mark) throw new Error(BROKEN);
  }

  /** `count` groups of `size` numbers. Their bytes are apart, the highest first, because that packs well. */
  packed(count, size) {
    const length = this.whole();
    const total = count * size;
    const bytes = unpackLzma(new Uint8Array(this.#view.buffer), this.#at, length, total * 4);
    this.#at += 5 + length;
    const out = new Uint32Array(total);
    for (let i = 0; i < count; i++) {
      for (let k = 0; k < size; k++) {
        const at = i + k * count;
        const [a, b, c, d] = [bytes[at], bytes[at + total], bytes[at + 2 * total], bytes[at + 3 * total]];
        out[i * size + k] = ((a << 24) | (b << 16) | (c << 8) | d) >>> 0;
      }
    }
    return out;
  }
}

/** Gives `corners`, three numbers of places for each triangle, and `places`, three coordinates for each. */
export function readModel(buffer) {
  const file = new FileReader(buffer);
  file.expect('OCTM');
  file.skip(4);
  const kind = file.word();
  const [placeCount, triangleCount] = [file.whole(), file.whole()];
  file.skip(12);
  file.skip(file.whole());
  const isPossible = placeCount >= 3 && triangleCount >= 1 && placeCount <= 2e7 && triangleCount <= 4e7;
  const read = { 'RAW\0': readRaw, 'MG1\0': readMg1, 'MG2\0': readMg2 }[kind];
  if (!isPossible || !read) throw new Error(BROKEN);
  const model = read(file, placeCount, triangleCount);
  if (model.corners.some((corner) => corner >= placeCount)) throw new Error(BROKEN);
  return model;
}

function readRaw(file, placeCount, triangleCount) {
  file.expect('INDX');
  const corners = new Uint32Array(triangleCount * 3).map(() => file.whole());
  file.expect('VERT');
  return { corners, places: new Float32Array(placeCount * 3).map(() => file.decimal()) };
}

function readMg1(file, placeCount, triangleCount) {
  file.expect('INDX');
  const corners = addUp(file.packed(triangleCount, 3));
  file.expect('VERT');
  return { corners, places: new Float32Array(file.packed(placeCount * 3, 1).buffer) };
}

/** Places are kept as whole steps from the corner of a cell in a grid. */
function readMg2(file, placeCount, triangleCount) {
  file.expect('MG2H');
  const step = file.decimal();
  file.skip(4);
  const three = (read) => [read(), read(), read()];
  const low = three(() => file.decimal());
  const high = three(() => file.decimal());
  const cells = three(() => file.whole());
  const cellSize = low.map((value, k) => (high[k] - value) / cells[k]);
  file.expect('VERT');
  const steps = file.packed(placeCount, 3);
  file.expect('GIDX');
  const cellOf = file.packed(placeCount, 1);
  for (let i = 1; i < placeCount; i++) cellOf[i] += cellOf[i - 1];
  file.expect('INDX');
  const corners = addUp(file.packed(triangleCount, 3));
  const places = new Float32Array(placeCount * 3);
  let along = 0;
  for (let i = 0; i < placeCount; i++) {
    const cell = cellOf[i];
    // Within one cell, x is kept as the distance to the place before.
    along = i && cell === cellOf[i - 1] ? along + steps[i * 3] : steps[i * 3];
    const inLayer = cell % (cells[0] * cells[1]);
    const grid = [inLayer % cells[0], Math.floor(inLayer / cells[0]), Math.floor(cell / (cells[0] * cells[1]))];
    const offset = [along, steps[i * 3 + 1], steps[i * 3 + 2]];
    for (let k = 0; k < 3; k++) places[i * 3 + k] = low[k] + grid[k] * cellSize[k] + step * offset[k];
  }
  return { corners, places };
}

/** The corners are kept as differences to the triangle before. */
function addUp(corners) {
  for (let i = 0; i < corners.length; i += 3) {
    if (i) corners[i] += corners[i - 3];
    corners[i + 2] += corners[i];
    corners[i + 1] += i && corners[i] === corners[i - 3] ? corners[i - 2] : corners[i];
  }
  return corners;
}

// ---- The right way round ----

/** How far the sides of a model are from the size of a ship, whatever the model's scale. 0 is a perfect fit. */
export function misfit(size, { length, width, height }) {
  const off = [width, height, length].map((value, k) => Math.log(size[k] / value));
  const mean = (off[0] + off[1] + off[2]) / 3;
  return Math.sqrt(off.reduce((sum, value) => sum + (value - mean) ** 2, 0) / 3);
}

function boxAround(places) {
  const [low, high] = [[Infinity, Infinity, Infinity], [-Infinity, -Infinity, -Infinity]];
  for (let i = 0; i < places.length; i++) {
    const k = i % 3;
    if (places[i] < low[k]) low[k] = places[i];
    if (places[i] > high[k]) high[k] = places[i];
  }
  return { low, size: high.map((value, k) => value - low[k]), middle: high.map((value, k) => (value + low[k]) / 2) };
}

/** Which axis of the model becomes the width, the height and the length. `isMirrored`: the width turns round too. */
const ORDERS = [
  { axes: [0, 1, 2], isMirrored: false }, { axes: [0, 2, 1], isMirrored: true }, { axes: [1, 0, 2], isMirrored: true },
  { axes: [1, 2, 0], isMirrored: false }, { axes: [2, 0, 1], isMirrored: false }, { axes: [2, 1, 0], isMirrored: true },
];

/**
 * Turns, moves and scales the model as a whole, and never mirrors it, so that it fits in a ball of size 1 with its nose
 * to the front. Gives `corners`, `places`, `normals` and `size`. Without `isLit` it leaves out the normals.
 */
export function upright({ corners, places }, isLit = true) {
  const box = boxAround(places);
  const half = Math.hypot(...box.size) / 2;
  if (!(half > 0) || !Number.isFinite(half)) throw new Error(BROKEN);
  const { axes, isMirrored } = bestOrder(places, box);
  const turned = new Float32Array(places.length);
  for (let i = 0; i < places.length; i += 3) {
    for (let k = 0; k < 3; k++) {
      const sign = k === 0 && isMirrored ? -1 : 1;
      turned[i + k] = ((places[i + axes[k]] - box.middle[axes[k]]) / half) * sign;
    }
  }
  const ship = {
    corners,
    places: turned,
    normals: isLit ? normalsOf(turned, corners) : new Int8Array(0),
    size: axes.map((axis) => box.size[axis] / half),
  };
  return thickness(ship, 1) > thickness(ship, -1) ? turn(ship, 'round') : ship;
}

/** Both sides of a ship are alike, so the axis that mirrors best is its width. The length is usually more than that. */
function bestOrder(places, { low, size }) {
  const GRID = 24;
  const cells = new Set();
  const cellAt = (i, k) => Math.min(GRID - 1, Math.floor(((places[i + k] - low[k]) / (size[k] || 1)) * GRID));
  const number = ([x, y, z]) => (x * GRID + y) * GRID + z;
  for (let i = 0; i < places.length; i += 3) cells.add(number([0, 1, 2].map((k) => cellAt(i, k))));
  const alike = [0, 1, 2].map((axis) => {
    let count = 0;
    for (const cell of cells) {
      const place = [Math.floor(cell / GRID / GRID), Math.floor(cell / GRID) % GRID, cell % GRID];
      place[axis] = GRID - 1 - place[axis];
      if (cells.has(number(place))) count++;
    }
    return count / cells.size;
  });
  const cost = ({ axes: [width, height, length] }) =>
    (size[length] < size[width] ? 0.3 : 0) + (Math.max(...alike) - alike[width]) * 2 + (height === 1 ? 0 : 0.12);
  return ORDERS.reduce((best, order) => (cost(order) < cost(best) ? order : best));
}

/** How thick the ship is at one end. The nose is the thin one. */
function thickness({ places, size }, end) {
  let [width, height] = [0, 0];
  for (let i = 0; i < places.length; i += 3) {
    if (places[i + 2] * end <= size[2] * 0.36) continue;
    width = Math.max(width, Math.abs(places[i]));
    height = Math.max(height, Math.abs(places[i + 1]));
  }
  return width * height;
}

/** `round` swaps nose and tail. `roll` is a quarter turn around the length. Changes the ship that it gets. */
export function turn(ship, way) {
  for (const list of [ship.places, ship.normals]) {
    for (let i = 0; i < list.length; i += 3) {
      const [x, y, z] = [list[i], list[i + 1], list[i + 2]];
      list.set(way === 'round' ? [-x, y, -z] : [-y, x, z], i);
    }
  }
  if (way === 'roll') ship.size = [ship.size[1], ship.size[0], ship.size[2]];
  return ship;
}

/** Edges sharper than this stay sharp: the cosine of 35 degrees. */
const SHARP = 0.82;

/** Which way the skin faces at each corner of each triangle, in bytes. Round parts look round, sharp edges sharp. */
function normalsOf(places, corners) {
  // Corners at the same place count as one.
  const same = new Map();
  const first = new Uint32Array(places.length / 3).map((_, i) => {
    const key = [0, 1, 2].map((k) => Math.round(places[i * 3 + k] * 2e5)).join();
    if (!same.has(key)) same.set(key, i);
    return same.get(key);
  });
  const at = (corner) => first[corners[corner]];

  // The normal of each triangle, and as its weight its size.
  const count = corners.length / 3;
  const [flat, weight] = [new Float32Array(corners.length), new Float32Array(count)];
  for (let t = 0; t < count; t++) {
    const [a, b, c] = [corners[t * 3] * 3, corners[t * 3 + 1] * 3, corners[t * 3 + 2] * 3];
    const [ux, uy, uz] = [places[b] - places[a], places[b + 1] - places[a + 1], places[b + 2] - places[a + 2]];
    const [vx, vy, vz] = [places[c] - places[a], places[c + 1] - places[a + 1], places[c + 2] - places[a + 2]];
    const [x, y, z] = [uy * vz - uz * vy, uz * vx - ux * vz, ux * vy - uy * vx];
    weight[t] = Math.hypot(x, y, z);
    if (weight[t]) flat.set([x / weight[t], y / weight[t], z / weight[t]], t * 3);
  }

  // The triangles around each place, one place after the other.
  const starts = new Uint32Array(first.length + 1);
  for (let i = 0; i < corners.length; i++) starts[at(i) + 1]++;
  for (let i = 1; i < starts.length; i++) starts[i] += starts[i - 1];
  const [next, around] = [starts.slice(), new Uint32Array(corners.length)];
  for (let i = 0; i < corners.length; i++) around[next[at(i)]++] = Math.floor(i / 3);

  const out = new Int8Array(corners.length * 3);
  for (let i = 0; i < corners.length; i++) {
    const own = Math.floor(i / 3) * 3;
    let [x, y, z] = [0, 0, 0];
    for (let n = starts[at(i)]; n < starts[at(i) + 1]; n++) {
      const other = around[n] * 3;
      const [ox, oy, oz] = [flat[other], flat[other + 1], flat[other + 2]];
      if (ox * flat[own] + oy * flat[own + 1] + oz * flat[own + 2] <= SHARP) continue;
      x += ox * weight[around[n]];
      y += oy * weight[around[n]];
      z += oz * weight[around[n]];
    }
    const scale = 127 / (Math.hypot(x, y, z) || 1);
    out.set([Math.round(x * scale), Math.round(y * scale), Math.round(z * scale)], i * 3);
  }
  return out;
}
