// The star map: a picture, and one panel that asks one thing at a time. Where to? Which way? What is the next jump?
// It is the same on cml.tools and on the app's own Edge screen. Each of them gives `starMap` a `source`.
import { draw, h } from '../dom.js';
import { Guide, Track } from './guide.js';
import { matesOn } from './mates.js';
import { keep, kept } from './kept.js';
import { button, icon, screens } from './panel.js';
import { Places, SYSTEMS, stopFor } from './places.js';
import { KINDS, Planner, isSame } from './routes.js';
import { Sky } from './sky.js';
import { driveFrom, stockDrive, unpackDrives } from './travel.js';

const DATA = Promise.all(
  ['places.json', 'drives.json'].map(async (name) => (await fetch(new URL(name, import.meta.url))).json()),
);

/** Used for the times until your ship is known. Most ships of one seat have a drive like it. */
const USUAL = 'Voyage';

const HINT = {
  mouse: 'Drag to move, scroll to zoom, right-drag to turn',
  touch: 'Drag to move, two fingers to turn',
};

/**
 * Draws the map into `node`. `source()` gives what is known now:
 * - `you`: `path` (the game's names for where you are, from the system down), `ship`, `shipClass`, `isLanded`, `quantum`
 *   (OFF, IDLE, ALIGNING, TRAVELING or COOLDOWN), `to`, `left` in metres and `eta` in seconds. Or null;
 * - `note`: why there is no `you`;
 * - `dangers`: `what`, `place`, `ago` and `isMaybe` (it can be on another game server). Left out where nobody reports any;
 * - `people`: `name`, `path` and in a jump `jump` of members who share where they are, see mates.js. Left out for who may
 *   not see any;
 * - `keys`: buttons that press something in the game, or nothing.
 * Call `update` when any of it changed, and `stop` when the map goes.
 */
export function starMap(node, source) {
  let view = null;
  const early = { isStopped: false };
  draw(node, h('p', { class: 'map-wait' }, 'Loading the map…'));
  DATA.then(([places, drives]) => {
    if (!early.isStopped) view = new View(node, source, new Places(places), unpackDrives(drives));
  }).catch(() => draw(node, h('p', { class: 'map-wait' }, 'The map didn’t load. Open this page again.')));
  return {
    update: () => view?.update(),
    stop: () => {
      early.isStopped = true;
      view?.stop();
    },
  };
}

class View {
  constructor(node, source, places, drives) {
    Object.assign(this, { node, source, places, drives });
    this.track = new Track(places);
    this.now = {};
    /** The screens you came by. The last one is open: { name, place, ... }. */
    this.screens = [{ name: 'home' }];
    this.kind = 'fastest';
    this.text = '';
    this.ways = null;
    this.canvas = document.createElement('canvas');
    this.canvas.className = 'map-canvas';
    this.canvas.setAttribute('role', 'img');
    this.canvas.setAttribute('aria-label', 'Star map. Everything on it is also in the list. Arrow keys move it, plus and minus zoom.');
    this.sky = new Sky(this.canvas, places, {
      onPick: (place) => this.pick(place),
      onView: () => this.seeMoved(),
      onReset: () => this.look(),
    });
    this.take();
    this.guide = this.restore();
    if (this.guide) this.screens.push({ name: 'guide' });
    draw(node);
    this.redraw();
    this.watch = new ResizeObserver(() => this.fit());
    this.watch.observe(node);
    this.watch.observe(this.canvas);
    this.isTouch = matchMedia('(pointer: coarse)').matches;
    // Clocks go on without news.
    this.clock = setInterval(() => !document.hidden && this.update(), 1000);
  }

  stop() {
    clearInterval(this.clock);
    this.watch.disconnect();
  }

  get screen() {
    return this.screens.at(-1);
  }

