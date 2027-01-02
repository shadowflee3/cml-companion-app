// The org's op, ships and people. This part comes from cml.tools, through the app. Without the site the rest of the
// page goes on, and these tabs show one line.
import { keys, lastAnswer, readyLine } from './buttons.js';
import { AT_HAND } from './controls.js';
import { dangerAnswer, dangerCard, dangerKey, dangerText } from './danger.js';
import { h } from './dom.js';
import { ago, clock, percent, until } from './frame.js';
import { answerCall, live, org } from './link.js';
import { bodyNumbers, figure, heading, jump, shipNumbers, shownView, showView } from './my-ship.js';
import { hitBanner, landingMeter } from './signals.js';
import { endSpot, isBusy, spotAnswer, spotKey, wayCard } from './spot.js';
import { bar, chip, choose, icon, openWindow, panel, pick, quiet, recall, row, rows, update } from './ui.js';
import { obstacle, you } from './you.js';

/**
 * `news` is what cml.tools said last, `message` why there is nothing. `answering` is the call that you just tapped, and
 * `clock` how far this PC's clock is ahead of the site's.
 */
const state = { news: null, message: 'Loading…', at: 0, answering: null, seen: new Set(), clock: 0 };
/** What cml.tools said last, or null. */
export const orgNews = () => state.news;
/** News older than this isn't shown any more. */
const TOO_OLD_MS = 60000;

/** The lists that the site sends. The site can be newer than this app, and then the ship's screens must go on. */
const LISTS = ['help', 'ships', 'crew', 'foot', 'log', 'next', 'contracts', 'servers', 'doing'];

export async function askForNews() {
  if (live.app !== 'on') return;
  try {
    const answer = await org();
    if (!answer.message && !LISTS.every((name) => Array.isArray(answer[name]))) {
      answer.message = 'Update this app to see the org again. You can do that in the tray menu.';
    }
    if (!answer.message) {
      const ahead = Date.now() - Date.parse(answer.at);
      Object.assign(state, { news: answer, message: null, at: Date.now(), clock: ahead || 0 });
    }
    else if (!answer.is_passing || Date.now() - state.at > TOO_OLD_MS) {
      Object.assign(state, { news: null, message: answer.message });
    }
  } catch {
    // The app is closing. link.js notices that too.
  }
  update();
}

const urgent = () => state.news?.help.filter((call) => call.kind) ?? [];
/** Dangers on your own game server that someone else reported. An older cml.tools sends none. */
const near = () => state.news?.dangers?.filter((danger) => danger.here && !danger.own) ?? [];
const alarms = () => [...near().map(({ id }) => id), ...urgent().map(({ key }) => key)];

/** For the Op tab's button: how many need help or are a danger to you, and whether one of them is new to you. */
export function calls() {
  return { count: alarms().length, isNew: alarms().some((each) => !state.seen.has(each)) };
}

// ---- Small pieces ----

const isRecent = () => state.news && Date.now() - state.at > 15000;
/** How old the news is, when it isn't fresh. */
export const newsAge = () =>
  isRecent() ? `cml.tools: ${Math.round((Date.now() - state.at) / 1000)} s ago` : null;

const list = (...parts) => parts.flat().filter(Boolean).join(', ');
const since = (time) => (Date.now() - Date.parse(time)) / 1000;

/** Someone's health. It only stands out when they need care. */
function healthText(health, look = '') {
  if (health === null) return null;
  const care = health < 0.3 ? 'bad' : health < 0.5 ? 'warn' : 'muted';
  return h('b', { class: `${care} ${look}` }, `${percent(health)}%`);
}

function person({ name, down, health }) {
  if (down) return h('span', { class: 'bad person' }, `${name} ${down}`);
  return h('span', { class: 'person' }, name, ' ', healthText(health));
}

/** How far someone who is on their way has got. */
function coming({ name, step, at, ship, other_server }) {
  const inShip = ship ? ` in the ${ship}` : '';
  const left = at ? -since(at) : null;
  const words = {
    jumping: `jumping${inShip}${left === null ? '' : left > 0 ? `, out in ${clock(left)}` : ', coming out now'}`,
    out: `out of the jump${at ? ` ${ago(since(at) * 1000)}` : ''}${inShip}`,
    there: `at the same place${inShip}`,
    spooling: `about to jump${inShip}`,
    flying: `on the way${inShip}`,
    foot: 'on foot, not in a ship yet',
  };
  return h(
    'span',
    { class: 'coming' },
    h('b', { class: 'good' }, name),
    ` ${words[step] ?? 'on the way'}`,
    other_server && h('b', { class: 'warn' }, ', on another game server'),
  );
}

