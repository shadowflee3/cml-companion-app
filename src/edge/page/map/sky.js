// The picture of the map: one canvas, which is only drawn again when something changed. A drag moves
// it. The right button or two fingers turn it, and the wheel or a pinch zooms. Everything stands where it is in the game, but planets and moons are drawn bigger than
// they are, or you wouldn't see them.
import { distance } from './places.js';
import { circle, dice, drawBall, drawStar, lookOf } from './look.js';

const COLOURS = {
  text: '#f3f1ec', muted: '#b3bac4', line: '#343942', calm: '#93a7ba', gold: '#e6b655', bad: '#ff7a6b', back: '#111316',
  mate: '#8cc4ff', onMate: '#0d1b2b',
};
const RAD = Math.PI / 180;
const YAW = -20 * RAD;
const MOVE_MS = 650;
/** How far a drag of one pixel turns it. */
const TURN = { yaw: 0.0065, pitch: 0.005 };
/** The keys that move it, and which way the view goes. */
const KEYS = {
  ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1],
  KeyA: [-1, 0], KeyD: [1, 0], KeyW: [0, -1], KeyS: [0, 1],
};

const clamp = (value, low, high) => Math.max(low, Math.min(high, value));
const mix = (a, b, part) => a + (b - a) * part;
const soft = (t) => t * t * (3 - 2 * t);

/** The name on the map. A station's long name is short there: CRU-L1. */
export const shortName = ({ name }) => /^([A-Z]{3}-L\d) /.exec(name)?.[1] ?? name;

/** What is written first when there isn't room for every name. */
const RANK = { star: 9, planet: 2, city: 3, moon: 4, gateway: 3, station: 5, outpost: 6, asteroid: 8, relay: 8 };

/** What of a scene is in the picture. The same again needs no new drawing, and that saves nearly all of the work. */
function keyOf({ ways, shown, ship, dangers, mates, covers }) {
  const id = (place) => place?.id ?? null;
  return JSON.stringify([
    ways.map(({ way, isMain, now }) => [isMain, now, id(way.from), way.jumps.map(({ to }) => id(to))]),
    id(shown),
    ship && [id(ship.place), id(ship.from), id(ship.to), Math.round((ship.part ?? 0) * 500)],
    dangers.map(({ place, what, isMaybe }) => [id(place), what, isMaybe]),
    mates.map(({ name, place, from, to, part }) => [name, id(place), from && [id(from), id(to), Math.round(part * 500)]]),
    covers.map(({ x, y, wide, high }) => [x, y, wide, high].map(Math.round)),
  ]);
}

export class Sky {
  /**
   * `onPick` gets the place that was tapped, or null. `onView` is called when the picture shows something else, and
   * `onReset` when somebody wants the start view back.
   */
  constructor(canvas, places, { onPick, onView, onReset }) {
    Object.assign(this, { canvas, places, onPick, onView, onReset });
    this.pen = canvas.getContext('2d');
    this.width = 0;
    this.height = 0;
    /** Everything grows with the size of the text. */
    this.unit = 1;
    this.system = 'Stanton';
    /** The planet or moon in the middle, or null for the whole system. */
    this.body = null;
    this.centre = { x: 0, y: 0, z: 0 };
    this.scale = 1e5;
    this.yaw = YAW;
    this.pitch = 50 * RAD;
    this.scene = { ways: [], dangers: [], mates: [] };
    this.drawn = [];
    this.move = null;
    /** Moved, turned or zoomed by hand since the map last went somewhere by itself. */
    this.isMoved = false;
    /** For a screen where one finger is all there is: a drag then turns it. */
    this.isTurning = false;
    this.held = new Set();
    this.listen();
  }

  // ---- What it shows ----

  resize() {
    const { clientWidth: width, clientHeight: height } = this.canvas;
    if (!width || !height || (width === this.width && height === this.height)) return false;
    const isFirst = !this.width;
    const dots = Math.min(2, window.devicePixelRatio || 1);
    this.canvas.width = Math.round(width * dots);
    this.canvas.height = Math.round(height * dots);
    this.pen.setTransform(dots, 0, 0, dots, 0, 0);
    const grown = isFirst ? 1 : Math.min(this.width, this.height) / Math.min(width, height);
    Object.assign(this, { width, height });
    this.unit = clamp(parseFloat(getComputedStyle(this.canvas).fontSize) / 17, 0.9, 2);
    this.font = getComputedStyle(this.canvas).fontFamily;
    this.scale *= grown;
    this.redraw();
    return true;
  }

  show(scene) {
    const key = keyOf(scene);
    this.scene = scene;
    if (key === this.key) return;
    this.key = key;
    this.redraw();
  }

  redraw() {
    if (this.isAsked) return;
    this.isAsked = true;
    requestAnimationFrame((at) => {
      this.isAsked = false;
      if (this.move) this.step(at);
      if (this.held.size) this.glide(at);
      if (this.width) this.draw();
    });
  }

  // ---- The camera ----