  fit() {
    const { clientWidth: width, clientHeight: height } = this.node;
    if (!width) return;
    const size = parseFloat(getComputedStyle(this.node).fontSize);
    this.node.dataset.shape = width > size * 44 && width > height * 0.9 ? 'wide' : 'tall';
    this.node.dataset.low = String(height < size * 29);
    // The picture gets its size once the panel has its own.
    requestAnimationFrame(() => {
      if (this.sky.resize()) this.look();
    });
  }

  // ---- What is known ----

  update() {
    const { system } = this.track;
    this.take();
    this.goOn();
    if (this.track.system !== system && this.screen.name === 'home') this.look();
    this.redraw();
  }

  take() {
    const at = Date.now();
    this.now = this.source();
    const { you } = this.now;
    this.track.take(you, at);
    if (you?.shipClass) this.shipClass = you.shipClass;
    const stock = stockDrive(this.drives, this.shipClass);
    if (stock && this.track.jump) {
      const seen = driveFrom(this.track.readings, this.drives, stock.size);
      if (seen && kept.drives[this.shipClass] !== seen.name) {
        keep({ drives: { ...kept.drives, [this.shipClass]: seen.name }, seen: { ...kept.seen, [this.shipClass]: seen.name } });
        this.ways = null;
      }
    }
    this.dangers = (this.now.dangers ?? []).map((danger) => ({
      ...danger,
      place: this.places.anywhere(danger.place, this.track.system),
      said: danger.place,
    }));
    this.mates = this.now.people && matesOn(this.places, this.now.people);
  }

  get drive() {
    const own = kept.drives[this.shipClass] ?? kept.drives.other;
    const named = this.drives.drives.find((drive) => drive.name === own);
    return named ?? stockDrive(this.drives, this.shipClass) ?? this.drives.drives.find(({ name }) => name === USUAL);
  }

  /** Where a way starts: where you are, or what you picked. */
  get start() {
    const { screen, track } = this;
    if (screen.start) return screen.start;
    return track.jump?.to ?? track.place ?? this.places.all[kept.start] ?? null;
  }

  onMap(dangers = this.dangers) {
    return dangers.filter(({ place }) => place);
  }

  /** The three ways to a place. They are worked out again when where you are, your drive or the dangers change. */
  waysTo(to) {
    const from = this.start;
    if (!from || stopFor(from) === to || from === to) return null;
    const dangers = this.onMap();
    const key = [from.id, to.id, this.drive.name, ...dangers.map(({ place, what }) => place.id + what)].join();
    if (this.ways?.key !== key) {
      const planner = new Planner(this.places, this.drive);
      this.ways = { key, list: KINDS.map((kind) => planner.way(kind, from, to, dangers)) };
      if (!this.ways.list[KINDS.indexOf(this.kind)]) this.kind = 'fastest';
    }
    return this.ways.list;
  }

  way(to = this.screen.place) {
    const list = this.waysTo(to);
    if (!list) return null;
    // Without a danger the third way isn't there to pick.
    const kind = this.kind === 'clear' && !this.onMap().length ? 'fastest' : this.kind;
    return list[KINDS.indexOf(kind)] ?? list[0];
  }

  choose(kind) {
    this.kind = kind;
    this.redraw();
    this.look();
  }

  // ---- The way that you started ----

  begin(way) {
    this.guide = new Guide(way, Date.now());
    this.save();
    this.screens = [{ name: 'home' }, { name: 'guide' }];
    this.redraw();
    this.look();
  }

  save() {
    const { guide } = this;
    if (!guide) keep({ guide: null });
    else {
      const { way, at, now } = guide;
      keep({ guide: { from: way.from.id, to: way.to.id, kind: way.kind, stops: way.jumps.map(({ to }) => to.id), at, now } });
    }
  }

  /** The same way again after the page was closed. One from before today is over. */
  restore() {
    const { guide } = kept;
    if (!guide || Date.now() - guide.at > 6 * 3600000) return null;
    const [from, to] = [this.places.all[guide.from], this.places.all[guide.to]];
    if (!from || !to) return null;
    const way = new Planner(this.places, this.drive).way(guide.kind, from, to, this.onMap());
    const isKept = way?.jumps.map((jump) => jump.to.id).join() === guide.stops.join();
    return isKept ? new Guide(way, guide.at, guide.now) : null;
  }

