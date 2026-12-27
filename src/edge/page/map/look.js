// How the planets, moons and stars are drawn: small lit balls in their own colours. The drawings are made here from a few
// numbers. No picture or model from the game is used.

/** The colour, the darker marks on it, and `bands` for a planet of gas. */
const LOOKS = {
  Stanton: { colour: '#ffe2a8', glow: '#e6b655' },
  Pyro: { colour: '#ffb28a', glow: '#e2603a' },
  Nyx: { colour: '#dfe6ff', glow: '#7f95d8' },
  Hurston: { colour: '#b98f63', marks: '#8a6540' },
  Crusader: { colour: '#e3b99a', marks: '#c98f74', bands: 7 },
  ArcCorp: { colour: '#a77f6b', marks: '#e9b27c' },
  microTech: { colour: '#bcd6e2', marks: '#7fa3b6' },
  'Pyro I': { colour: '#8f6a5b', marks: '#5f443a' },
  Monox: { colour: '#c7a274', marks: '#9a7a52' },
  Bloom: { colour: '#8fa678', marks: '#637a50' },
  'Pyro IV': { colour: '#a87058', marks: '#7b4d3b' },
  'Pyro V': { colour: '#cf9b63', marks: '#a66f41', bands: 8 },
  Terminus: { colour: '#93a4ab', marks: '#66777e' },
  'Nyx I': { colour: '#8d93a8', marks: '#646a80' },
  Aberdeen: { colour: '#c2a45c', marks: '#94793a' },
  Magda: { colour: '#a58a6c', marks: '#7a6349' },
  Daymar: { colour: '#c4a27e', marks: '#97775a' },
  Yela: { colour: '#c3d1d8', marks: '#8fa3ad' },
  Cellin: { colour: '#a9a9a4', marks: '#7b7b77' },
  Lyria: { colour: '#b9c6d2', marks: '#8797a6' },
  Wala: { colour: '#8fa398', marks: '#65796e' },
};
const PLAIN = { colour: '#a7a49d', marks: '#7a776f' };
export const lookOf = (body) => LOOKS[body.name] ?? PLAIN;

/** The same numbers each time for the same body, so that it looks the same each time. */
export function dice(seed) {
  let state = 2166136261;
  for (const letter of seed) state = Math.imul(state ^ letter.charCodeAt(0), 16777619);
  return () => {
    state = Math.imul(state ^ (state >>> 15), 2246822507) ^ (state >>> 13);
    return (state >>> 0) / 4294967296;
  };
}

/** Marks on a ball: the direction of each from the middle, and its size as a part of the radius. */
const marks = new Map();
function marksOf(body) {
  if (!marks.has(body.id)) {
    const roll = dice(body.name);
    marks.set(
      body.id,
      Array.from({ length: 46 }, () => {
        const z = roll() * 2 - 1;
        const round = roll() * 2 * Math.PI;
        const flat = Math.sqrt(1 - z * z);
        return { x: flat * Math.cos(round), y: flat * Math.sin(round), z, size: 0.05 + roll() ** 3 * 0.3 };
      }),
    );
  }
  return marks.get(body.id);
}

export function drawStar(pen, { x, y, radius }, body) {
  const { colour, glow } = lookOf(body);
  const shine = pen.createRadialGradient(x, y, radius * 0.6, x, y, radius * 5);
  shine.addColorStop(0, `${glow}88`);
  shine.addColorStop(0.35, `${glow}26`);
  shine.addColorStop(1, `${glow}00`);
  pen.fillStyle = shine;
  circle(pen, x, y, radius * 5);
  const ball = pen.createRadialGradient(x, y, 0, x, y, radius);
  ball.addColorStop(0, '#fffaf0');
  ball.addColorStop(0.7, colour);
  ball.addColorStop(1, glow);
  pen.fillStyle = ball;
  circle(pen, x, y, radius);
}

/**
 * A lit ball. `turn` puts a direction in the game into { x, y, depth } on the screen, and `light` is where the star is, as
 * a direction on the screen with length 1 or less.
 */
export function drawBall(pen, { x, y, radius }, body, turn, light) {
  const look = lookOf(body);
  pen.save();
  pen.beginPath();
  pen.arc(x, y, radius, 0, 2 * Math.PI);
  pen.clip();
  pen.fillStyle = look.colour;
  pen.fillRect(x - radius, y - radius, radius * 2, radius * 2);
  pen.fillStyle = look.marks;
  if (look.bands) drawBands(pen, { x, y, radius }, look.bands, turn);
  else if (radius > 9) drawMarks(pen, { x, y, radius }, body, turn);
  // The side away from the star is dark, with a soft edge between.
  const lit = { x: x + light.x * radius * 0.75, y: y + light.y * radius * 0.75 };
  const shade = pen.createRadialGradient(lit.x, lit.y, radius * 0.15, lit.x, lit.y, radius * 1.75);
  shade.addColorStop(0, '#ffffff30');
  shade.addColorStop(0.35, '#00000000');
  shade.addColorStop(0.75, '#0b0d10a8');
  shade.addColorStop(1, '#0b0d10e6');
  pen.fillStyle = shade;
  pen.fillRect(x - radius, y - radius, radius * 2, radius * 2);
  pen.restore();
}

function drawMarks(pen, { x, y, radius }, body, turn) {
  pen.globalAlpha = 0.42;
  for (const mark of marksOf(body)) {
    const at = turn(mark);
    if (at.depth <= 0.05) continue;
    const width = mark.size * radius;
    pen.beginPath();
    pen.ellipse(x + at.x * radius, y + at.y * radius, width * at.depth, width, Math.atan2(at.y, at.x), 0, 2 * Math.PI);
    pen.fill();
  }
  pen.globalAlpha = 1;
}

function drawBands(pen, { x, y, radius }, count, turn) {
  const up = turn({ x: 0, y: 0, z: 1 });
  pen.lineCap = 'butt';
  pen.strokeStyle = pen.fillStyle;
  for (let i = 0; i < count; i++) {
    const z = -0.86 + (1.72 * (i + 0.5)) / count;
    const flat = Math.sqrt(1 - z * z);
    pen.globalAlpha = i % 2 ? 0.5 : 0.22;
    pen.lineWidth = (radius * 1.1) / count;
    pen.beginPath();
    pen.ellipse(x, y + up.y * z * radius, flat * radius, flat * radius * Math.abs(up.depth), 0, 0, up.depth > 0 ? Math.PI : -Math.PI, up.depth <= 0);
    pen.stroke();
  }
  pen.globalAlpha = 1;
}

export function circle(pen, x, y, radius) {
  pen.beginPath();
  pen.arc(x, y, radius, 0, 2 * Math.PI);
  pen.fill();
}