  /** How it stands when you didn't turn it. A wide and low screen looks more from the side, so that it fills up. */
  get view() {
    const part = clamp((1.15 * this.height) / this.width, 0, 0.99);
    return { yaw: YAW, pitch: clamp(Math.asin(part), 24 * RAD, 56 * RAD) };
  }

  /** The middle of the picture, a bit lower than half: the buttons are at the top. */
  get middle() {
    return { x: this.width / 2, y: this.height / 2 + 14 * this.unit };
  }

  get room() {
    return Math.max(80, Math.min(this.width, this.height) / 2 - 34 * this.unit);
  }

  /** Kilometres for one pixel, for a view that shows all of these places round `centre`. */
  fit(list, centre, turn = this) {
    let scale = 1;
    const [wide, high] = [this.width / 2 - 64 * this.unit, this.height / 2 - 62 * this.unit];
    for (const place of list) {
      const at = this.turn({ x: place.x - centre.x, y: place.y - centre.y, z: place.z - centre.z }, turn);
      const [x, y] = [Math.abs(at.x) + place.radius, Math.abs(at.y) + place.radius];
      scale = Math.max(scale, x / Math.max(60, wide), y / Math.max(60, high));
    }
    return scale;
  }

  systemScale() {
    const star = this.places.star(this.system);
    const list = this.places.all.filter(
      ({ system, kind, parent }) =>
        system === this.system && parent === star && (kind === 'planet' || (kind === 'city' || this.system === 'Nyx') && kind !== 'asteroid'),
    );
    return this.fit(list, star, this.view);
  }

  showSystem(system) {
    const isNew = system !== this.system;
    this.system = system;
    this.body = null;
    this.go({ centre: this.places.star(system), scale: this.systemScale(), ...this.view }, isNew);
  }

  /** How far the moons go, or 0. */
  spread(body) {
    return Math.max(0, ...body.children.filter(({ isBody }) => isBody).map((moon) => distance(moon, body)));
  }

  /** `isClose` shows the ground, and not the moons round it. `place` is then turned to the front. */
  showBody(body, { isClose = false, place = null } = {}) {
    const isNew = body.system !== this.system;
    this.system = body.system;
    this.body = body;
    const spread = isClose ? 0 : this.spread(body);
    const scale = spread ? spread / this.room : body.radius / (this.room * 0.82);
    let { view } = this;
    if (place) {
      const [x, y, z] = [place.x - body.x, place.y - body.y, place.z - body.z];
      view = { yaw: -Math.PI / 2 - Math.atan2(y, x), pitch: clamp(Math.atan2(z, Math.hypot(x, y)), 12 * RAD, 80 * RAD) };
    }
    this.go({ centre: body, scale, ...view }, isNew);
  }

  /** Shows a place with what is round it. */
  showPlace(place) {
    if (place.isGround) this.showBody(place.parent, { isClose: true, place });
    else if (place.isBody) this.showBody(place);
    else if (place.parent && place.parent.kind !== 'star') this.showBody(place.parent, { isClose: !this.spread(place.parent) });
    else this.showSystem(place.system);
  }

  showAll(list) {
    const isNew = list[0].system !== this.system;
    this.system = list[0].system;
    const middle = (axis) => {
      const all = list.map((place) => place[axis]);
      return (Math.min(...all) + Math.max(...all)) / 2;
    };
    const centre = { x: middle('x'), y: middle('y'), z: middle('z') };
    const around = list.map(({ parent }) => parent).find((parent) => parent && parent.kind !== 'star') ?? null;
    const isLocal = around && list.every((place) => place === around || place.parent === around);
    this.body = isLocal ? around : null;
    const least = isLocal ? around.radius / (this.room * 0.6) : this.systemScale() / 14;
    this.go({ centre, scale: Math.max(this.fit(list, centre, this.view), least), ...this.view }, isNew);
  }

  /** Moves there softly. A long way at one height goes up first and then down, so that you see where you go. */
  go(to, isJump) {
    const isStill = matchMedia('(prefers-reduced-motion: reduce)').matches;
    const from = { centre: { ...this.centre }, scale: this.scale, yaw: this.yaw, pitch: this.pitch };
    const turn = Math.atan2(Math.sin(to.yaw - from.yaw), Math.cos(to.yaw - from.yaw));
    const centre = { x: to.centre.x, y: to.centre.y, z: to.centre.z };
    const high = distance(from.centre, centre) / (Math.max(from.scale, to.scale) * Math.max(200, this.width));
    this.move = { from, to: { ...to, centre, yaw: from.yaw + turn }, high: Math.max(0, Math.log(high * 1.6)), start: null };
    this.isMoved = false;
    if (isJump || isStill || !this.width) this.finish();
    this.onView();
    this.redraw();
  }

  finish() {
    Object.assign(this, this.move.to);
    this.move = null;
  }

