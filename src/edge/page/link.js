// The way between this page and CML Companion. The app serves the page on this PC (`here`), or the page comes from
// cml.tools and everything goes through there, sealed (relay.js). The page talks to nothing else: the browser blocks every
// other address (see `POLICY` in page.rs).
import { eachLine, relayed } from './relay.js';

const key = location.hash.slice(1);
const headers = { 'x-cml-key': key };

const here = {
  /** Calls `onReading` for each reading, until the connection ends. One line of JSON is one reading. */
  async readings(onReading, signal) {
    const answer = await fetch('/live', { headers, signal });
    if (answer.status === 401) return 'wrong_key';
    await eachLine(answer, (line) => onReading(JSON.parse(line)));
    return null;
  },
  /** Asks the app something, or to do something when there is a `body`. */
  async ask(path, body) {
    const post = body && {
      method: 'POST',
      headers: { ...headers, 'content-type': 'application/json' },
      body: JSON.stringify(body),
      signal: AbortSignal.timeout?.(30000),
    };
    return (await fetch(path, post ?? { headers })).json();
  },
};

/** The app serves the page at the start of its address, and cml.tools at /edge. */
export const isRelayed = location.pathname?.startsWith('/edge') ?? false;
const way = isRelayed ? relayed(key) : here;

const wait = (ms) => new Promise((done) => setTimeout(done, ms));

/**
 * `app` is starting, on, closed, or wrong_key, and `visit` counts how often the page reached it. `can_type` says whether
 * the app can type into the game's chat. The rest is the newest reading, or empty.
 */
export const live = {
  app: 'starting', visit: 0, game: 'off', frame: null, contract: null, actions: new Set(), can_type: false,
};

const EMPTY = { game: 'off', frame: null, contract: null };

/** Follows the game. Calls `onReading` with the game's events since the last call, about five times a second. */
export async function follow(onReading) {
  for (;;) {
    if (!document.hidden) {
      await read((reading) => {
        const { events = [], actions, ...rest } = reading;
        Object.assign(live, rest, { app: 'on' }, actions && { actions: new Set(actions) });
        onReading(events);
      });
      onReading([]);
    }
    await wait(1000);
  }
}

/** Gets readings until the app closes or the page is hidden. */
async function read(onReading) {
  const stop = new AbortController();
  const hidden = () => document.hidden && stop.abort();
  document.addEventListener('visibilitychange', hidden);
  let isFirst = true;
  const take = (reading) => {
    if (isFirst) live.visit++;
    isFirst = false;
    onReading(reading);
  };
  try {
    const problem = await way.readings(take, stop.signal);
    Object.assign(live, EMPTY, { app: problem ?? 'closed' });
  } catch {
    if (!document.hidden) Object.assign(live, EMPTY, { app: 'closed' });
  } finally {
    document.removeEventListener('visibilitychange', hidden);
  }
}

let isPressing = false;

/** One touch, one action in the game. Gives one word, which `ANSWERS` in controls.js puts into a sentence. */
export async function press(action, hold) {
  // The browser knows if somebody just touched the screen. So nothing on this page can press a button by itself.
  if (!navigator.userActivation?.isActive) return 'no_touch';
  if (isPressing) return 'rate_limited';
  isPressing = true;
  try {
    return (await way.ask('/press', { action, hold })).status;
  } catch {
    return 'no_answer';
  } finally {
    isPressing = false;
  }
}

/** The org's op, ships and people, from cml.tools through the app. `{ message }` when there is nothing to show. */
export const org = () => way.ask('/org');

/** "I'm on it" for a call for help, or taking that back. True when cml.tools took it. */
export async function answerCall(call) {
  const action = call.mine ? 'leave' : 'claim';
  return (await way.ask('/org', { action, pids: call.pids, kind: call.kind })).ok === true;
}

/** The browser knows if somebody just touched the screen. So nothing on this page can do these by itself. */
async function onTap(path, body) {
  if (!navigator.userActivation?.isActive) return { status: 'no_touch' };
  try {
    return await way.ask(path, body);
  } catch {
    return { status: 'no_answer' };
  }
}

/**
 * `send` sends your exact spot to cml.tools, `check` only gives it to this page, and `end` says that you are fine.
 * `text` is the game's answer that you pasted. Without it, the app asks the game (src/chat).
 */
export const tapSpot = (what, text) => onTap('/spot', { what, text });
export const reportDanger = (kind) => onTap('/danger', { kind });
export const endDanger = (id) => onTap('/danger', { end: id });

/**
 * The names of the ship models in the folder that you picked in the tray menu. Empty when you picked none. Those files
 * never leave your PC, so there are none on a page from cml.tools.
 */
export async function folderNames() {
  return isRelayed ? [] : (await way.ask('/folder')).names ?? [];
}

export async function folderModel(name) {
  const answer = await fetch(`/folder/${name}`, { headers });
  if (!answer.ok) throw new Error('The app can’t use this model.');
  return answer.arrayBuffer();
}
