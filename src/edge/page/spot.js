// "Send my spot" for who needs help, and the way there for who goes. The game only says exactly where you are when
// /showlocation is typed in its chat. On Windows the app types it, for one tap. Otherwise you type it, and paste the
// answer.
import { h } from './dom.js';
import { ago, metres, ship } from './frame.js';
import { live, tapSpot } from './link.js';
import { choose, chip, openWindow, closeWindow, quiet, recall, update } from './ui.js';
import { compass, turnText, turnTo, wayTo } from './where.js';
import { you } from './you.js';

/** `own` is where you were at your last check. `busy` is what the app does now, `said` what came of the last tap. */
const state = { own: null, busy: null, said: null };

const ANSWERS = {
  no_window: 'Star Citizen isn’t running on your PC.',
  not_connected: 'The app isn’t connected to the game.',
  not_in_game: 'Get into the game world first.',
  menu_open: 'Close the menu in the game first, then tap again.',
  not_in_front: 'Click into the game once, then tap again.',
  keys_held: 'Let go of all keys, then tap again.',
  clipboard_busy: 'Another program is using the clipboard. Tap again.',
  no_spot: 'The game didn’t say where you are. Tap again, or type it yourself.',
  not_a_spot: 'That isn’t the game’s answer. It starts with Coordinates.',
  rate_limited: 'One moment, then tap again.',
  no_touch: 'Tap the button itself.',
  no_answer: 'The app didn’t answer. Is it still running?',
  no_server: 'The game doesn’t say which server you are on. Set Game Telemetry Debug Info to Yes in its options.',
  too_many: 'You have 5 reports open. End one first.',
  site_too_old: 'cml.tools can’t do this yet.',
  uploads_off: 'cml.tools takes nothing from the game right now.',
  not_paired: 'This PC isn’t paired with cml.tools any more.',
  not_allowed: 'cml.tools doesn’t allow that.',
  no_site: 'Can’t reach cml.tools. Try it again in a moment.',
};
export const answerText = (word) => ANSWERS[word] ?? 'That didn’t work. Try it again.';

/** What the two buttons are for. Before the first tap on each, a window says what will happen. */
const KINDS = {
  send: {
    title: 'Send my spot',
    about:
      'This asks your org for help. Everyone who sees calls for help gets your name, your ship and the place. Your ' +
      'exact position only goes to people who press “I’m on it”.',
    ends: 'It ends when you tap “I’m fine now”, when you respawn, or after 3 hours. Then the position is deleted.',
    done: 'Sent. Your org can see that you need help.',
  },
  check: {
    title: 'Check where I am',
    about: 'This finds out exactly where you are, for the way to someone. Only this screen gets it.',
    done: null,
  },
};

let timer;
function say(text, isBad) {
  state.said = text && { text, isBad };
  clearTimeout(timer);
  if (text) timer = setTimeout(() => say(null), 12000);
  update();
}

/** `text` is what you pasted. Without it the app asks the game. */
async function go(kind, refresh, text) {
  if (state.busy) return;
  closeWindow();
  state.busy = text === undefined ? kind : 'paste';
  say(null);
  const altitude = ship(you.frame)?.flight?.instruments?.altitude ?? null;
  const answer = await tapSpot(kind, text);
  state.busy = null;
  if (answer.status === 'by_hand') {
    update();
    byHand(kind, refresh);
  } else if (answer.status !== 'ok') {
    say(answerText(answer.status), true);
  } else {
    choose(`${kind} known`, true);
    if (kind === 'check') state.own = { x: answer.x, y: answer.y, z: answer.z, at: Date.now(), altitude };
    say(KINDS[kind].done);
    refresh();
  }
}

const tap = (kind, refresh) => {
  if (!live.can_type) byHand(kind, refresh);
  else if (recall(`${kind} known`, false)) go(kind, refresh);
  else explain(kind, refresh);
};

function explain(kind, refresh) {
  const { title, about, ends } = KINDS[kind];
  openWindow(() => ({
    title,
    body: [
      h('p', null, about),
      ends && h('p', null, ends),
      h(
        'p',
        { class: 'muted' },
        'For this the app opens the chat in your game and enters /showlocation. The game then puts your position on ' +
          'the clipboard, in place of what you copied last. Keep your hands off the keyboard for two seconds.',
      ),
      h(
        'div',
        { class: 'chips' },
        h('button', { type: 'button', class: 'answer-call', onclick: () => go(kind, refresh) }, title),
        chip('Type it myself', () => byHand(kind, refresh)),
      ),
    ],
  }));
}

