// The panel beside the picture. Each screen asks one thing: where to, which way, and then the next jump. `view` is the
// View in map.js, which knows everything and does everything.
import { h } from '../dom.js';
import { keep, kept } from './kept.js';
import { crowds } from './mates.js';
import { ORDER, about, chain, inOrder, stopFor } from './places.js';
import { KINDS, isSame } from './routes.js';
import { shortName, tintOf } from './sky.js';
import { far, minutes, stockDrive } from './travel.js';

const WAYS = { fastest: 'Fastest', quiet: 'Avoid pirates', clear: 'Around danger' };
const GROUPS = {
  planet: 'Planets', moon: 'Moons', city: 'Cities', station: 'Stations', gateway: 'Jump points', outpost: 'Outposts',
  asteroid: 'Asteroid bases', relay: 'Comm arrays',
};
const MOST_FOUND = 25;

const ICONS = {
  back: 'M15 5l-7 7 7 7', next: 'M9 5l7 7-7 7', done: 'M5 12.5l4.500 4.500L19 7.500', plus: 'M12 5v14M5 12h14',
  minus: 'M5 12h14', find: 'M10.500 4a6.500 6.500 0 100 13 6.500 6.500 0 000-13zM15.500 15.500L20 20',
  you: 'M12 3l7 17-7-4-7 4z', turn: 'M20 11a8 8 0 10-2.300 6M20 5v6h-6',
  whole: 'M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5', mate: 'M12 4a4 4 0 100 8 4 4 0 000-8zM4.500 20a7.500 7.500 0 0115 0',
};
export const icon = (name) =>
  h('svg', { viewBox: '0 0 24 24', class: 'map-icon', 'aria-hidden': 'true' }, h('path', { d: ICONS[name] }));

export const button = (look, onclick, ...content) =>
  h('button', { type: 'button', class: `map-${look}`, onclick }, ...content);

const muted = (...text) => h('p', { class: 'map-muted' }, ...text);
const list = (...parts) => parts.filter(Boolean).join(', ');
const backKey = (view, label = 'Back') => button('back', () => view.back(), icon('back'), h('span', null, label));
const title = (name, note) => h('div', { class: 'map-title' }, h('h2', null, name), note && muted(note));

// ---- Lists of places ----

function row(place, onclick, note) {
  return h(
    'button',
    { type: 'button', class: 'map-row', key: place.id, onclick },
    h('i', { class: `map-mark ${place.kind}`, style: { '--tint': tintOf(place) } }),
    h('span', null, h('b', null, place.name), note && h('small', null, note)),
    icon('next'),
  );
}

function searchField(view, label) {
  return h(
    'label',
    { class: 'map-search', key: 'search' },
    icon('find'),
    h('input', {
      type: 'search',
      placeholder: label,
      'aria-label': label,
      autocomplete: 'off',
      spellcheck: 'false',
      oninput: (event) => {
        view.text = event.target.value.trim();
        view.redraw();
      },
    }),
  );
}

function results(view, onPick) {
  const found = view.places.search(view.text, view.sky.system).slice(0, MOST_FOUND);
  if (!found.length) return muted('No place with that name. Try a shorter word.');
  return h('div', { class: 'map-rows' }, found.map((place) => row(place, () => onPick(place), about(place))));
}

function moonsOf(place) {
  const count = place.children.filter(({ isBody }) => isBody).length;
  return count ? `${count} ${count === 1 ? 'moon' : 'moons'}` : null;
}

