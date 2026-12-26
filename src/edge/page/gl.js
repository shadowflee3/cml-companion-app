// Draws our schematic of a ship (schematic.js) as a hologram, with WebGL and nothing else: it runs beside the game, so
// there is no library, there are no picture files, and it only draws when something changed.
import { PARTS } from './schematic.js';

const COUNT = PARTS.length;

const SKIN_VERTEX = `
attribute vec3 place;
attribute vec3 normal;
attribute float part;
uniform mat4 view;
uniform mat3 turn;
uniform vec3 colors[${COUNT}];
uniform float glow[${COUNT}];
varying vec3 color, facing, spot;
varying float light;
void main() {
  int i = int(part + .5);
  color = colors[i];
  light = glow[i];
  facing = turn * normal;
  spot = place;
  gl_Position = view * vec4(place, 1.);
}`;

// The hull is glass with a bright edge and fine bands along the ship. Everything else is solid.
const SKIN_FRAGMENT = `
precision mediump float;
varying vec3 color, facing, spot;
varying float light;
uniform float isGlass;
uniform float strength;
void main() {
  vec3 n = normalize(facing);
  float edge = 1. - abs(n.z);
  if (isGlass > .5) {
    float band = smoothstep(.82, 1., abs(fract(spot.z * 26.) * 2. - 1.)) * .10;
    float o = (.055 + .62 * pow(edge, 1.6) + band) * strength;
    gl_FragColor = vec4(color * o, o * .75);
  } else {
    float shade = .34 + .5 * max(0., dot(n, normalize(vec3(-.35, .75, .6)))) + .5 * pow(edge, 2.);
    float o = light * strength;
    gl_FragColor = vec4(color * shade * o, o);
  }
}`;

// A line is a thin rectangle that always faces you, so it is as thick on every screen. `corner` holds which end of the
// line this is (0 or 1), and which side of it (-1 or 1).
const LINE_VERTEX = `
attribute vec3 from;
attribute vec3 to;
attribute vec2 corner;
attribute float part;
uniform mat4 view;
uniform vec2 size;
uniform float width;
uniform vec3 colors[${COUNT}];
uniform float glow[${COUNT}];
varying vec3 color;
varying float light;
void main() {
  vec4 a = view * vec4(from, 1.), b = view * vec4(to, 1.);
  vec2 way = (b.xy / b.w - a.xy / a.w) * size;
  float far = length(way);
  way = far > .0001 ? way / far : vec2(1., 0.);
  vec4 end = corner.x < .5 ? a : b;
  end.xy += vec2(-way.y, way.x) * corner.y * width / size * end.w;
  int i = int(part + .5);
  color = colors[i];
  light = glow[i];
  gl_Position = end;
}`;
const LINE_FRAGMENT = `
precision mediump float;
varying vec3 color;
varying float light;
uniform float strength;
void main() {
  float o = strength * light;
  gl_FragColor = vec4(color * o, o);
}`;

// ---- What the drawing of RSI's models (plain.js) uses too ----

/** The WebGL of a canvas, or null when this browser has none. */
export function webgl(canvas) {
  return canvas.getContext('webgl', { antialias: true, powerPreference: 'low-power' });
}

/** A program with the places of its inputs: `inputs` for each corner, `values` for the whole drawing. */
export function compile(gl, vertex, fragment) {
  const program = gl.createProgram();
  for (const [kind, source] of [[gl.VERTEX_SHADER, vertex], [gl.FRAGMENT_SHADER, fragment]]) {
    const shader = gl.createShader(kind);
    gl.shaderSource(shader, source);
    gl.compileShader(shader);
    gl.attachShader(program, shader);
  }
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) throw new Error('This browser can’t draw it.');
  const names = (kind, info, place) =>
    Object.fromEntries(
      Array.from({ length: gl.getProgramParameter(program, kind) }, (_, i) => {
        const name = gl[info](program, i).name.replace('[0]', '');
        return [name, gl[place](program, name)];
      }),
    );
  return {
    program,
    inputs: names(gl.ACTIVE_ATTRIBUTES, 'getActiveAttrib', 'getAttribLocation'),
    values: names(gl.ACTIVE_UNIFORMS, 'getActiveUniform', 'getUniformLocation'),
  };
}

