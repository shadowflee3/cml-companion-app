// You, in the game: the newest reading, what happened to you since the page opened, and whether the buttons can work.
import { NOTHING, lagOf, watch } from './flight.js';
import { ratio, ship, word } from './frame.js';
import { isRelayed, live } from './link.js';
import { choose, recall } from './ui.js';

const LOG_LENGTH = 40;
/** Someone who is down is up again once their health climbs by this much: another player revived them. */
const REVIVED = 0.05;

export const you = {
  frame: null,
  contract: null,
  /** What flight.js keeps from one reading to the next. */
  flight: NOTHING,
  lag: null,
  /** While you are down: the lowest health since then. */
  down: null,
  log: [],
  /** The ship you flew last, so that its buttons are there before the game is. */
  last: recall('ship', null),
};

/** Takes in what link.js holds, with the events since the last time. */
export function takeIn(events) {
  const at = Date.now();
  you.frame = live.game === 'connected' ? live.frame : null;
  you.contract = you.frame && live.contract;
  you.flight = watch(you.flight, you.frame, at);
  you.lag = lagOf(you.flight.samples);

  const now = ship(you.frame);
  if (now && now.class_name !== you.last?.class_name) {
    you.last = { name: now.name, class_name: now.class_name };
    choose('ship', you.last);
  }
  const health = ratio(you.frame?.actor?.vitals?.health);
  for (const event of events) follow(event, health, at);
  if (you.down && health !== null) {
    you.down = health > you.down.lowest + REVIVED ? null : { lowest: Math.min(you.down.lowest, health) };
  }
}

const EVENTS = {
  ACTOR_SPAWN: () => 'You came into the game',
  ACTOR_RESPAWN: () => 'You are back',
  ACTOR_DOWNED: () => 'You went down',
  ACTOR_DEAD: () => 'You died',
  ACTOR_ENTER_SEAT: (seat) => `You sat down in ${seat ? `the ${seat}` : 'a seat'}`,
  ACTOR_LEAVE_SEAT: () => 'You left your seat',
};

function follow(event, health, at) {
  const kind = word(event, 'GAME_EVENT_TYPE');
  if (!EVENTS[kind]) return;
  if (/DOWNED|DEAD/.test(kind)) you.down = { lowest: health ?? 0 };
  else if (kind !== 'ACTOR_LEAVE_SEAT') you.down = null;
  const isBad = you.down !== null;
  you.log = [{ at, text: EVENTS[kind](ship(you.frame)?.name), isBad }, ...you.log].slice(0, LOG_LENGTH);
}

export const isDown = () => you.down !== null || ratio(you.frame?.actor?.vitals?.health) === 0;

/** The name and class of the ship you are in, or were in last. It decides which buttons come first. */
export function shipName() {
  const { name = '', class_name = '' } = ship(you.frame) ?? you.last ?? {};
  return `${name} ${class_name}`;
}

/** Your ship while you sit in it, your body while you walk or float. */
export function naturalView() {
  const isOut = /ON_FOOT|EVA/.test(you.frame?.actor?.state?.locomotion ?? '');
  return you.frame && (isOut || !ship(you.frame)) ? 'body' : 'ship';
}

/**
 * Why the buttons can't work, or null. `say` is the one thing to do about it, `tap` answers a tap, and `more` is behind
 * Help. When it `isSoft`, a tap still goes to the game, which then says no by itself.
 */
export function obstacle() {
  const { app, game } = live;
  if (app === 'wrong_key') {
    return {
      say: 'This link doesn’t fit any more. Copy a new one from the app’s tray menu.',
      tap: 'this link doesn’t fit any more.',
      more:
        'Right-click the CML Companion icon next to the clock, and copy the Edge screen again: the code for iCUE’s ' +
        'iFrame widget, or the link for a browser.',
    };
  }
  if (app !== 'on' && isRelayed) {
    return {
      say: app === 'starting' ? 'Connecting to your PC…' : 'Your PC isn’t connected.',
      tap: 'your PC isn’t connected.',
      more:
        'On your gaming PC, start CML Companion. In its tray menu, Edge screen through cml.tools must be ticked, and ' +
        'sharing must not be paused. If that is so, copy the link again: it is a new one each time you tick it.',
    };
  }
  if (app !== 'on') {
    return {
      say: app === 'starting' ? 'Waiting for CML Companion on this PC.' : 'CML Companion on this PC isn’t answering.',
      tap: 'the app isn’t answering.',
      more: 'Start CML Companion, and turn on Edge screen on this PC in its tray menu.',
    };
  }
  if (game === 'off' || game === 'refused') {
    return {
      say: 'Enter the game passphrase in CML Companion.',
      tap: 'the app can’t reach the game.',
      more:
        game === 'off'
          ? 'CML Companion is running, but it isn’t reading the game. Enter the game passphrase from its tray menu.'
          : 'The game refused the passphrase. Enter it again from the app’s tray menu.',
    };
  }
  if (game === 'waiting') {
    return {
      say: 'Start Star Citizen with Game Telemetry on.',
      tap: 'the game isn’t running.',
      more: 'You find Game Telemetry in the options of Star Citizen.',
    };
  }
  if (!live.frame) {
    return { say: 'Waiting for the first readings from the game.', tap: 'no readings from the game yet.' };
  }
  if (!live.actions.size) {
    return {
      say: 'In the game options, set Game Telemetry Actions to Yes.',
      tap: 'the game option for buttons is off.',
      more: 'The buttons light up by themselves after that, or after a restart of the game.',
    };
  }
  if (live.frame.game?.menu_open) {
    return {
      say: 'Close the menu in the game first.',
      isSoft: true,
      more: 'The game takes no buttons while one of its menus is open. A few still work, like mobiGlas.',
    };
  }
  const state = live.frame.game?.state;
  if (state && state !== 'GAME_STATE_IN_GAME') {
    return {
      say: 'Get into the game world first.',
      isSoft: true,
      more: 'Most buttons work only once you’re in the game world.',
    };
  }
  return null;
}
