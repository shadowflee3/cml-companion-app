// Ship models from a folder that you picked on this PC, with "Ship models from a folder" in the app's tray menu. The app
// reads and checks the files (folder.rs), and here they become the shape of our hologram. The app comes without models.
import { partNumber } from './components.js';
import { folderModel, folderNames, live } from './link.js';
import { update } from './ui.js';

let names = [];
let visit = null;
/** The shape of each model that was needed: null while it is on its way, or when it can't be used. */
const shapes = new Map();

/** The shape of this ship from your folder, in the form of `shapeOf` in drawing.js. Null when there is none (yet). */
export function shapeFromFolder(layout) {
  // The folder can be another one after each new start of the app's little server.
  if (visit !== live.visit) look();
  const name = modelFor(layout, names);
  if (!name) return null;
  if (!shapes.has(name)) load(name);
  return shapes.get(name);
}

async function look() {
  visit = live.visit;
  const found = await folderNames().catch(() => []);
  if (String(found) === String(names)) return;
  names = found;
  shapes.clear();
  update();
}

async function load(name) {
  shapes.set(name, null);
  try {
    shapes.set(name, readShape(await folderModel(name)));
    update();
  } catch {
    // The ship keeps the drawing that the page has itself.
  }
}

// ---- Which file is which ship ----

/** What a file says about a ship that neither the game nor the list of ships says. */
const MORE_WORDS = { ORIG_600i: 'explorer' };
const wordsOf = (text) => text.toLowerCase().split(/[^a-z0-9]+/).filter(Boolean);

/**
 * The file for a ship, or null. All words in its name must be words of the ship, and the file that says most about the
 * ship wins: a special edition gets the model of its ship, but a Golem doesn't get the model of the Golem OX.
 */
export function modelFor({ class_name, name }, files) {
  const mine = new Set(wordsOf(`${class_name} ${name} ${MORE_WORDS[class_name] ?? ''}`));
  let [best, most] = [null, 1];
  for (const file of files) {
    const words = wordsOf(file);
    if (words.length <= most || !words.every((word) => mine.has(word))) continue;
    [best, most] = [file, words.length];
  }
  return best;
}

// ---- What is in a file ----

/** Corners of a triangle that turn less than this from their neighbours look round. This is the cosine. */
const ROUND = 0.75;

/** The file has x to the nose, y to the left and z up. Ours has x to the left, y up and z to the nose. */
const OUR_WAY = [1, 2, 0];

/** Reads a model that the app has checked. All of it fits in a ball of size 1, like every drawing on this page. */
export function readShape(bytes) {
  const header = new DataView(bytes);
  const [pointCount, triangleCount, lineCount, strongCount] = [12, 16, 20, 24].map((at) => header.getUint32(at, true));
  const numbersAt = 60 + pointCount * 12;
  const numberAt = (i) => header.getUint16(numbersAt + i * 2, true);
  const { points, half } = fitted((i, k) => header.getFloat32(60 + (i * 3 + OUR_WAY[k]) * 4, true), pointCount);
  const corners = Uint16Array.from({ length: triangleCount * 3 }, (_, i) => numberAt(i));

  const lines = new Float32Array(lineCount * 7);
  for (let i = 0; i < lineCount; i++) {
    for (const end of [0, 1]) {
      const point = numberAt(triangleCount * 3 + i * 2 + end) * 3;
      lines.set(points.subarray(point, point + 3), i * 7 + end * 3);
    }
    lines[i * 7 + 6] = partNumber(i < strongCount ? 'hull' : 'detail');
  }
  return {
    hull: { triangles: skinOf(points, corners), lines },
    weapons: { triangles: [], lines: [] },
    engines: [],
    half,
    isShell: true,
  };
}

/** The points with their middle at 0 and the corners of the box around them at a distance of 1. */
function fitted(valueAt, count) {
  const points = new Float32Array(count * 3);
  const [low, high] = [Array(3).fill(Infinity), Array(3).fill(-Infinity)];
  for (let i = 0; i < points.length; i++) {
    const k = i % 3;
    points[i] = valueAt((i - k) / 3, k);
    low[k] = Math.min(low[k], points[i]);
    high[k] = Math.max(high[k], points[i]);
  }
  const size = high.map((value, k) => (value - low[k]) / 2);
  const scale = 1 / Math.hypot(...size);
  if (!Number.isFinite(scale)) throw new Error('All points of this model are in one place.');
  for (let i = 0; i < points.length; i++) points[i] = (points[i] - (low[i % 3] + high[i % 3]) / 2) * scale;
  return { points, half: size.map((value) => value * scale) };
}

/** The triangles in the form of pen.js. The files don't say which way the skin faces, so that is worked out here. */
function skinOf(points, corners) {
  const flat = new Float32Array(corners.length);
  const around = new Float32Array(points.length);
  for (let i = 0; i < corners.length; i += 3) {
    const [a, b, c] = [0, 1, 2].map((n) => corners[i + n] * 3);
    const [u, v] = [b, c].map((point) => [0, 1, 2].map((k) => points[point + k] - points[a + k]));
    // As long as the triangle is big, so big ones count for more in the middle.
    const normal = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
    flat.set(normal, i);
    for (const point of [a, b, c]) for (let k = 0; k < 3; k++) around[point + k] += normal[k];
  }
  const hull = partNumber('hull');
  const triangles = new Float32Array(corners.length * 7);
  for (let i = 0; i < corners.length; i++) {
    const [point, face] = [corners[i] * 3, i - (i % 3)];
    const own = unit(flat, face);
    const round = unit(around, point);
    // A triangle as thin as a line faces nowhere itself.
    const isLine = !own.some(Boolean);
    const isRound = isLine || own[0] * round[0] + own[1] * round[1] + own[2] * round[2] > ROUND;
    triangles.set(points.subarray(point, point + 3), i * 7);
    triangles.set(isRound ? round : own, i * 7 + 3);
    triangles[i * 7 + 6] = hull;
  }
  return triangles;
}

function unit(list, at) {
  const [x, y, z] = [list[at], list[at + 1], list[at + 2]];
  const length = Math.hypot(x, y, z) || 1;
  return [x / length, y / length, z / length];
}