/** What belongs to a planet, a moon or a system, by kind. Long lists start closed. */
function groups(view, children, onPick) {
  const { screen } = view;
  const kinds = ORDER.filter((kind) => GROUPS[kind] && children.some((place) => place.kind === kind));
  return kinds.map((kind) => {
    const all = inOrder(children.filter((place) => place.kind === kind));
    const isShort = all.length <= 6;
    const isOpen = isShort || screen.group === kind;
    const change = () => {
      screen.group = isOpen ? null : kind;
      view.redraw();
    };
    const head = isShort
      ? h('h3', { key: kind }, GROUPS[kind])
      : h(
          'button',
          { type: 'button', class: 'map-group', 'aria-expanded': String(isOpen), key: kind, onclick: change },
          h('b', null, GROUPS[kind]),
          h('span', null, all.length),
          icon('next'),
        );
    const rows = isOpen && all.map((place) => row(place, () => onPick(place), moonsOf(place)));
    return [head, rows && h('div', { class: 'map-rows', key: `${kind} rows` }, rows)];
  });
}

// ---- Org mates ----

/** More rows than this start closed. */
const MOST_MATES = 4;

/** Where they are, in words. Only what the game said. */
function whereabouts({ place, to, said, isJump, system }) {
  if (isJump) return to || said ? `Jumping to ${to?.name ?? said}` : `Jumping, in ${system}`;
  if (!place) return system ? `Somewhere in ${system}` : said;
  const { parent } = place;
  return list(place.name, parent && parent.kind !== 'star' ? parent.name : place.system);
}

/** One row for each place, with everybody who is there. */
const mateRows = (view, mates) =>
  h(
    'div',
    { class: 'map-rows', key: 'mate rows' },
    crowds(mates, view.track.system ?? view.sky.system).map((crowd) => {
      const { key, names } = crowd;
      return h(
        'button',
        { type: 'button', class: 'map-row', key, onclick: () => view.showMates(crowd) },
        h('i', { class: 'map-mate' }, names.length > 1 ? names.length : icon('mate')),
        h('span', null, h('b', null, names.join(', ')), h('small', null, whereabouts(crowd))),
        icon('next'),
      );
    }),
  );

function orgMates(view) {
  const { mates, screen } = view;
  if (!mates) return null;
  if (!mates.length) return muted('No org mates on the map right now.');
  if (crowds(mates).length <= MOST_MATES) return [h('h3', { key: 'mates' }, 'Org mates'), mateRows(view, mates)];
  const isOpen = screen.group === 'mates';
  const change = () => {
    screen.group = isOpen ? null : 'mates';
    view.redraw();
  };
  return [
    h(
      'button',
      { type: 'button', class: 'map-group', 'aria-expanded': String(isOpen), key: 'mates', onclick: change },
      h('b', null, 'Org mates'),
      h('span', null, mates.length),
      icon('next'),
    ),
    isOpen && mateRows(view, mates),
  ];
}

// ---- Where to? ----

const jumpWords = ({ to }) => (to ? `Jumping to ${to.name}` : 'Jumping');

function whereYouAre({ track }) {
  if (track.jump) return jumpWords(track.jump);
  if (track.place) return `You’re at ${track.place.name}`;
  return track.system ? `You’re in ${track.system}` : 'We can’t see where you are yet';
}

function home(view) {
  const { you, note } = view.now;
  const { sky } = view;
  const last = kept.last.map((id) => view.places.all[id]).filter(Boolean).slice(0, 3);
  const goTo = (place) => view.goTo(place);
  return [
    title(you ? whereYouAre(view) : 'Star map', you ? you.ship : note),
    view.guide && running(view),
    searchField(view, 'Where to?'),
    view.text
      ? results(view, goTo)
      : [
          view.dangers.map((danger) => warning(view, danger)),
          orgMates(view),
          last.length > 0 && [
            h('h3', { key: 'last' }, 'Last places'),
            h('div', { class: 'map-rows', key: 'last rows' }, last.map((place) => row(place, () => goTo(place), about(place)))),
          ],
          groups(view, view.places.star(sky.system).children, (place) => view.openPlace(place)),
        ],
  ];
}

const running = (view) =>
  button(
    'running',
    () => view.open({ name: 'guide' }),
    h('span', null, 'Your route to ', h('b', null, view.guide.way.to.name)),
    icon('next'),
  );