  goOn() {
    if (!this.guide) return;
    const news = this.guide.follow(this.track, Date.now());
    if (news === 'next') {
      this.save();
      this.look();
    } else if (news === 'lost') {
      const { kind, to } = this.guide.way;
      const from = this.track.place;
      const planner = new Planner(this.places, this.drive);
      const way = planner.way(kind, from, to, this.onMap()) ?? planner.way('fastest', from, to, this.onMap());
      if (!way) return;
      this.guide = new Guide(way, Date.now());
      this.isNew = Date.now();
      this.save();
      this.look();
    }
  }

  /** For when the map can't see that you arrived. */
  skip() {
    this.guide.now++;
    this.guide.at = Date.now();
    this.save();
    this.redraw();
    this.look();
  }

  end() {
    this.guide = null;
    this.save();
    this.screens = [{ name: 'home' }];
    this.redraw();
    this.look();
  }

  // ---- Going from screen to screen ----

  open(screen) {
    this.text = '';
    this.screens.push(screen);
    this.redraw();
    this.look();
    this.node.querySelector('.map-panel')?.scrollTo(0, 0);
  }

  back() {
    this.text = '';
    if (this.screens.length > 1) this.screens.pop();
    this.redraw();
    this.look();
  }

  /** A tap on the picture. */
  pick(place) {
    if (!place || this.screen.name === 'guide') return;
    if (this.screen.name === 'start') this.setStart(place);
    else this.openPlace(place);
  }

  openPlace(place) {
    if (this.screen.place === place && this.screen.name === 'place') return;
    // One place at a time: the way back goes to the start, and not through every tap.
    this.screens = this.screens.filter(({ name }) => name === 'home');
    this.open({ name: 'place', place });
  }

  /** Shows org mates: at their place, on their way, or only the system when the game says no more. */
  showMates({ place, from, to, system }) {
    if (place) this.openPlace(place);
    else if (from) this.sky.showAll([from, to]);
    else if (to) this.sky.showPlace(to);
    else if (system) this.sky.showSystem(system);
  }

  goTo(place) {
    keep({ last: [place.id, ...kept.last.filter((id) => id !== place.id)].slice(0, 5) });
    this.kind = 'fastest';
    this.open({ name: 'ways', place });
  }

  setStart(place) {
    this.screens.pop();
    this.screen.start = place;
    keep({ start: place.id });
    this.redraw();
    this.look();
  }

  /** Turns the picture to what the open screen is about. */
  look() {
    const { screen, sky, track, guide } = this;
    if (!sky.width) return;
    if (screen.name === 'guide' && guide?.jump) this.frame([guide.jump]);
    else if (screen.name === 'guide') sky.showPlace(guide.way.to);
    else if (screen.name === 'ways') {
      const way = this.way();
      if (way?.jumps.length) this.frame(way.jumps);
      else sky.showPlace(screen.place);
    } else if (screen.name === 'place') sky.showPlace(screen.place);
    else if (screen.name === 'home') sky.showSystem(track.system ?? sky.system);
    this.redraw();
  }

  frame(jumps) {
    const { system } = jumps[0].from;
    const list = jumps.flatMap(({ from, to }) => [from, to]).filter((place) => place.system === system);
    const isOneBall = list.every((place) => stopFor(place) === stopFor(list[0]));
    if (isOneBall) this.sky.showPlace(list.find(({ isGround }) => isGround) ?? list[0]);
    else this.sky.showAll([...new Set(list.map(stopFor))]);
  }

  /** The hint goes once you moved the map yourself. */
  seeMoved() {
    if (this.sky.isMoved && !kept.isMoved) keep({ isMoved: true });
    this.redraw();
  }

  // ---- Drawing ----

  redraw() {
    if (this.isAsked) return;
    this.isAsked = true;
    requestAnimationFrame(() => {
      this.isAsked = false;
      this.paint();
    });
  }