async function answer(call) {
  state.answering = call.key;
  update();
  const isTaken = await answerCall(call).catch(() => false);
  await askForNews();
  state.answering = null;
  if (!isTaken) openWindow(() => ({ title: 'That didn’t go through', body: quiet('Try it again in a moment.') }));
  update();
}

function callForHelp(call, onclick) {
  const about = [
    h('b', null, call.who, ' ', h('span', { class: call.bad ? 'bad' : 'warn' }, call.what.join(', '))),
    h('span', { class: 'small muted' }, list(call.ship, call.location)),
    call.spot && !call.mine && h('span', { class: 'small' }, 'Sent their exact spot. Press I’m on it to get it.'),
    call.coming.map(coming),
  ];
  // Only who is on the way gets the position.
  const way = call.spot?.x !== undefined && wayCard({ ...call.spot, at: Date.parse(call.spot.at) + state.clock });
  return h(
    'div',
    { class: 'card call', key: call.key },
    onclick ? h('button', { type: 'button', class: 'plain', onclick }, about) : h('div', { class: 'plain' }, about),
    call.kind &&
      h(
        'button',
        {
          type: 'button',
          class: `answer-call ${call.mine ? 'mine' : ''}`,
          disabled: state.answering === call.key,
          onclick: () => answer(call),
        },
        call.mine ? 'Can’t make it' : 'I’m on it',
      ),
    way,
  );
}

const EVENTS = {
  downed: () => 'is down',
  dead: () => 'died',
  respawn: () => 'is back',
  session_start: () => 'came online',
  session_end: () => 'left the game',
  quantum_start: () => 'started a jump',
  claim: ({ other }) => `is on the way to ${other}`,
  kill_log: ({ other }) => `killed ${other}`,
};
const logLine = (event) =>
  h(
    'li',
    null,
    h('span', { class: 'muted' }, ago(since(event.at) * 1000)),
    h(
      'span',
      null,
      h('b', null, event.who, ' '),
      h('span', { class: /downed|dead/.test(event.kind) ? 'bad' : '' }, EVENTS[event.kind]?.(event)),
      h('span', { class: 'muted' }, ` ${list(event.ship, event.location)}`),
    ),
  );

function jumping({ jump: arrival, landed }) {
  if (arrival === null) return landed ? 'Landed' : null;
  return arrival ? `Jumping, out in ${clock(-since(arrival))}` : 'Jumping';
}

// ---- The Op tab ----

/** The left half is about the op or about you. Until you choose, it is about you when nothing is going on. */
function shownHalf() {
  const isQuiet = !state.news || (!state.news.op && !urgent().length);
  return recall('op half', null) ?? (isQuiet ? 'me' : 'op');
}

export function opTab() {
  const half = shownHalf();
  if (half === 'op') state.seen = new Set(alarms());
  const count = alarms().length;
  const halves = [
    ['op', `Op and help${half === 'me' && count ? ` (${count})` : ''}`, count > 0],
    ['me', 'Me'],
  ];
  const toggle = pick('Show the op or yourself', halves, half, (name) => choose('op half', name));
  return h(
    'div',
    { class: `columns ${half === 'me' ? 'me' : 'op'}`, key: `op ${half}` },
    half === 'me' ? mePanel(toggle) : [opPanel(toggle), helpPanel()],
    shipsPanel(),
  );
}

