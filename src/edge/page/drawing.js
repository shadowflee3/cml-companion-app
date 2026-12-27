// The ships that Sokren drew by hand for SC Telemetry Deck (sokren/holo-data.js), ready for our hologram. They are made
// by eye, from pictures of the ships, without any file of the game.
import { partNumber } from './components.js';
import { HULLS } from './sokren/holo-data.js';
import { buildHull } from './sokren/holo-mesh.js';

const drawings = new Map(HULLS.flatMap((drawing) => drawing.ids.map((id) => [id, drawing])));

/** The drawing for the game's name of a ship, or null. A special edition has more words, and the same shape. */
export function drawingOf(className) {
  const words = className.toLowerCase().split('_');
  for (let count = words.length; count >= 2; count--) {
    const drawing = drawings.get(words.slice(0, count).join('_'));
    if (drawing) return drawing;
  }
  if (words.length < 2) return null;
  // The other way round: the drawing's name has a version in it that the game's name doesn't.
  const longer = [...drawings.keys()].find((id) => id.startsWith(`${words.join('_')}_`));
  return drawings.get(longer) ?? null;
}

/** Guns and turrets are these letters in the drawing's text. */
const WEAPONS = new Set(['G', 'J', 'T']);
const NUMBERS = { skin: 11, line: 66 };

/** Turns what moves to how the ship flies: wings open, and what moves with the landing gear or a door closed. */
function turner({ at, turn, open, by, across }) {
  const angle = by === 'wings' ? open : turn;
  const [cos, sin] = [Math.cos(angle), Math.sin(angle)];
  const [a, b] = across ? [1, 2] : [2, 0];
  return (point, isPlace) => {
    const from = isPlace ? at : [0, 0, 0];
    const [u, v] = [point[a] - from[a], point[b] - from[b]];
    const turned = [...point];
    turned[a] = from[a] + u * cos - v * sin;
    turned[b] = from[b] + u * sin + v * cos;
    return turned;
  };
}
const asDrawn = (point) => [...point];

/** The drawing has x to the right, y to the nose and z up. Ours has x to the left, y up and z to the nose. */
const ourWay = ([x, y, z]) => [-x, z, y];

/**
 * The hull and the weapons as triangles and lines in the form of pen.js, and the engines: where each one ends and how
 * wide it is. All of it fits in a ball of size 1, and `half` is half its width, height and length.
 */
export function shapeOf({ parts, round, volume, moves }) {
  const mesh = buildHull(parts, round, volume, moves);
  const pieces = [
    { ...mesh, move: asDrawn },
    ...(mesh.vtol ? [{ ...mesh.vtol, move: asDrawn }] : []),
    ...mesh.wings.map((wing) => ({ ...wing, move: turner(wing) })),
  ];
  const fit = fitter(pieces);
  const [hull, weapons] = [{ triangles: [], lines: [] }, { triangles: [], lines: [] }];
  const engines = [];
  for (const { tri, kinds, rim, fine, lineKinds, plumes, move } of pieces) {
    const place = (list, i) => fit.place(ourWay(move(list.subarray(i, i + 3), true)));
    for (let i = 0; i < tri.length; i += NUMBERS.skin) {
      const isWeapon = WEAPONS.has(kinds[Math.floor(i / NUMBERS.skin / 3)]);
      const part = isWeapon ? 'weapons' : tri[i + 10] ? 'glass' : 'hull';
      const normal = ourWay(move(tri.subarray(i + 3, i + 6), false));
      (isWeapon ? weapons : hull).triangles.push(...place(tri, i), ...normal, partNumber(part));
    }
    [rim, fine].forEach((list, which) => {
      const isFine = which === 1;
      for (let i = 0; i < list.length; i += NUMBERS.line) {
        const isWeapon = WEAPONS.has(lineKinds[which][i / NUMBERS.line]);
        const part = isWeapon ? 'weapons' : isFine ? 'detail' : list[i + 9] ? 'glass' : 'hull';
        (isWeapon ? weapons : hull).lines.push(...place(list, i), ...place(list, i + 3), partNumber(part));
      }
    });
    for (const { at, r } of plumes) {
      engines.push({ place: fit.place(ourWay(move(at, true))), radius: r * fit.scale });
    }
  }
  return { hull, weapons, engines, half: fit.half };
}

/** A ship with one wing longer than the other turns around its engines. This much of its width is still the middle. */
const STILL_MIDDLE = 0.02;

/** Puts the middle of all pieces at 0, and the corners of the box around them at a distance of 1. */
function fitter(pieces) {
  const [low, high] = [Array(3).fill(Infinity), Array(3).fill(-Infinity)];
  for (const { tri, move } of pieces) {
    for (let i = 0; i < tri.length; i += NUMBERS.skin) {
      ourWay(move(tri.subarray(i, i + 3), true)).forEach((value, k) => {
        low[k] = Math.min(low[k], value);
        high[k] = Math.max(high[k], value);
      });
    }
  }
  const engines = pieces.flatMap(({ plumes, move }) => plumes.map(({ at }) => ourWay(move(at, true))[0]));
  const middle = (Math.min(...engines) + Math.max(...engines)) / 2;
  if (engines.length > 1 && Math.abs(middle - (low[0] + high[0]) / 2) > (high[0] - low[0]) * STILL_MIDDLE) {
    const reach = Math.max(high[0] - middle, middle - low[0]);
    [low[0], high[0]] = [middle - reach, middle + reach];
  }
  const size = high.map((value, k) => (value - low[k]) / 2);
  const scale = 1 / Math.hypot(...size);
  return {
    scale,
    half: size.map((value) => value * scale),
    place: (point) => point.map((value, k) => (value - (low[k] + high[k]) / 2) * scale),
  };
}
