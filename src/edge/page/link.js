// The way between this page and CML Companion, which serves it on this PC. The page talks to nothing else: the browser
// blocks every other address (see `policy` in http.rs).

const headers = () => ({ 'x-cml-key': location.hash.slice(1) });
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

/** One line of JSON is one reading. The app keeps the connection open until it closes or the page is hidden. */
async function read(onLine) {
  const stop = new AbortController();
  const hidden = () => document.hidden && stop.abort();
  document.addEventListener('visibilitychange', hidden);
  try {
    const answer = await fetch('/live', { headers: headers(), signal: stop.signal });
    if (answer.status === 401) {
      Object.assign(live, EMPTY, { app: 'wrong_key' });
      return;
    }
    const reader = answer.body.pipeThrough(new TextDecoderStream()).getReader();
    let text = '';
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      text += value;
      const lines = text.split('\n');
      text = lines.pop();
      for (const line of lines) onLine(JSON.parse(line));
    }
    Object.assign(live, EMPTY, { app: 'closed' });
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
    return (await send('/press', { action, hold })).status;
  } catch {
    return 'no_answer';
  } finally {
    isPressing = false;
  }
}

/** The org's op, ships and people, from cml.tools through the app. `{ message }` when there is nothing to show. */
export async function org() {
  const answer = await fetch('/org', { headers: headers() });
  return answer.json();
}

/** "I'm on it" for a call for help, or taking that back. True when cml.tools took it. */
export async function answerCall(call) {
  const action = call.mine ? 'leave' : 'claim';
  return (await send('/org', { action, pids: call.pids, kind: call.kind })).ok === true;
}

/** The browser knows if somebody just touched the screen. So nothing on this page can do these by itself. */
async function onTap(path, body) {
  if (!navigator.userActivation?.isActive) return { status: 'no_touch' };
  try {
    return await send(path, body);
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

async function send(path, body) {
  const answer = await fetch(path, {
    method: 'POST',
    headers: { ...headers(), 'content-type': 'application/json' },
    body: JSON.stringify(body),
    signal: AbortSignal.timeout?.(30000),
  });
  return answer.json();
}