function warning(view, { what, said, place, ago, isMaybe }) {
  return h(
    'button',
    { type: 'button', class: 'map-danger', key: `${what} ${said}`, onclick: () => place && view.openPlace(place) },
    h('b', null, said ? `${what} at ${said}` : what),
    h('span', null, list(ago, isMaybe && 'maybe on another game server')),
  );
}

// ---- One place ----

function place(view) {
  const { place: now } = view.screen;
  const here = (view.mates ?? []).filter(({ place: at }) => at && chain(at).includes(now));
  const isHere = view.start === now && !view.track.jump;
  const dangers = view.dangers.filter((danger) => danger.place === now);
  return [
    backKey(view, 'Map'),
    title(now.name, about(now)),
    dangers.map(({ what, ago }) => h('p', { class: 'map-danger' }, h('b', null, what), h('span', null, ago))),
    isHere ? h('p', { class: 'map-good' }, 'You’re here') : button('main', () => view.goTo(now), 'Go here'),
    // Who is right here needs only names. For the moons and stations round it, the rows say where.
    here.length > 0 && [
      h('h3', { key: 'mates' }, here.length > 1 ? `${here.length} org mates here` : 'Org mate here'),
      here.every(({ place: at }) => at === now) ? h('p', { key: 'names' }, here.map(({ name }) => name).join(', ')) : mateRows(view, here),
    ],
    groups(view, now.children, (each) => view.openPlace(each)),
  ];
}

// ---- Which way? ----

function ways(view) {
  const { screen, start } = view;
  const all = view.waysTo(screen.place);
  const isYou = view.now.you && start && start === (view.track.jump?.to ?? view.track.place);
  const from = h(
    'button',
    { type: 'button', class: 'map-from', onclick: () => view.open({ name: 'start' }) },
    h('span', null, 'From ', h('b', null, start?.name ?? 'where?'), isYou && ' (you)'),
    h('u', null, start ? 'Change' : 'Pick'),
  );
  const head = [h('div', { class: 'map-top' }, backKey(view), title(screen.place.name, about(screen.place))), from];
  if (!start) return [head, muted('Pick where you start. With CML Companion on your PC the map knows it by itself.')];
  if (!all) return [head, h('p', { class: 'map-good' }, 'You’re there already.')];
  const main = view.way();
  return [
    head,
    h(
      'div',
      { class: 'map-ways', role: 'radiogroup', 'aria-label': 'Which way' },
      // Without danger reports there is no way round them either.
      KINDS.map((kind, i) => (kind !== 'clear' || view.now.dangers) && way(view, kind, all[i], all[0], main)),
    ),
    h('div', { class: 'map-foot' }, button('main', () => view.begin(main), 'Start'), driveKey(view)),
  ];
}

const dangerWords = (dangers) => [...new Set(dangers.map(({ what, said }) => `${what} at ${said}`))].join(', ');

/** The stops between the ends, by name. */
function stops({ jumps, to }) {
  const isBetween = (jump) => !jump.isTunnel && jump.to !== to && jump.to !== stopFor(to);
  const names = jumps.filter(isBetween).map((jump) => shortName(jump.to));
  return names.length ? `By ${names.join(', then ')}` : 'Straight there';
}