const FAR = 5.2;
const OPENING = 2 * Math.atan(1 / FAR);

/** The matrix for a view of the ship, and the turn alone for the light. */
export function camera({ yaw, pitch, zoom, x, y }, width, height) {
  const [cy, sy, cp, sp] = [Math.cos(yaw), Math.sin(yaw), Math.cos(pitch), Math.sin(pitch)];
  // Turns around the ship's own upright axis, then tilts towards you.
  const turn = [cy, sp * sy, -cp * sy, 0, cp, sp, sy, -sp * cy, cp * cy];
  // Half of the zoom comes closer, the other half opens the lens.
  const closer = Math.sqrt(zoom);
  const move = [...turn.slice(0, 3), 0, ...turn.slice(3, 6), 0, ...turn.slice(6), 0, x, y, -FAR / closer, 1];
  const lens = (closer / Math.tan(OPENING / 2)) * Math.min(1, width / height);
  const [near, far] = [0.05, 24];
  const [a, b] = [(far + near) / (near - far), (2 * far * near) / (near - far)];
  const view = [];
  for (let i = 0; i < 16; i += 4) {
    const [px, py, pz, pw] = move.slice(i, i + 4);
    view.push((px * lens * height) / width, py * lens, pz * a + pw * b, -pz);
  }
  return { view, turn };
}

/** Where a point of the ship is on the canvas, in the page's own pixels. */
export function placeOn(canvas, view, [x, y, z]) {
  const row = (i) => view[i] * x + view[i + 4] * y + view[i + 8] * z + view[i + 12];
  const depth = row(3);
  return [((row(0) / depth) * 0.5 + 0.5) * canvas.clientWidth, (0.5 - (row(1) / depth) * 0.5) * canvas.clientHeight];
}

/** Gives the graphics memory back at once. Browsers keep it for a while otherwise. */
export const letGo = (gl) => gl.getExtension('WEBGL_lose_context')?.loseContext();

// ---- The hologram ----

const FLOAT = 4;
const SKIN = [['place', 3], ['normal', 3], ['part', 1]];
const LINE = [['from', 3], ['to', 3], ['corner', 2], ['part', 1]];

const BRIGHT = new Float32Array(COUNT).fill(1);
const everyPart = (color) => new Float32Array(Array(COUNT).fill(color).flat());
const SHIELD_COLORS = [
  [0.3, everyPart([1, 0.48, 0.42])], [0.6, everyPart([1, 0.65, 0.3])], [Infinity, everyPart([0.45, 0.72, 1])],
];
const STRUCK = everyPart([1, 0.35, 0.28]);

export class HologramDrawing {
  #gl;
  #canvas;
  #skins;
  #lines;
  #meshes = {};
  #shields = { count: 0, sides: [] };
  #half = null;
  #camera = null;

  constructor(canvas) {
    this.#canvas = canvas;
    this.#gl = webgl(canvas);
    this.#skins = compile(this.#gl, SKIN_VERTEX, SKIN_FRAGMENT);
    this.#lines = compile(this.#gl, LINE_VERTEX, LINE_FRAGMENT);
  }

  /** Takes what `drawShip` made. */
  setShip({ hull, parts, half }) {
    Object.values(this.#meshes).forEach((mesh) => this.#gl.deleteBuffer(mesh.buffer));
    this.#meshes = {
      hull: this.#mesh(hull.triangles),
      hullLines: this.#lineMesh(hull.lines),
      parts: this.#mesh(parts.triangles),
      partLines: this.#lineMesh(parts.lines),
      floor: this.#lineMesh(floor(half)),
    };
    this.#half = half;
    this.#shields.count = 0;
  }

