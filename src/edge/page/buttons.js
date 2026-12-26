// The buttons on the screen. One tap presses one button in the game.
import { ANSWERS, CONTROLS, GROUPS, groupsFor, isOffered, quickFor } from './controls.js';
import { h } from './dom.js';
import { live, press } from './link.js';
import { choose, chip, help, openWindow, quiet, recall, update } from './ui.js';
import { obstacle, shipName, you } from './you.js';

/** What was tapped last, and what came of it. `sure`, `busy` and `sent` hold an action. */
const tapped = { sure: null, busy: null, sent: null, message: '' };
let timer;

function show(what, forMs) {
  Object.assign(tapped, { sure: null, busy: null, sent: null, message: '' }, what);
  clearTimeout(timer);
  if (forMs) timer = setTimeout(() => show({}), forMs);
  update();
}

async function tap({ action, label, sure, hold }) {
  if (tapped.busy) return;
  const problem = obstacle();
  if (problem && !problem.isSoft) {
    show({ message: `${label}: ${problem.tap}` }, 5000);
  } else if (sure && tapped.sure !== action) {
    show({ sure: action }, 3000);
  } else {
    show({ busy: action });
    const answer = await press(action, hold);
    if (answer === 'ok') show({ sent: action }, 900);
    else show({ message: `${label}: ${ANSWERS[answer] ?? ANSWERS.failed}` }, 7000);
  }
}

function button(control) {
  const { action, label, on, now } = control;
  const isDim = obstacle() !== null;
  const isOn = on?.(you.frame) ?? null;
  const state = now?.(you.frame) ?? (isOn === null ? null : isOn ? 'On' : 'Off');
  const asks = tapped.sure === action;
  const isSent = tapped.sent === action;
  const look = asks ? 'asks' : isSent ? 'sent' : isDim ? 'dim' : isOn ? 'on' : '';
  return h(
    'button',
    {
      key: action,
      type: 'button',
      class: `key ${look}`,
      'data-action': action,
      'aria-disabled': isDim && 'true',
      'aria-pressed': isOn !== null && String(isOn),
      'aria-busy': tapped.busy === action && 'true',
      onclick: () => tap(control),
    },
    h('b', null, asks ? 'Sure? Tap again' : label),
    !asks && h('span', null, state ?? (isSent ? 'Sent' : '')),
  );
}

const offered = (actions) =>
  actions.filter((action) => isOffered(live.actions, you.frame, action)).map((action) => CONTROLS.get(action));

export const keys = (actions) => h('div', { class: 'keys' }, offered(actions).map(button));

/** What came of the last tap, when it didn't work. */
export const lastAnswer = () => h('p', { class: 'answer', role: 'status' }, tapped.message);

/** Why the buttons are dim, with the one thing to do. A tap says more. Nothing while they work. */
export function readyLine() {
  const problem = obstacle();
  if (!problem) return null;
  const more = () => openWindow(() => ({ title: 'Make the buttons work', body: [h('p', null, problem.more)] }));
  return h(
    'button',
    { type: 'button', class: 'ready', disabled: !problem.more, onclick: more },
    h('b', null, problem.say),
    problem.more && h('span', null, 'Help'),
  );
}

// ---- All buttons, with your own choice in Quick ----

let openGroup = null;
let isChoosing = false;

const quick = () => recall('quick', null)?.filter((action) => CONTROLS.has(action)) ?? quickFor(shipName());

function choice({ action, label }) {
  const isIn = quick().includes(action);
  const change = () => choose('quick', isIn ? quick().filter((other) => other !== action) : [...quick(), action]);
  return h(
    'button',
    {
      key: action,
      type: 'button',
      class: `key ${isIn ? 'chosen' : 'free'}`,
      'aria-pressed': String(isIn),
      onclick: change,
    },
    h('b', null, label),
    h('span', null, isIn ? 'In Quick' : 'Not in Quick'),
  );
}

/** Every button for the ship you are in, or for you on foot. They are always there, and dim while they can't work. */
export function allButtons(onFoot) {
  const groups = groupsFor(shipName(), onFoot);
  const now = groups.includes(openGroup?.name) && openGroup.onFoot === onFoot ? openGroup.name : groups[0];
  const listOf = (name) => GROUPS.find((group) => group.name === name).list.map((control) => control.action);
  const actions = now === 'Quick' ? quick() : listOf(now);
  // On foot there is room for both.
  if (onFoot && now === 'Me') actions.push(...listOf('Emotes'));
  const list = offered(actions);
  const open = (name) => {
    openGroup = { name, onFoot };
    show({});
  };
  const chooseQuick = () => {
    isChoosing = !isChoosing;
    show({});
  };
  return [
    readyLine(),
    h(
      'div',
      { class: 'chips' },
      groups.map((name) =>
        chip(name, () => open(name), { look: name === now ? 'now' : '', 'aria-pressed': String(name === now) }),
      ),
      h('span', { class: 'gap' }),
      chip(isChoosing ? 'Done' : 'Change Quick', chooseQuick, {
        look: isChoosing ? 'outline lit' : 'outline',
        'aria-pressed': String(isChoosing),
      }),
      aboutButtons(),
    ),
    isChoosing &&
      h('p', { class: 'choosing' }, 'Tap a button to put it in Quick or take it out. Nothing is sent to the game now.'),
    h(
      'div',
      { class: 'keys wide scroll', key: `keys ${now}` },
      list.map(isChoosing ? choice : button),
      !list.length && nothingHere(now),
    ),
    lastAnswer(),
  ];
}

function nothingHere(group) {
  if (group !== 'Quick') return quiet('This version of the game has none of these.');
  return quiet('Quick is empty. Press Change Quick, then pick buttons from the other groups.');
}

const aboutButtons = () =>
  help(
    'The buttons',
    h('p', null, 'One tap presses one button in the game, through CML Companion on this PC.'),
    h('p', null, 'A lit button is what the ship really does.'),
    h('p', null, h('b', null, 'Quick'), ' holds the ones you use most. Change Quick lets you pick them.'),
    h('p', null, 'Buttons that can hurt ask for a second tap.'),
    h('p', null, 'Star Citizen doesn’t let apps move power pips yet, so power is on or off here.'),
  );