function opPanel(toggle) {
  const { news } = state;
  if (!news) return panel({ label: 'Op' }, toggle, quiet(state.message));
  const [next] = news.next;
  const stat = (number, label, look = '') => h('div', null, h('b', { class: look }, number), h('span', null, label));
  let when = 'Nothing planned yet';
  if (news.op) when = list('Live op', news.op.since && clock(since(news.op.since)));
  else if (next) when = `Next: ${next.name}${next.at ? ` in ${until(-since(next.at) * 1000)}` : ''}`;
  return panel(
    { label: 'Op', look: 'scroll' },
    toggle,
    h('div', { class: 'title' }, h('h1', null, news.op?.name ?? 'No op right now'), h('p', { class: 'muted' }, when)),
    h(
      'div',
      { class: 'stats' },
      stat(news.people, 'in game'),
      stat(news.ships_out, news.ships_out === 1 ? 'ship' : 'ships'),
      stat(news.down, 'down', news.down ? 'bad' : ''),
    ),
    news.me && aboutYou(news.me),
    news.dangers && [askKeys(), spotAnswer(), dangerAnswer()],
    news.dangers?.map((danger) => dangerCard(danger, askForNews)),
    news.server && servers(news.server),
    rows(
      row('Doing now', list(news.doing.map(({ n, name }) => `${n} ${name.toLowerCase()}`))),
      news.streams > 0 && row('Live streams', news.streams),
    ),
    news.log.length > 0 && [h('h2', null, 'Just now'), h('ol', { class: 'log' }, news.log.slice(0, 5).map(logLine))],
  );
}

function aboutYou({ coming: helpers, spot }) {
  const title = helpers.length ? 'Help is on the way' : spot ? 'You asked for help' : 'You’re down';
  const end = () => endSpot().then(askForNews);
  return h(
    'div',
    { class: 'card notice', role: 'status' },
    h('b', null, title),
    helpers.length ? helpers.map(coming) : h('p', null, 'Nobody has answered yet.'),
    spot && chip('I’m fine now', end, { disabled: isBusy() }),
  );
}

/** Ask for help and warn others. Only for a cml.tools that sends `dangers`: an older one can't do either. */
const askKeys = () => h('div', { class: 'keys ask' }, spotKey(askForNews), dangerKey(askForNews));

const servers = ({ away }) =>
  away.length
    ? h('p', null, h('b', { class: 'warn' }, `${away.length} on another game server: `), away.join(', '))
    : h('p', { class: 'good' }, 'Everyone we can see is on one server');

function helpPanel() {
  const all = state.news?.help ?? [];
  const calling = all.filter((call) => call.kind);
  const others = all.filter((call) => !call.kind);
  return panel(
    { title: calling.length ? `Needs help (${calling.length})` : 'Needs help' },
    h(
      'div',
      { class: 'scroll stack' },
      !all.length && quiet(state.news ? 'Nobody needs help right now.' : 'This needs cml.tools.'),
      [...calling, ...others].map((call) => callForHelp(call, () => openDetails('person', call.pids[0]))),
    ),
  );
}

/** You and your own ship, in place of the op. A call for help stays on screen as a red line. */
function mePanel(toggle) {
  const shown = shownView() === 'body' ? 'body' : 'ship';
  const views = pick('Ship or body', [['ship', 'Ship'], ['body', 'Body']], shown, showView);
  const needs = urgent().map(({ who, what }) => `${who}: ${what.join(', ')}`);
  const [first, ...more] = [...near().map(dangerText), ...needs];
  const problem = obstacle();
  return panel(
    { label: 'You' },
    h('div', { class: 'ends' }, toggle, state.news?.dangers && askKeys(), views),
    first &&
      h(
        'button',
        { type: 'button', class: 'alarm', onclick: () => choose('op half', 'op') },
        `${first}${more.length ? `, and ${more.length} more` : ''}`,
        h('span', null, 'Show'),
      ),
    h(
      'div',
      { class: 'me-parts' },
      h('div', { class: 'stack' }, heading(shown), you.frame && figure(shown)),
      h(
        'div',
        { class: 'stack scroll' },
        !you.frame && quiet(problem?.more ?? 'Waiting for the game…'),
        you.frame && (shown === 'ship' ? [jump(), landingMeter(), shipNumbers(true)] : bodyNumbers(true)),
      ),
      h(
        'div',
        { class: 'stack scroll' },
        [spotAnswer(), dangerAnswer()],
        state.news?.me?.spot && aboutYou(state.news.me),
        readyLine(),
        AT_HAND[shown].map(({ name, list: actions }) => h('div', { key: name }, h('h3', null, name), keys(actions))),
        lastAnswer(),
      ),
    ),
  );
}

