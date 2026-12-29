// Draws a model from RSI's Fan Kit as it is: plain gray under plain light. No color, glow, line or see-through, because
// the kit's guidelines rule out changes and effects.
import { camera, compile, letGo, webgl } from './gl.js';

const VERTEX = `
attribute vec3 place;
attribute vec3 normal;
uniform mat4 view;
uniform mat3 turn;
varying vec3 facing;
void main() {
  facing = turn * normal;
  gl_Position = view * vec4(place, 1.);
}`;
const FRAGMENT = `
precision mediump float;
varying vec3 facing;
void main() {
  vec3 n = normalize(facing);
  if (n.z < 0.) n = -n;
  float light = .2 + .5 * max(0., dot(n, vec3(-.36, .72, .59))) + .2 * max(0., dot(n, vec3(.67, .09, .74)));
  gl_FragColor = vec4(vec3(light), 1.);
}`;

export class PlainDrawing {
  #gl;
  #canvas;
  #program;
  #places;
  #normals;
  #count = 0;

  constructor(canvas) {
    this.#canvas = canvas;
    this.#gl = webgl(canvas);
    this.#program = compile(this.#gl, VERTEX, FRAGMENT);
    this.#places = this.#gl.createBuffer();
    this.#normals = this.#gl.createBuffer();
  }

  /** Takes what `upright` in model.js made. */
  setShip({ corners, places, normals }) {
    const gl = this.#gl;
    const all = new Float32Array(corners.length * 3);
    corners.forEach((corner, i) => all.set(places.subarray(corner * 3, corner * 3 + 3), i * 3));
    this.#count = corners.length;
    gl.bindBuffer(gl.ARRAY_BUFFER, this.#places);
    gl.bufferData(gl.ARRAY_BUFFER, all, gl.STATIC_DRAW);
    gl.bindBuffer(gl.ARRAY_BUFFER, this.#normals);
    gl.bufferData(gl.ARRAY_BUFFER, normals, gl.STATIC_DRAW);
  }

  draw(from) {
    const gl = this.#gl;
    const { width, height } = this.#canvas;
    if (gl.isContextLost()) return;
    const { program, inputs, values } = this.#program;
    const { view, turn } = camera(from, width, height);
    gl.viewport(0, 0, width, height);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    gl.enable(gl.DEPTH_TEST);
    gl.useProgram(program);
    gl.uniformMatrix4fv(values.view, false, view);
    gl.uniformMatrix3fv(values.turn, false, turn);
    gl.enableVertexAttribArray(inputs.place);
    gl.enableVertexAttribArray(inputs.normal);
    gl.bindBuffer(gl.ARRAY_BUFFER, this.#places);
    gl.vertexAttribPointer(inputs.place, 3, gl.FLOAT, false, 0, 0);
    gl.bindBuffer(gl.ARRAY_BUFFER, this.#normals);
    gl.vertexAttribPointer(inputs.normal, 3, gl.BYTE, true, 0, 0);
    gl.drawArrays(gl.TRIANGLES, 0, this.#count);
  }

  end() {
    letGo(this.#gl);
  }
}