function way(view, kind, own, fastest, main) {
  const dangers = view.onMap();
  const isNone = kind === 'clear' && !dangers.length;
  const isOff = isNone || !own;
  const isPicked = !isOff && own === main;
  let words = null;
  if (isNone) words = 'No danger reported now';
  else if (!own) words = kind === 'quiet' ? 'No good way from the side here' : 'No way around it';
  else if (kind === 'clear' && isSame(own, fastest)) words = 'Same as the fastest, which stays clear';
  else words = stops(own);
  const past = own && !isNone && own.passed.length > 0 && `${kind === 'clear' ? 'Can’t avoid' : 'On the way'}: ${dangerWords(own.passed)}`;
  const inside = own && !isNone && own.inside.length > 0 && dangerWords(own.inside);
  return h(
    'button',
    {
      type: 'button',
      role: 'radio',
      class: 'map-way',
      key: kind,
      'aria-checked': String(isPicked),
      disabled: isOff,
      onclick: () => view.choose(kind),
    },
    h('span', null, h('b', null, WAYS[kind]), h('small', null, words), (past || inside) && h('em', null, past || inside)),
    !isOff && h('strong', null, minutes(own.seconds), own.hasTunnel && h('small', null, '+ tunnel')),
  );
}

function driveKey(view) {
  const { drive, shipClass } = view;
  const isSeen = kept.seen[shipClass] === drive.name;
  const isOwn = shipClass && stockDrive(view.drives, shipClass);
  const isKnown = isSeen || isOwn || kept.drives.other;
  const words = isKnown ? `Times for your ${drive.name} drive` : 'Times for a usual small drive';
  return h(
    'button',
    { type: 'button', class: 'map-from', onclick: () => view.open({ name: 'drives' }) },
    h('span', null, words),
    h('u', null, 'Change'),
  );
}

function start(view) {
  const pick = (each) => view.setStart(each);
  return [
    backKey(view),
    title('Where do you start?', 'Search, or tap a place on the map.'),
    searchField(view, 'Start from'),
    view.text ? results(view, pick) : groups(view, view.places.star(view.sky.system).children, pick),
  ];
}

function drives(view) {
  const { drive: now, shipClass, drives: known } = view;
  const stock = stockDrive(known, shipClass);
  const pick = ({ name }) => {
    keep({ drives: { ...kept.drives, [stock ? shipClass : 'other']: name } });
    view.back();
  };
  const sizes = stock ? [stock.size] : [1, 2, 3, 4];
  const note = stock
    ? 'The map finds it by itself when you make a long jump.'
    : 'Pick the quantum drive in your ship, so that the times fit.';
  return [
    backKey(view),
    title('Your quantum drive', note),
    sizes.map((size) => [
      h('h3', { key: `size ${size}` }, `Size ${size}`),
      h(
        'div',
        { class: 'map-rows', key: `drives ${size}` },
        known.drives
          .filter((drive) => drive.size === size)
          .sort((a, b) => b.speed - a.speed)
          .map((drive) =>
            h(
              'button',
              {
                type: 'button',
                class: 'map-row',
                key: drive.name,
                'aria-pressed': String(drive === now),
                onclick: () => pick(drive),
              },
              h('span', null, h('b', null, drive.name), h('small', null, `${Math.round(drive.speed / 1000)} Mm a second`)),
              drive === stock && h('small', null, 'Comes with your ship'),
              drive === now && icon('done'),
            ),
          ),
      ),
    ]),
  ];
}

// ---- The next jump ----

function guide(view) {
  const { guide: own, track } = view;
  const { way: whole, jump } = own;
  if (own.isDone) {
    const there = h('div', { class: 'map-next' }, h('h2', null, 'You’re there'), h('p', null, whole.to.name));
    return [there, button('main', () => view.end(), 'Done')];
  }
  const left = own.secondsLeft(track, Date.now());
  return [
    h(
      'div',
      { class: 'map-head' },
      title(whole.to.name, `About ${minutes(left)} left${whole.hasTunnel && hasTunnelAhead(own) ? ', and the tunnel' : ''}`),
      button('end', () => view.end(), 'End route'),
    ),
    h('div', { class: 'map-next', key: 'next', role: 'status' }, track.jump ? underway(view) : getReady(view, jump)),
    view.now.keys && h('div', { class: 'map-keys', 'data-next': nextKey(view) }, view.now.keys),
    whole.jumps.length > 1 && line(own),
    button('skip', () => view.skip(), 'I’m there, show the next one'),
  ];
}