function shipsPanel() {
  const { news } = state;
  if (!news) return panel({ title: 'Ships and crew' }, quiet(state.message));
  const ships = [...news.ships].sort((a, b) => (a.hull ?? 2) - (b.hull ?? 2) || b.crew.length - a.crew.length);
  return panel(
    { title: 'Ships and crew', note: 'Tap one for more' },
    h(
      'div',
      { class: 'cards scroll' },
      !ships.length && !news.foot.length && quiet('Nobody is sharing right now.'),
      ships.map((ship) =>
        h(
          'button',
          { type: 'button', class: 'card', key: ship.key, onclick: () => openDetails('ship', ship.key) },
          h('b', { class: 'cut' }, ship.ship),
          h('span', { class: 'small muted cut' }, list(jumping(ship), ship.location) || ' '),
          h('span', { class: 'three' }, bar('Hull', ship.hull), bar('Shield', ship.shields), bar('Fuel', ship.fuel)),
          h('span', { class: 'names' }, ship.crew.map(person)),
        ),
      ),
      news.foot.length > 0 &&
        h('div', { class: 'card' }, h('b', null, 'On foot'), h('span', { class: 'names' }, news.foot.map(person))),
    ),
  );
}

// ---- The People tab ----

const READY = { red: ['bad', 'Trouble'], yellow: ['warn', 'Check'], green: ['good', 'Ready'] };

function whereIs({ ship, presence }) {
  if (!ship) return presence === 'eva' ? 'EVA' : 'On foot';
  return { seated: ship, eva: `EVA near ${ship}` }[presence] ?? `Aboard ${ship}`;
}

export function peopleTab() {
  const { news } = state;
  if (!news) return h('div', { class: 'columns one', key: 'people' }, panel({ title: 'People' }, quiet(state.message)));
  const order = Object.keys(READY);
  const crew = [...news.crew].sort(
    (a, b) => order.indexOf(a.ready) - order.indexOf(b.ready) || a.name.localeCompare(b.name),
  );
  return h(
    'div',
    { class: 'columns one', key: 'people' },
    panel(
      { title: `${news.people} in game`, note: 'Tap a name for more' },
      h(
        'div',
        { class: 'cards people scroll' },
        !crew.length && quiet('Nobody is sharing right now.'),
        crew.map((member) => {
          const [look, word] = READY[member.ready];
          const about = member.why.length ? member.why.join(', ') : list([...new Set([member.seat, member.mode])]);
          return h(
            'button',
            { type: 'button', class: 'card', key: member.id, onclick: () => openDetails('person', member.id) },
            h(
              'span',
              { class: 'ends' },
              h('b', { class: `cut dot ${look}` }, member.name),
              healthText(member.health, 'small'),
            ),
            h('span', { class: 'small muted cut' }, whereIs(member)),
            h('span', { class: `small cut ${member.ready === 'green' ? 'muted' : look}` }, about || word),
          );
        }),
      ),
    ),
  );
}

// ---- The Info tab ----

export function infoTab() {
  const { news } = state;
  return h(
    'div',
    { class: 'columns info', key: 'info' },
    panel(
      { title: 'You', look: 'scroll' },
      !you.log.length && quiet('Nothing yet. What happens to you in the game shows here.'),
      h(
        'ol',
        { class: 'log' },
        you.log.map(({ at, text, isBad }) =>
          h(
            'li',
            null,
            h('span', { class: 'muted' }, ago(Date.now() - at)),
            h('span', { class: isBad ? 'bad' : '' }, text),
          ),
        ),
      ),
    ),
    panel(
      { title: news && !news.op ? 'The org, last 3 hours' : 'The org, this op', look: 'scroll' },
      quiet(news ? !news.log.length && 'Nothing yet.' : state.message),
      news && h('ol', { class: 'log' }, news.log.map(logLine)),
    ),
    news && [comingUp(news), atWork(news)],
  );
}

const note = (title, text) => h('div', { class: 'card' }, h('b', null, title), h('p', { class: 'small muted' }, text));