  #mesh(corners, size = 7) {
    const gl = this.#gl;
    const buffer = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
    gl.bufferData(gl.ARRAY_BUFFER, corners, gl.STATIC_DRAW);
    return { buffer, count: corners.length / size };
  }

  /** Each line becomes two triangles. */
  #lineMesh(lines) {
    const corners = [[0, -1], [0, 1], [1, 1], [0, -1], [1, 1], [1, -1]];
    const out = new Float32Array((lines.length / 7) * corners.length * 9);
    let at = 0;
    for (let i = 0; i < lines.length; i += 7) {
      for (const corner of corners) {
        out.set(lines.subarray(i, i + 6), at);
        out.set([...corner, lines[i + 6]], at + 6);
        at += 9;
      }
    }
    return this.#mesh(out, 9);
  }

  #use({ program, values }, colors, glow) {
    const gl = this.#gl;
    gl.useProgram(program);
    gl.uniformMatrix4fv(values.view, false, this.#camera.view);
    gl.uniform3fv(values.colors, colors);
    gl.uniform1fv(values.glow, glow);
  }

  #paint({ inputs, values }, mesh, layout, strength) {
    const gl = this.#gl;
    if (!mesh.count) return;
    const stride = layout.reduce((sum, [, size]) => sum + size * FLOAT, 0);
    gl.bindBuffer(gl.ARRAY_BUFFER, mesh.buffer);
    let offset = 0;
    for (const [name, size] of layout) {
      gl.enableVertexAttribArray(inputs[name]);
      gl.vertexAttribPointer(inputs[name], size, gl.FLOAT, false, stride, offset);
      offset += size * FLOAT;
    }
    gl.uniform1f(values.strength, strength);
    gl.drawArrays(gl.TRIANGLES, 0, mesh.count);
    for (const [name] of layout) gl.disableVertexAttribArray(inputs[name]);
  }

  #skin(mesh, { colors, glow = BRIGHT, strength = 1, isGlass = false }) {
    this.#use(this.#skins, colors, glow);
    this.#gl.uniformMatrix3fv(this.#skins.values.turn, false, this.#camera.turn);
    this.#gl.uniform1f(this.#skins.values.isGlass, isGlass ? 1 : 0);
    this.#paint(this.#skins, mesh, SKIN, strength);
  }

  #line(mesh, { colors, glow = BRIGHT, strength, width }) {
    const { values } = this.#lines;
    const { width: w, height: h, clientWidth } = this.#canvas;
    this.#use(this.#lines, colors, glow);
    this.#gl.uniform2f(values.size, w, h);
    this.#gl.uniform1f(values.width, width * Math.max(1, w / clientWidth));
    this.#paint(this.#lines, mesh, LINE, strength);
  }

  /** `colors` and `glow` hold a value for each of PARTS. `shields` holds { level, isStruck } for each side. */
  draw(from, { colors, glow, shields }) {
    const gl = this.#gl;
    const { width, height } = this.#canvas;
    if (gl.isContextLost()) return;
    this.#camera = camera(from, width, height);
    const { hull, hullLines, parts, partLines, floor: ground } = this.#meshes;
    gl.viewport(0, 0, width, height);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    gl.enable(gl.BLEND);
    gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA);
    this.#line(ground, { colors, strength: 0.2, width: 0.8 });

    gl.enable(gl.DEPTH_TEST);
    gl.enable(gl.POLYGON_OFFSET_FILL);
    gl.polygonOffset(1, 1);
    // First the lines at the back of the hull, very weak.
    this.#cover(hull, colors);
    gl.depthFunc(gl.GREATER);
    this.#line(hullLines, { colors, strength: 0.09, width: 0.7 });
    gl.depthFunc(gl.LEQUAL);
    // Then what is inside, as if the hull weren't there.
    gl.depthMask(true);
    gl.clear(gl.DEPTH_BUFFER_BIT);
    this.#skin(parts, { colors, glow, strength: 0.92 });
    this.#line(partLines, { colors, glow, strength: 0.55, width: 0.7 });
    // Then the glass over it, only the side towards you.
    gl.clear(gl.DEPTH_BUFFER_BIT);
    this.#cover(hull, colors);
    this.#skin(hull, { colors, isGlass: true });
    this.#line(hullLines, { colors, strength: 0.5, width: 0.9 });
    gl.disable(gl.POLYGON_OFFSET_FILL);
    gl.disable(gl.DEPTH_TEST);
    this.#drawShields(shields);
    gl.depthMask(true);
  }

  /** Notes how far away the hull is, without painting it. Nothing after this changes that. */
  #cover(hull, colors) {
    const gl = this.#gl;
    gl.colorMask(false, false, false, false);
    this.#skin(hull, { colors, isGlass: true });
    gl.colorMask(true, true, true, true);
    gl.depthMask(false);
  }

  #drawShields(shields) {
    if (!shields.length) return;
    if (this.#shields.count !== shields.length) {
      this.#shields.sides.flatMap(Object.values).forEach((mesh) => this.#gl.deleteBuffer(mesh.buffer));
      const sides = shell(this.#half, shields.length).map(({ triangles, lines }) => ({
        skin: this.#mesh(triangles),
        lines: this.#lineMesh(lines),
      }));
      this.#shields = { count: shields.length, sides };
    }
    shields.forEach(({ level, isStruck }, i) => {
      const { skin, lines } = this.#shields.sides[i];
      const colors = isStruck ? STRUCK : SHIELD_COLORS.find(([below]) => level < below)[1];
      if (level > 0.01 || isStruck) {
        this.#skin(skin, { colors, isGlass: true, strength: isStruck ? 0.75 : 0.05 + 0.14 * level });
      }
      this.#line(lines, { colors, strength: isStruck ? 0.9 : 0.1 + 0.25 * level, width: isStruck ? 1.6 : 0.8 });
    });
  }

  /** Where a point of the ship was on the canvas at the last drawing. */
  project(place) {
    return placeOn(this.#canvas, this.#camera.view, place);
  }

  end() {
    letGo(this.#gl);
  }
}

/** The shield around the ship, cut into as many sides as the game gives: front, back, left, right. */
function shell(half, count) {
  const [ROUND, HIGH] = [36, 10];
  const radius = [half[0] * 1.16 + 0.07, half[1] * 1.3 + 0.09, half[2] * 1.08 + 0.06];
  const at = (i, j) => {
    const around = (i / ROUND) * Math.PI * 2;
    const up = ((j / HIGH) * 2 - 1) * 1.18;
    return [Math.sin(around) * Math.cos(up), Math.sin(up), Math.cos(around) * Math.cos(up)];
  };
  const sideAt = (i) => {
    const degrees = (((i + ROUND) % ROUND) + 0.5) * (360 / ROUND);
    if (count === 1) return 0;
    if (count === 2) return degrees < 90 || degrees > 270 ? 0 : 1;
    if (degrees < 45 || degrees >= 315) return 0;
    if (degrees < 135) return 2;
    return degrees < 225 ? 1 : 3;
  };
  const sides = Array.from({ length: count }, () => ({ triangles: [], lines: [] }));
  const wide = (point) => point.map((value, k) => value * radius[k]);
  for (let i = 0; i < ROUND; i++) {
    const { triangles, lines } = sides[sideAt(i)];
    for (let j = 0; j < HIGH; j++) {
      const corners = [at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)];
      for (const n of [0, 1, 2, 0, 2, 3]) triangles.push(...wide(corners[n]), ...corners[n], 0);
      const edge = (a, b) => lines.push(...wide(corners[a]), ...wide(corners[b]), 0);
      if (j === HIGH / 2 || j === 0) edge(0, 1);
      if (j === HIGH - 1) edge(3, 2);
      if (sideAt(i - 1) !== sideAt(i)) edge(0, 3);
      if (sideAt(i + 1) !== sideAt(i)) edge(1, 2);
    }
  }
  return sides.map(({ triangles, lines }) => ({
    triangles: new Float32Array(triangles),
    lines: new Float32Array(lines),
  }));
}

/** Two rings under the ship, with a mark every 15 degrees and an arrow at the front. */
function floor(half) {
  const y = -half[1] - 0.12;
  const at = (i, count, radius) => {
    const angle = (i / count) * Math.PI * 2;
    return [Math.sin(angle) * radius, y, Math.cos(angle) * radius];
  };
  const lines = [];
  for (const radius of [0.5, 0.94]) {
    for (let i = 0; i < 64; i++) lines.push(...at(i, 64, radius), ...at(i + 1, 64, radius), 0);
  }
  for (let i = 0; i < 24; i++) lines.push(...at(i, 24, i % 6 ? 0.89 : 0.82), ...at(i, 24, 0.94), 0);
  for (const x of [-0.04, 0.04]) lines.push(x, y, 0.97, 0, y, 1.04, 0);
  return new Float32Array(lines);
}