const hasTunnelAhead = ({ way: { jumps }, now }) => jumps.slice(now).some(({ isTunnel }) => isTunnel);

/** While you jump: where to, how long, and a bar. */
function underway({ track: { jump }, guide: { jump: wanted } }) {
  const isWrong = jump.to && jump.to !== wanted.to;
  const done = jump.total ? 1 - jump.left / jump.total : 0;
  const time = jump.ends ? Math.max(0, Math.round((jump.ends - Date.now()) / 1000)) : null;
  const two = (n) => String(n).padStart(2, '0');
  return [
    h('p', null, isWrong ? 'You’re jumping to another place' : 'Jumping to'),
    h('h2', { class: isWrong ? 'map-warn' : '' }, (jump.to ?? wanted.to).name),
    time !== null && h('p', { class: 'map-clock' }, `${Math.floor(time / 60)}:${two(time % 60)}`),
    h('div', { class: 'map-bar' }, h('i', { style: { width: `${Math.round(done * 100)}%` } })),
    isWrong && h('p', null, 'The map makes a new route when you come out.'),
  ];
}

/** What the game has set as your destination, and whether it is the right one. */
function setting({ now: { you }, track }, { to }) {
  const isSet = you?.quantum === 'ALIGNING' && Boolean(you.to);
  return { isSet, isWrong: isSet && track.places.anywhere(you.to, to.system) !== to };
}

/** The button that you need next, of those that a page gives: the star map first, and the jump once it's set. */
function nextKey(view) {
  const { track, guide: { jump } } = view;
  if (track.jump || jump.isTunnel) return null;
  const { isSet, isWrong } = setting(view, jump);
  return isSet && !isWrong ? 'v_toggle_qdrive_engagement' : 'v_starmap';
}

function getReady(view, jump) {
  const { now: { you }, track, guide: { way: whole, now, at } } = view;
  const { to } = jump;
  if (jump.isTunnel) {
    return [h('p', null, 'Now'), h('h2', null, 'Fly into the jump point'), h('p', null, `You come out in ${to.system}.`)];
  }
  const { isSet, isWrong } = setting(view, jump);
  const isShort = track.ended?.at > at && !track.ended.isThere && track.ended.to === to;
  let say = `Open the star map in the game and pick ${to.name}.`;
  if (isWrong) say = `${you.to} is set now. Pick ${to.name} in the star map.`;
  else if (isSet) say = 'It’s set. Turn to it and start the jump.';
  else if (isShort) say = `That jump ended early. Pick ${to.name} again.`;
  else if (you?.isLanded) say = `Take off first. Then open the star map and pick ${to.name}.`;
  const isFar = !isSet && to.isGround;
  return [
    h('p', null, now ? 'Then jump to' : 'First, jump to'),
    h('h2', null, to.name),
    h('p', null, list(!to.isGround && far(jump.km), `about ${minutes(jump.seconds)}`)),
    h('p', { class: isWrong ? 'map-warn' : isSet ? 'map-good' : 'map-say' }, say),
    isFar && muted('Does the game say it’s blocked? Jump to an orbit marker (OM) first.'),
    whole.jumps[now + 1]?.isTunnel && muted(`The jump point to ${whole.jumps[now + 1].to.system} is there.`),
  ];
}

/** Every stop, with what is done and what comes next. */
function line({ way: { from, jumps }, now }) {
  const stop = (name, state, note) => h('li', { class: state }, h('i', null, state === 'done' && icon('done')), h('span', null, name, note));
  return h(
    'ol',
    { class: 'map-line' },
    stop(from.name, 'done'),
    jumps.map(({ to, isTunnel }, i) =>
      stop(isTunnel ? `Through to ${to.system}` : shortName(to), i < now ? 'done' : i === now ? 'now' : ''),
    ),
  );
}

export const screens = { home, place, ways, start, drives, guide };