  step(at) {
    const { from, to, high } = this.move;
    this.move.start ??= at;
    const part = (at - this.move.start) / (MOVE_MS * (high ? 1.6 : 1));
    if (part >= 1) this.finish();
    else {
      const t = soft(part);
      this.scale = Math.exp(mix(Math.log(from.scale), Math.log(to.scale), t) + high * Math.sin(Math.PI * t));
      // Closer in, the same pixels are fewer kilometres. So the middle moves along with the zoom.
      const isZoom = !high && Math.abs(Math.log(from.scale / to.scale)) > 0.1;
      const way = isZoom ? 1 - (this.scale - to.scale) / (from.scale - to.scale) : soft(clamp((t - 0.2) / 0.6, 0, 1));
      for (const axis of ['x', 'y', 'z']) this.centre[axis] = mix(from.centre[axis], to.centre[axis], way);
      this.yaw = mix(from.yaw, to.yaw, t);
      this.pitch = mix(from.pitch, to.pitch, t);
    }
    if (this.move) this.redraw();
  }

  /** From here on the view is where you put it, until the map goes somewhere again. */
  byHand() {
    this.move = null;
    if (!this.isMoved) {
      this.isMoved = true;
      this.onView();
    }
    this.redraw();
  }

  /** Moves the picture by this many pixels, flat over the plane of the system. */
  pan(right, down) {
    const { yaw, pitch, scale, centre } = this;
    const [x, away] = [-right * scale, (down * scale) / Math.sin(pitch)];
    centre.x += x * Math.cos(yaw) + away * Math.sin(yaw);
    centre.y += away * Math.cos(yaw) - x * Math.sin(yaw);
    this.stayNear();
    this.byHand();
  }

  /** You can't get lost: the middle stays between the places that belong to what you look at. */
  stayNear() {
    const { centre, body } = this;
    const around = body ?? this.places.star(this.system);
    const far = body ? Math.max(this.spread(body), body.radius) * 1.3 : this.edge();
    const away = distance(centre, around);
    if (away <= far) return;
    for (const axis of ['x', 'y', 'z']) centre[axis] = mix(around[axis], centre[axis], far / away);
  }

  /** How far the furthest place of the system is from its star. */
  edge() {
    const star = this.places.star(this.system);
    return Math.max(...this.places.all.filter(({ system }) => system === this.system).map((place) => distance(place, star)));
  }

  turnBy(yaw, pitch) {
    this.yaw += yaw;
    this.pitch = clamp(this.pitch + pitch, 8 * RAD, 88 * RAD);
    this.byHand();
  }

  /** Goes on for as long as you hold a key. */
  glide(at) {
    const ms = Math.min(50, at - (this.glided ?? at));
    this.glided = at;
    let [right, down] = [0, 0];
    for (const code of this.held) {
      right += KEYS[code][0];
      down += KEYS[code][1];
    }
    if (this.isShift) this.turnBy(-right * ms * 0.0016, -down * ms * 0.0012);
    else this.pan(-right * ms * 0.55 * this.unit, -down * ms * 0.55 * this.unit);
  }

  zoom(factor, near = null) {
    this.move = null;
    const whole = this.systemScale();
    const least = this.body ? this.body.radius / (this.room * 2.2) : whole / 60;
    const next = clamp(this.scale * factor, least, whole * 1.4);
    if (factor > 1 && this.body) {
      const up = this.body.parent;
      if (next > (this.spread(this.body) || this.body.radius * 8) / (this.room * 0.35)) {
        if (up.kind === 'star') this.showSystem(this.system);
        else this.showBody(up);
        return;
      }
    }
    if (factor < 1) {
      // Zooming in on a planet or a moon opens it.
      const found = near && this.near(near.x, near.y, 45 * this.unit, ({ isBody, kind }) => isBody && kind !== 'star');
      if (found && found !== this.body && (!this.body || found.parent === this.body)) {
        this.showBody(found);
        return;
      }
    }
    // What is under the pointer stays there.
    const { x, y } = this.middle;
    const part = near ? 1 - this.scale / next : 0;
    this.scale = next;
    if (part) this.pan((near.x - x) * part, (near.y - y) * part);
    else this.byHand();
    this.onView();
  }

  /** From the game's axes to the screen: right, down, and `depth` towards you. */
  turn({ x, y, z }, { yaw, pitch } = this) {
    const [right, away] = [x * Math.cos(yaw) - y * Math.sin(yaw), x * Math.sin(yaw) + y * Math.cos(yaw)];
    return {
      x: right,
      y: -(away * Math.sin(pitch) + z * Math.cos(pitch)),
      depth: z * Math.sin(pitch) - away * Math.cos(pitch),
    };
  }

  point(place) {
    const { centre, scale } = this;
    const at = this.turn({ x: place.x - centre.x, y: place.y - centre.y, z: place.z - centre.z });
    const { x, y } = this.middle;
    return { x: x + at.x / scale, y: y + at.y / scale, depth: at.depth };
  }

  // ---- Where each place is drawn ----

  /** From 0 to 1: how far a planet with its moons, or the ground of a body without, has opened up. */
  opened(body) {
    const spread = this.spread(body);
    const [size, from] = spread ? [spread / this.scale, 60] : [body.radius / this.scale, 40];
    return clamp((size / this.unit - from) / 40, 0, 1);
  }

