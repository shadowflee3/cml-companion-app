// Danger reports: a warning for the members on your game server, which ends by itself after an hour.
import { h } from './dom.js';
import { live, reportDanger, endDanger } from './link.js';
import { answerText } from './spot.js';
import { chip, closeWindow, openWindow, update } from './ui.js';

const KINDS = [
  ['interdiction', 'Interdiction'],
  ['pirates', 'Pirates'],
  ['ground', 'Shooting on the ground'],
  ['other', 'Something else'],
];
const state = { isBusy: false, said: null };
let timer;

async function go(ask, done, refresh) {
  if (state.isBusy) return;
  closeWindow();
  state.isBusy = true;
  update();
  const { status } = await ask();
  await refresh();
  const isBad = status !== 'ok';
  Object.assign(state, { isBusy: false, said: { text: isBad ? answerText(status) : done, isBad } });
  clearTimeout(timer);
  timer = setTimeout(() => {
    state.said = null;
    update();
  }, 9000);
  update();
}

function choice(refresh) {
  const debug = live.frame?.game?.debug;
  if (!debug?.shard_id && !debug?.shard_name) {
    return {
      title: 'Report danger',
      body: [
        h('p', null, 'The game doesn’t say which server you are on, so the right people can’t be warned.'),
        h('p', null, 'In the options of Star Citizen, set ', h('b', null, 'Game Telemetry Debug Info'), ' to Yes.'),
      ],
    };
  }
  const report = (kind) => go(() => reportDanger(kind), 'Sent. Members on your game server see it now.', refresh);
  return {
    title: 'What is it?',
    body: [
      h(
        'div',
        { class: 'keys wide' },
        KINDS.map(([kind, text]) =>
          h('button', { type: 'button', class: 'key asks', onclick: () => report(kind) }, h('b', null, text)),
        ),
      ),
      h(
        'p',
        { class: 'muted' },
        'Members see your name, the place, and where you are jumping to. The warning ends by itself after an hour.',
      ),
    ],
  };
}

export const dangerKey = (refresh) =>
  h(
    'button',
    { type: 'button', class: 'key', disabled: state.isBusy, onclick: () => openWindow(() => choice(refresh)) },
    h('b', null, 'Report danger'),
  );
export const dangerAnswer = () =>
  state.said?.text && h('p', { class: state.said.isBad ? 'answer' : 'good', role: 'status' }, state.said.text);

export function dangerText({ what, place, to }) {
  const where = [place, to && `on the way to ${to}`].filter(Boolean).join(', ');
  return [what, where].filter(Boolean).join(': ');
}

const SERVERS = new Map([[true, null], [false, 'another game server'], [null, 'maybe another game server']]);

/** One warning, with who said it and a button to end it. */
export function dangerCard(danger, refresh) {
  const { id, by, here, own } = danger;
  const about = [own ? 'You reported it' : by, SERVERS.get(here ?? null)].filter(Boolean).join(', ');
  return h(
    'div',
    { class: `card call ${here ? 'danger' : ''}`, key: id },
    h('div', { class: 'plain' }, h('b', null, dangerText(danger)), h('span', { class: 'small muted' }, about)),
    chip('It’s over', () => go(() => endDanger(id), null, refresh), { disabled: state.isBusy, look: 'outline' }),
  );
}