  paint() {
    // While another tab is open the map only follows your ship.
    if (!this.node.isConnected) return;
    const { screen, sky } = this;
    this.node.dataset.screen = screen.name;
    draw(
      this.node,
      h('section', { class: 'map-panel', 'aria-label': 'Places and routes' }, screens[screen.name](this)),
      h(
        'div',
        { class: 'map-picture' },
        h('div', { class: 'map-box', isOwn: true, made: (box) => box.append(this.canvas) }),
        this.systems(),
        this.sky.isMoved && button('pill map-reset', () => this.look(), icon('whole'), h('span', null, 'Reset', h('i', null, ' view'))),
        this.zoomKeys(),
        h(
          'p',
          { class: 'map-credit' },
          !kept.isMoved && h('b', { class: 'map-hint' }, this.isTouch ? HINT.touch : HINT.mouse),
          'Places: Star Citizen Wiki, CC BY-SA 4.0',
        ),
      ),
    );
    sky.show({ ...this.scene(), covers: this.covers() });
  }

  /** Where the buttons on the picture are, so that no name goes under them. */
  covers() {
    const { left, top } = this.canvas.getBoundingClientRect();
    return [...this.node.querySelectorAll('.map-systems, .map-reset, .map-zoom, .map-credit')].map((each) => {
      const box = each.getBoundingClientRect();
      return { x: box.left - left, y: box.top - top, wide: box.width, high: box.height };
    });
  }

  scene() {
    const { screen, guide, track } = this;
    let ways = [];
    if (screen.name === 'guide') ways = [{ way: guide.way, isMain: true, now: guide.now }];
    else if (screen.name === 'ways') {
      const main = this.way();
      const others = (this.waysTo(screen.place) ?? []).filter((way) => way && way !== main && !isSame(way, main));
      ways = [...others.map((way) => ({ way, isMain: false })), ...(main ? [{ way: main, isMain: true }] : [])];
    } else if (guide) ways = [{ way: guide.way, isMain: true, now: guide.now }];
    const { jump } = track;
    const ship = jump
      ? { from: jump.from, to: jump.to ?? guide?.jump?.to, part: jump.total ? 1 - jump.left / jump.total : 0 }
      : track.place && { place: track.place };
    return {
      ways,
      shown: screen.name === 'guide' ? null : screen.place,
      ship: this.now.you && ship,
      dangers: this.onMap(),
      mates: this.mates ?? [],
    };
  }

  /** The three systems, or a way out of the planet that you look at. */
  systems() {
    const { sky } = this;
    const { body } = sky;
    const up = body && (body.parent.kind === 'star' ? null : body.parent);
    return h(
      'div',
      { class: 'map-systems', role: 'group', 'aria-label': 'Star system' },
      body
        ? button('pill', () => (up ? sky.showBody(up) : sky.showSystem(body.system)), icon('back'), up?.name ?? body.system)
        : SYSTEMS.map((system) =>
            h(
              'button',
              {
                type: 'button',
                class: 'map-pill',
                'aria-pressed': String(system === sky.system),
                onclick: () => sky.showSystem(system),
              },
              system,
            ),
          ),
    );
  }

  zoomKeys() {
    const { sky, track } = this;
    const you = track.jump?.from ?? track.place;
    const key = (name, label, onclick, more) =>
      h('button', { type: 'button', key: name, class: `map-round is-${name}`, 'aria-label': label, title: label, onclick, ...more }, icon(name));
    const turn = () => {
      sky.isTurning = !sky.isTurning;
      this.redraw();
    };
    return h(
      'div',
      { class: 'map-zoom' },
      this.now.you && you && key('you', 'Show where you are', () => sky.showPlace(you)),
      key('turn', 'Drag to turn', turn, { 'aria-pressed': String(sky.isTurning) }),
      key('plus', 'Closer', () => sky.zoom(0.55, sky.middle)),
      key('minus', 'Further', () => sky.zoom(1.8)),
    );
  }
}