  spot(place) {
    if (this.spots.has(place)) return this.spots.get(place);
    const { unit, scale } = this;
    const { parent } = place;
    const at = { place, ...this.point(place), radius: 0, seen: 1 };
    this.spots.set(place, at);
    const isRound = parent && parent.kind !== 'star';
    if (place.isBody) {
      const least = place.kind === 'star' ? 18 : isRound ? 11 : 15 + 23 * this.opened(place);
      at.radius = Math.max(place.radius / scale, least * unit);
    }
    if (!isRound) {
      if (!place.isBody) this.pushOut(at);
      if (place.kind === 'gateway') this.pullIn(at);
      return at;
    }
    const middle = this.spot(parent);
    const away = distance(place, parent);
    const times = away / parent.radius;
    if (!place.isBody && times < 4) {
      // On the ball that is drawn, or just above it.
      const to = this.turn({ x: (place.x - parent.x) / away, y: (place.y - parent.y) / away, z: (place.z - parent.z) / away });
      const out = place.isGround ? 1 : Math.max(times, 1.22);
      at.x = middle.x + to.x * middle.radius * out;
      at.y = middle.y + to.y * middle.radius * out;
      at.isBehind = to.depth < 0 && Math.hypot(to.x, to.y) * out < 1;
    }
    at.seen = middle.seen * this.opened(parent);
    if (place.isGround && place.kind !== 'city') at.seen *= clamp((parent.radius / scale / unit - 60) / 25, 0, 1);
    return at;
  }

  /** A station beside a planet would be under it in the big picture. */
  pushOut(at) {
    for (const body of this.places.star(this.system).children) {
      if (body.kind !== 'planet') continue;
      const middle = this.spot(body);
      const [x, y] = [at.x - middle.x, at.y - middle.y];
      const [now, least] = [Math.hypot(x, y), middle.radius + 9 * this.unit];
      if (now >= least) continue;
      at.x = middle.x + (now ? x / now : 1) * least;
      at.y = middle.y + (now ? y / now : 0) * least;
    }
  }

  /**
   * The jump points are far out. In the picture of the whole system they stand at its edge, in their own direction from the
   * star. Closer in they are where they really are.
   */
  pullIn(at) {
    const whole = this.systemScale();
    const part = this.body ? 0 : clamp((this.scale / whole - 0.5) / 0.25, 0, 1);
    if (!part) return;
    const star = this.point(this.places.star(this.system));
    const { x, y } = this.middle;
    const [wide, high] = [x - 62 * this.unit, y - 78 * this.unit];
    const over = (Math.max(Math.abs(at.x - star.x) / wide, Math.abs(at.y - star.y) / high) * this.scale) / whole;
    if (over <= 1) return;
    const less = mix(1, over, part);
    at.x = star.x + (at.x - star.x) / less;
    at.y = star.y + (at.y - star.y) / less;
  }

  /** Where to draw something that is at a place: on it, or on the planet that it is folded into. */
  mark(place) {
    let each = place;
    while (this.spot(each).seen < 0.5 && each.parent && each.parent.kind !== 'star') each = each.parent;
    return this.spot(each);
  }

  // ---- Drawing ----

  draw() {
    const { pen, width, height } = this;
    this.spots = new Map();
    this.boxes = [...(this.scene.covers ?? [])];
    this.drawn = [];
    pen.clearRect(0, 0, width, height);
    this.drawStars();
    const { ways, shown, ship, dangers, mates } = this.scene;
    const here = this.places.all.filter(({ system }) => system === this.system);
    const used = new Set([shown, ...ways.flatMap(({ way }) => way.jumps.flatMap(({ from, to }) => [from, to]))]);
    const star = this.places.star(this.system);
    const isSeen = (place) => {
      const { seen, isBehind } = this.spot(place);
      if (place.kind === 'relay' && !used.has(place)) return false;
      return seen > 0.05 && (!isBehind || used.has(place));
    };
    const seen = here.filter(isSeen);
    const bodies = seen.filter(({ isBody }) => isBody).sort((a, b) => this.spot(a).depth - this.spot(b).depth);

    this.drawOrbits(bodies, star);
    this.drawBelts(bodies);
    for (const danger of dangers) if (danger.place?.system === this.system) this.drawDanger(danger);
    for (const each of ways) if (!each.isMain) this.drawWay(each);
    for (const each of ways) if (each.isMain) this.drawWay(each);
    for (const body of bodies) this.drawBody(body);
    for (const place of seen) if (!place.isBody) this.drawDot(place, used.has(place));
    for (const each of ways) if (each.isMain) this.drawStops(each);
    const crowds = this.drawMates(mates);
    if (ship) this.drawShip(ship);

    // From far away only the big places have their names, or there would be nothing but names.
    const isFar = !this.body && this.scale > this.systemScale() * 0.4;
    const isSmall = ({ kind }) => isFar && this.system !== 'Nyx' && (kind === 'station' || kind === 'asteroid');
    const rank = (place) => (place === shown ? 0 : used.has(place) ? 1 : RANK[place.kind]);
    const isTold = (danger) => danger.place?.system === this.system;
    for (const danger of dangers.filter(isTold)) this.write(this.mark(danger.place), danger.what, { colour: COLOURS.bad, isBold: true });
    // Org mates come after the planets, cities and what you look at, and before the rest.
    let isWritten = false;
    const tellMates = () => {
      if (!isWritten) for (const crowd of crowds) this.writeMates(crowd);
      isWritten = true;
    };
    for (const place of seen.sort((a, b) => rank(a) - rank(b))) {
      if (rank(place) > RANK.city) tellMates();
      const isMain = place === shown || used.has(place);
      const isWithMates = crowds.some(({ on }) => on === place);
      if (place.kind === 'star' || (isSmall(place) && !isMain && !isWithMates)) continue;
      if (place.kind === 'outpost' && !isMain && place.parent.radius / this.scale < 150 * this.unit) continue;
      const at = this.spot(place);
      const colour = isMain || place.isBody || place.kind === 'city' ? COLOURS.text : COLOURS.muted;
      this.write(at, shortName(place), { colour, isBold: isMain || place.kind === 'planet', alpha: at.seen, isMust: place === shown });
    }
    tellMates();
  }