function byHand(kind, refresh) {
  let text = '';
  openWindow(() => ({
    title: KINDS[kind].title,
    body: [
      h('p', null, KINDS[kind].about, ' ', KINDS[kind].ends),
      h(
        'ol',
        { class: 'steps' },
        h('li', null, 'In the game, press Enter, type ', h('b', null, '/showlocation'), ' and press Enter again.'),
        h('li', null, 'Paste it here right away. On a planet that turns, a minute can be a few kilometres.'),
      ),
      h('input', {
        type: 'text',
        class: 'paste',
        key: 'paste',
        'aria-label': 'The game’s answer',
        placeholder: 'Coordinates: x:… y:… z:…',
        autocomplete: 'off',
        spellcheck: 'false',
        oninput: (event) => {
          text = event.target.value;
        },
      }),
      h('button', { type: 'button', class: 'answer-call', onclick: () => go(kind, refresh, text) }, KINDS[kind].title),
    ],
  }));
}

/** You asked for help, and don't need it any more. */
export async function endSpot() {
  if (state.busy) return;
  state.busy = 'end';
  update();
  const { status } = await tapSpot('end');
  state.busy = null;
  say(status === 'ok' ? null : answerText(status), true);
}

const BUSY = 'Hands off the keyboard…';
const key = (kind, look, refresh = () => {}) =>
  h(
    'button',
    { type: 'button', class: `key ${look}`, disabled: state.busy !== null, onclick: () => tap(kind, refresh) },
    h('b', null, state.busy === kind ? BUSY : KINDS[kind].title),
  );
export const spotKey = (refresh) => key('send', 'asks', refresh);
export const spotAnswer = () =>
  state.said && h('p', { class: state.said.isBad ? 'answer' : 'good', role: 'status' }, state.said.text);
export const isBusy = () => state.busy !== null;

// ---- The way there ----

/** What to do to get to someone, in few words, and an arrow when there is a direction. */
export function wayText(spot, own, heading) {
  if (spot.here === false) return { words: 'They are on another game server. Join theirs first.' };
  if (!own) return { words: 'Check where you are to get the way there.' };
  const way = wayTo(spot, own, own.altitude);
  if (way.body) return { words: `Go to ${way.body.name} first, then check again.` };
  if (way.bearing === undefined) {
    const more = 'No direction out here. Check again on the way, and see if it goes down.';
    return { words: `${metres(way.distance)} away`, more };
  }
  const turn = heading === null ? null : turnTo(way.bearing, heading);
  // The height comes next to it, so this must not read as the straight line between the two.
  const distance = `${metres(way.distance)} along the ground`;
  const height = Math.abs(way.above);
  const size = height < 100 ? null : `${metres(height)} ${way.above > 0 ? 'higher' : 'lower'}`;
  return {
    turn: turn ?? way.bearing,
    words: turn === null ? `Go ${compass(way.bearing)}, ${Math.round(way.bearing)}\u00b0` : turnText(turn),
    more: [distance, size, turn !== null && `heading ${Math.round(way.bearing)}\u00b0`].filter(Boolean).join(', '),
  };
}

const ARROW = 'M12 2l7 18-7-5-7 5z';

/** For someone that you are on the way to. `spot` has its time on this PC's clock. */
export function wayCard(spot) {
  const heading = you.frame && ship(you.frame) ? ship(you.frame).flight?.instruments?.heading ?? null : null;
  const { words, more, turn } = wayText(spot, state.own, heading);
  const age = (at) => ago(Date.now() - at);
  const ages = [`Their spot: ${age(spot.at)}`, state.own && `Yours: ${age(state.own.at)}`].filter(Boolean).join('. ');
  return h(
    'div',
    { class: 'way' },
    turn !== undefined &&
      h(
        'svg',
        { viewBox: '0 0 24 24', class: 'way-arrow', 'aria-hidden': 'true', style: { transform: `rotate(${turn}deg)` } },
        h('path', { d: ARROW }),
      ),
    h(
      'div',
      { class: 'way-words' },
      h('b', { class: 'big' }, words),
      more && h('span', null, more),
      h('span', { class: 'small muted' }, ages),
    ),
    key('check', ''),
    state.said?.isBad && spotAnswer(),
  );
}