function comingUp({ next, contracts }) {
  const day = { weekday: 'short', hour: 'numeric', minute: '2-digit' };
  const when = (at) => `${new Date(at).toLocaleString(undefined, day)}, in ${until(-since(at) * 1000)}`;
  return panel(
    { title: 'Coming up', look: 'scroll' },
    !next.length && quiet('Nothing planned yet.'),
    next.map(({ name, at }) => note(name, at && when(at))),
    contracts.length > 0 && h('h2', null, 'Contracts'),
    contracts.map(({ title, done, total, members }) =>
      note(title, list(total && `${done ?? 0} of ${total} done`, members)),
    ),
  );
}

function atWork({ servers: all, doing }) {
  const isEmpty = !all.length && !doing.length;
  return panel(
    { title: all.length ? 'Game servers' : 'Doing now', look: 'scroll' },
    isEmpty && quiet('Nobody is at a ship station right now.'),
    all.map(({ server, members, fps }) => {
      const people = members.length === 1 ? '1 person' : `${members.length} people`;
      return note(server || 'Server not known', `${list(people, fps && `runs at ${fps} FPS`)}: ${members.join(', ')}`);
    }),
    all.length > 0 && doing.length > 0 && h('h2', null, 'Doing now'),
    rows(...doing.map(({ name, n }) => row(name, n))),
  );
}

// ---- One ship or one person ----

function openDetails(kind, id) {
  openWindow(() => {
    const found =
      kind === 'ship'
        ? state.news?.ships.find((ship) => ship.key === id)
        : state.news?.crew.find((member) => member.id === id);
    if (!found) return { title: 'Gone', body: quiet('Not in game any more.') };
    const people = kind === 'ship' ? found.crew.map((member) => member.id) : [id];
    const help = state.news.help.filter((call) => call.pids.some((each) => people.includes(each)));
    const about = kind === 'ship' ? shipDetails(found) : personDetails(found);
    return { ...about, body: [help.map((call) => callForHelp(call)), about.body] };
  });
}

function shipDetails(ship) {
  const seats = ship.seats ? ` of ${ship.seats}` : '';
  return {
    title: ship.ship,
    note: list(ship.role, jumping(ship), ship.location),
    body: [
      h(
        'div',
        { class: 'bars' },
        bar('Hull', ship.hull),
        bar('Shield', ship.shields),
        bar('Fuel', ship.fuel),
        bar('Quantum', ship.quantum),
      ),
      h(
        'div',
        { class: 'rows two' },
        row('Crew', ship.crew.length + seats),
        row('Guns ready', ship.guns),
        row('Decoys', ship.decoys),
        row('Noise', ship.noise),
        row('Jumping to', ship.dest),
        row('Warning', ship.warn, 'warn'),
        row('Doors', ship.doors),
        row('Landing gear', ship.gear),
        ship.lights !== null && row('Lights', ship.lights ? 'On' : 'Off'),
        ship.off && row('Systems off', ship.off.join(', ') || 'None', ship.off.length ? 'warn' : ''),
        row('Game server', ship.server),
      ),
      h(
        'div',
        { class: 'chips' },
        ship.crew.map((member) =>
          h(
            'button',
            { type: 'button', class: 'chip', key: member.id, onclick: () => openDetails('person', member.id) },
            person(member),
            member.seat && h('span', { class: 'muted' }, ` ${member.seat}`),
          ),
        ),
      ),
    ],
  };
}

function personDetails(member) {
  const [look] = READY[member.ready];
  const theirs = state.news.ships.find((ship) => ship.crew.some(({ id }) => id === member.id));
  return {
    title: member.name,
    note: whereIs(member),
    body: [
      member.health !== null && bar('Health', member.health),
      h(
        'div',
        { class: 'rows two' },
        row('Seat', member.seat),
        row('Doing', member.mode),
        row('Guns ready', member.guns),
        row('Squad', member.group),
        row('Planned ship', member.planned),
        row('Watch out', member.why.join(', '), look),
        member.ping !== null && row('Ping', `${Math.round(member.ping)} ms`),
        row('Game server', member.server),
      ),
      member.weapons.length > 0 && quiet(`Guns at this seat: ${member.weapons.join(', ')}`),
      theirs &&
        h(
          'button',
          { type: 'button', class: 'chip', onclick: () => openDetails('ship', theirs.key) },
          `Show the ${theirs.ship}`,
        ),
    ],
  };
}