  /** A few faint stars behind it all. They stay where they are. */
  drawStars() {
    const { pen, width, height } = this;
    const roll = dice(this.system);
    pen.fillStyle = '#ffffff';
    for (let i = 0; i < 150; i++) {
      pen.globalAlpha = 0.05 + roll() * 0.22;
      pen.fillRect(roll() * width, roll() * height, 1.3, 1.3);
    }
    pen.globalAlpha = 1;
  }

  /** A circle round `middle`, flat in the plane of the system, seen from the side. */
  ring(middle, size, height = 0) {
    const at = this.spot(middle);
    this.pen.beginPath();
    this.pen.ellipse(at.x, at.y - height * Math.cos(this.pitch), size, size * Math.sin(this.pitch), 0, 0, 2 * Math.PI);
  }

  drawOrbits(bodies, star) {
    const { pen } = this;
    pen.strokeStyle = COLOURS.line;
    pen.lineWidth = 1.2;
    for (const body of bodies) {
      const middle = body.parent;
      if (!middle) continue;
      const size = Math.hypot(body.x - middle.x, body.y - middle.y) / this.scale;
      if (size > 30000) continue;
      pen.globalAlpha = middle === star ? 1 : this.spot(body).seen;
      this.ring(middle, size, (body.z - middle.z) / this.scale);
      pen.stroke();
    }
    pen.globalAlpha = 1;
  }

  /** The asteroid belts: dust on a flat ring. */
  drawBelts(bodies) {
    const { pen, scale, unit } = this;
    for (const body of bodies) {
      const [inner, outer] = body.ring;
      if (!outer || outer / scale < 40 || inner / scale > 6000) continue;
      const at = this.spot(body);
      const roll = dice(`${body.name} belt`);
      const grown = body.kind === 'star' ? 1 : (at.radius * scale) / body.radius;
      pen.fillStyle = COLOURS.muted;
      for (let i = 0; i < 700; i++) {
        const round = roll() * 2 * Math.PI;
        const out = (mix(inner, outer, roll()) * grown) / scale;
        const dust = this.turn({ x: Math.cos(round) * out, y: Math.sin(round) * out, z: 0 });
        pen.globalAlpha = 0.12 + roll() * 0.25;
        pen.fillRect(at.x + dust.x, at.y + dust.y, 1.4 * unit, 1.4 * unit);
      }
    }
    pen.globalAlpha = 1;
  }

  drawBody(body) {
    const { pen } = this;
    const at = this.spot(body);
    this.drawn.push(at);
    pen.globalAlpha = at.seen;
    if (body.kind === 'star') {
      drawStar(pen, at, body);
      return;
    }
    const to = this.turn({ x: -body.x, y: -body.y, z: -body.z });
    const size = Math.hypot(to.x, to.y, to.depth) || 1;
    drawBall(pen, at, body, (direction) => this.turn(direction), { x: to.x / size, y: to.y / size });
    pen.globalAlpha = 1;
    if (body === this.scene.shown) this.halo(at, COLOURS.text);
  }

  halo(at, colour) {
    const { pen, unit } = this;
    pen.strokeStyle = colour;
    pen.lineWidth = 2 * unit;
    pen.beginPath();
    pen.arc(at.x, at.y, at.radius + 5 * unit, 0, 2 * Math.PI);
    pen.stroke();
  }

  drawDot(place, isUsed) {
    const { pen, unit } = this;
    const at = this.spot(place);
    const isTiny = place.kind === 'asteroid' || place.kind === 'outpost' || (!this.body && place.kind === 'station');
    at.radius = (isUsed ? 5 : isTiny ? 2.6 : 3.8) * unit;
    this.drawn.push(at);
    pen.globalAlpha = at.seen * (at.isBehind ? 0.45 : 1);
    pen.fillStyle = COLOURS.back;
    circle(pen, at.x, at.y, at.radius + 2 * unit);
    pen.fillStyle = isUsed || place.kind === 'city' ? COLOURS.text : COLOURS.muted;
    if (place.kind === 'gateway') {
      pen.strokeStyle = pen.fillStyle;
      pen.lineWidth = 2.2 * unit;
      pen.beginPath();
      pen.arc(at.x, at.y, 5.5 * unit, 0, 2 * Math.PI);
      pen.stroke();
      at.radius = 7 * unit;
    } else if (place.kind === 'station' || place.kind === 'relay') {
      const size = at.radius * 1.75;
      pen.fillRect(at.x - size / 2, at.y - size / 2, size, size);
    } else circle(pen, at.x, at.y, at.radius);
    pen.globalAlpha = 1;
    if (place === this.scene.shown) this.halo(at, COLOURS.text);
  }

  drawDanger({ place }) {
    const { pen, unit } = this;
    const at = this.mark(place);
    const size = at.radius + 20 * unit;
    const red = pen.createRadialGradient(at.x, at.y, at.radius * 0.5, at.x, at.y, size);
    red.addColorStop(0, '#ff7a6b66');
    red.addColorStop(1, '#ff7a6b14');
    pen.fillStyle = red;
    circle(pen, at.x, at.y, size);
    pen.strokeStyle = COLOURS.bad;
    pen.lineWidth = 1.6 * unit;
    pen.setLineDash([5 * unit, 4 * unit]);
    pen.beginPath();
    pen.arc(at.x, at.y, size, 0, 2 * Math.PI);
    pen.stroke();
    pen.setLineDash([]);
  }

  /** `now` is the number of the jump that comes next, for a way that you started. */
  drawWay({ way, isMain, now = 0 }) {
    const { pen, unit } = this;
    pen.lineCap = 'round';
    way.jumps.forEach((jump, i) => {
      if (jump.isTunnel || jump.from.system !== this.system) return;
      const [a, b] = [this.mark(jump.from), this.mark(jump.to)];
      if (Math.hypot(a.x - b.x, a.y - b.y) < 2) return;
      const isPast = i < now;
      pen.beginPath();
      pen.moveTo(a.x, a.y);
      pen.lineTo(b.x, b.y);
      if (isMain) {
        pen.strokeStyle = COLOURS.back;
        pen.lineWidth = 8 * unit;
        pen.stroke();
      }
      pen.globalAlpha = isPast ? 0.35 : isMain ? 1 : 0.75;
      pen.strokeStyle = isMain ? COLOURS.gold : COLOURS.calm;
      pen.lineWidth = (isMain ? 3.6 : 1.8) * unit;
      if (!isMain) pen.setLineDash([2 * unit, 6 * unit]);
      pen.stroke();
      pen.setLineDash([]);
      pen.globalAlpha = 1;
    });
  }

  /** A gold ring round each stop. The next one stands out. */
  drawStops({ way: { jumps }, now = 0 }) {
    const marks = new Map();
    jumps.forEach(({ to }, i) => {
      if (to.system !== this.system || i < now) return;
      const at = this.mark(to);
      if (!marks.has(at)) marks.set(at, i === now);
    });
    for (const [at, isNext] of marks) this.halo(at, isNext ? COLOURS.gold : '#e6b65599');
  }

  /**
   * Org mates: a blue badge beside their place, with how many they are, and a blue arrow for who jumps. Places that are
   * folded into a planet count for that planet, and badges that would touch become one. Gives what to write beside each.
   */
  drawMates(mates) {
    const { pen, unit } = this;
    const crowds = [];
    for (const { name, place, from, to, part } of mates) {
      let at = null;
      if (from && from.system === this.system) {
        const [a, b] = [this.mark(from), this.mark(to)];
        at = { x: mix(a.x, b.x, part), y: mix(a.y, b.y, part), on: null, heading: Math.atan2(b.x - a.x, a.y - b.y) };
      } else if (place?.system === this.system) {
        const spot = this.mark(place);
        // On the right, or on the left when there is no room for the names.
        const side = spot.x > this.width - 110 * unit ? -1 : 1;
        at = { x: spot.x + side * (spot.radius + 10 * unit), y: spot.y, on: spot.place, heading: null };
      }
      if (!at) continue;
      const near = crowds.find((o) => (o.heading === null) === (at.heading === null) && Math.hypot(o.x - at.x, o.y - at.y) < 19 * unit);
      if (near) near.names.push(name);
      else crowds.push({ ...at, radius: 9 * unit, names: [name] });
    }
    for (const crowd of crowds) {
      const { x, y, radius, heading, names } = crowd;
      pen.fillStyle = COLOURS.back;
      if (heading === null) {
        circle(pen, x, y, radius + 2 * unit);
        pen.fillStyle = COLOURS.mate;
        circle(pen, x, y, radius);
        pen.fillStyle = COLOURS.onMate;
        if (names.length > 1) {
          pen.font = `700 ${(names.length > 9 ? 11 : 13) * unit}px ${this.font}`;
          pen.textAlign = 'center';
          pen.textBaseline = 'middle';
          pen.fillText(names.length, x, y + unit * 0.5);
        } else {
          circle(pen, x, y - 2.8 * unit, 2.7 * unit);
          pen.beginPath();
          pen.arc(x, y + 5.4 * unit, 4.6 * unit, Math.PI, 0);
          pen.fill();
        }
        // A tap on the badge is a tap on the place.
        this.drawn.push({ x, y, radius, place: crowd.on });
      } else this.arrow(crowd, 9 * unit, COLOURS.mate);
      this.boxes.push({ x: x - radius, y: y - radius, wide: radius * 2, high: radius * 2 });
    }
    return crowds;
  }

  /** The names, or only how many when there is no room or there are more than three. The badge stays in any case. */
  writeMates({ names, ...at }) {
    const look = { colour: COLOURS.mate, isBold: true, isUp: true };
    const many = `${names.length} org mates`;
    if (names.length > 3) this.write(at, many, look);
    else if (!this.write(at, names.join(', '), look) && names.length > 1) this.write(at, many, look);
  }

  /** A ship seen from above, that points to where it goes. */
  arrow({ x, y, heading }, size, colour) {
    const { pen, unit } = this;
    pen.save();
    pen.translate(x, y);
    pen.rotate(heading);
    pen.beginPath();
    pen.moveTo(0, -size);
    pen.lineTo(size * 0.78, size * 0.85);
    pen.lineTo(0, size * 0.45);
    pen.lineTo(-size * 0.78, size * 0.85);
    pen.closePath();
    pen.lineJoin = 'round';
    pen.strokeStyle = COLOURS.back;
    pen.lineWidth = 5 * unit;
    pen.stroke();
    pen.fillStyle = colour;
    pen.fill();
    pen.restore();
  }

  /** `ship` is { place } or { from, to, part }, with part from 0 to 1 while you jump. */
  drawShip({ place, from, to, part }) {
    const { pen, unit } = this;
    let at = null;
    let heading = 0;
    if (from && to && from.system === this.system && to.system === this.system) {
      const [a, b] = [this.mark(from), this.mark(to)];
      at = { x: mix(a.x, b.x, part), y: mix(a.y, b.y, part), radius: 0 };
      heading = Math.atan2(b.x - a.x, a.y - b.y);
    } else if ((place ?? from)?.system === this.system) {
      const on = this.mark(place ?? from);
      at = { x: on.x, y: on.y - on.radius - 15 * unit, radius: 0 };
    }
    if (!at) return;
    const size = 11 * unit;
    pen.fillStyle = '#e6b65533';
    circle(pen, at.x, at.y, size * 1.45);
    this.arrow({ ...at, heading }, size, COLOURS.gold);
    this.boxes.push({ x: at.x - size, y: at.y - size, wide: size * 2, high: size * 2 });
    this.write({ ...at, radius: size }, 'You', { colour: COLOURS.gold, isBold: true, isMust: true, isUp: true });
  }

  /** Writes a name where there is room: under it, beside it or over it. Without room it stays off, unless it `isMust`. Says whether it is there. */
  write(at, text, { colour, isBold = false, alpha = 1, isMust = false, isUp = false }) {
    if (alpha < 0.4 || at.x < 0 || at.y < 0 || at.x > this.width || at.y > this.height) return false;
    const { pen, unit } = this;
    const size = 15 * unit;
    pen.font = `${isBold ? 700 : 500} ${size}px ${this.font}`;
    const wide = pen.measureText(text).width;
    const [gap, high] = [at.radius + 6 * unit, size * 1.15];
    const spots = [
      { x: at.x - wide / 2, y: at.y + gap },
      { x: at.x + gap, y: at.y - high / 2 },
      { x: at.x - gap - wide, y: at.y - high / 2 },
      { x: at.x - wide / 2, y: at.y - gap - high },
      { x: at.x - wide / 2, y: at.y + gap + high },
    ];
    if (isUp) spots.unshift(spots[1], spots[2]);
    const isFree = (box) =>
      box.x > 2 && box.y > 2 && box.x + wide < this.width - 2 && box.y + high < this.height - 2 &&
      this.boxes.every((o) => box.x > o.x + o.wide || o.x > box.x + wide || box.y > o.y + o.high || o.y > box.y + high) &&
      !this.isOnBall(box, wide, high, at);
    const found = spots.find(isFree) ?? (isMust ? spots[0] : null);
    if (!found) return false;
    this.boxes.push({ ...found, wide, high });
    pen.globalAlpha = alpha;
    pen.textAlign = 'left';
    pen.textBaseline = 'top';
    pen.lineJoin = 'round';
    pen.lineWidth = 4 * unit;
    pen.strokeStyle = '#111316d9';
    pen.strokeText(text, found.x, found.y);
    pen.fillStyle = colour;
    pen.fillText(text, found.x, found.y);
    pen.globalAlpha = 1;
    return true;
  }

  /** Names stay off the small planets and moons, but may stand on a big one. */
  isOnBall(box, wide, high, own) {
    return this.drawn.some(({ x, y, radius, place }) => {
      if (place === own.place || radius < 5 * this.unit || radius > 60 * this.unit) return false;
      const [dx, dy] = [x - clamp(x, box.x, box.x + wide), y - clamp(y, box.y, box.y + high)];
      return Math.hypot(dx, dy) < radius;
    });
  }

  // ---- Touch and mouse ----

  near(x, y, reach, isWanted = () => true) {
    let best = null;
    for (const at of this.drawn) {
      if (at.isBehind || !isWanted(at.place)) continue;
      // The star is only in the middle, there is nothing to go to.
      if (at.place.kind === 'star') continue;
      const off = Math.max(0, Math.hypot(at.x - x, at.y - y) - at.radius) - (at.place.isBody ? 0 : 3);
      if (off < reach && (!best || off < best.off)) best = { off, place: at.place };
    }
    return best?.place ?? null;
  }

  listen() {
    const { canvas } = this;
    const fingers = new Map();
    let moved = 0;
    /** Where one finger was when the picture last followed it. */
    let last = null;
    let isTurn = false;
    let apart = 0;
    let hand = null;
    const at = (event) => {
      const box = canvas.getBoundingClientRect();
      return { x: event.clientX - box.left, y: event.clientY - box.top };
    };
    /** Two fingers: the middle between them, how far apart they are, and the angle. */
    const both = () => {
      const [a, b] = [...fingers.values()];
      return { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2, apart: Math.hypot(a.x - b.x, a.y - b.y), angle: Math.atan2(b.y - a.y, b.x - a.x) };
    };
    canvas.onpointerdown = (event) => {
      canvas.setPointerCapture?.(event.pointerId);
      fingers.set(event.pointerId, at(event));
      if (fingers.size === 1) {
        moved = 0;
        last = at(event);
        isTurn = this.isTurning || event.button === 2 || event.shiftKey;
      } else {
        // Not a tap any more, whatever comes next.
        moved = Infinity;
        hand = both();
        ({ apart } = hand);
      }
    };
    canvas.onpointermove = (event) => {
      const before = fingers.get(event.pointerId);
      const now = at(event);
      if (!before) {
        canvas.style.cursor = this.near(now.x, now.y, 12 * this.unit) ? 'pointer' : 'grab';
        return;
      }
      fingers.set(event.pointerId, now);
      moved += Math.hypot(now.x - before.x, now.y - before.y);
      if (fingers.size > 1) {
        const next = both();
        const twist = Math.atan2(Math.sin(next.angle - hand.angle), Math.cos(next.angle - hand.angle));
        this.turnBy((next.x - hand.x) * TURN.yaw - twist, (next.y - hand.y) * TURN.pitch);
        hand = next;
        if (Math.abs(Math.log(next.apart / apart)) > 0.04) {
          this.zoom(apart / next.apart, next);
          ({ apart } = next);
        }
        return;
      }
      if (moved < 7 * this.unit) return;
      canvas.style.cursor = 'grabbing';
      const [right, down] = [now.x - last.x, now.y - last.y];
      last = now;
      if (isTurn) this.turnBy(right * TURN.yaw, down * TURN.pitch);
      else this.pan(right, down);
    };
    canvas.onpointerup = (event) => {
      const place = fingers.get(event.pointerId);
      const isTap = place && fingers.size === 1 && moved < 7 * this.unit && event.button !== 2;
      fingers.delete(event.pointerId);
      // The finger that stays goes on from where it is.
      [last] = fingers.values();
      canvas.style.cursor = 'grab';
      if (isTap) this.onPick(this.near(place.x, place.y, 24 * this.unit));
    };
    canvas.onpointercancel = (event) => fingers.delete(event.pointerId);
    canvas.oncontextmenu = (event) => event.preventDefault();
    canvas.addEventListener(
      'wheel',
      (event) => {
        event.preventDefault();
        this.zoom(Math.exp(clamp(event.deltaY, -240, 240) * 0.0016), at(event));
      },
      { passive: false },
    );
    this.listenToKeys();
  }

  listenToKeys() {
    const { canvas, held } = this;
    const letGo = () => {
      held.clear();
      this.glided = undefined;
    };
    canvas.tabIndex = 0;
    canvas.onkeydown = (event) => {
      if (event.ctrlKey || event.metaKey || event.altKey) return;
      this.isShift = event.shiftKey;
      if (KEYS[event.code]) {
        held.add(event.code);
        this.redraw();
      } else if (event.key === '+' || event.key === '=') this.zoom(0.7);
      else if (event.key === '-') this.zoom(1.4);
      else if (event.key === '0' || event.key === 'Home') this.onReset();
      else return;
      event.preventDefault();
    };
    canvas.onkeyup = (event) => {
      this.isShift = event.shiftKey;
      held.delete(event.code);
      if (!held.size) letGo();
    };
    canvas.onblur = letGo;
  }
}

export const tintOf = (place) => lookOf(place.isBody ? place : (place.parent ?? place)).colour;
