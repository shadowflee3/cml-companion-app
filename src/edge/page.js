// The small page that the app itself serves on this PC. It shows the CML.tools side screen in a frame, and is the only
// thing between that page and the game:
// - live ship data goes from the app to the frame;
// - a button press goes from the frame to the app, one at a time, and only just after a real touch, click or key.
'use strict';
const key = location.hash.slice(1);
const note = document.getElementById('note'), frame = document.getElementById('page');
const headers = { 'x-cml-key': key };
const wait = (ms) => new Promise((done) => setTimeout(done, ms));
let site = '', refused = '', viewKey = '', ready = false, busy = false;

function say(text) {
  note.textContent = text;
  note.hidden = !text;
  frame.hidden = !!text;
}
function tell(message) {
  if (ready) frame.contentWindow.postMessage(message, site);
}

async function open() {
  for (;;) {
    try {
      const answer = await fetch('/site' + (refused && '?refused=' + refused), { headers });
      const { url, message } = await answer.json();
      if (url) {
        site = new URL(url).origin;
        viewKey = new URL(url).hash.slice(-12);
        frame.src = url;
        say('');
        return;
      }
      say(message);
      // A wrong key stays wrong.
      if (answer.status === 401) return;
    } catch {
      say('CML Companion is not running. Start it, and this page goes on by itself.');
    }
    await wait(5000);
  }
}

// One line of JSON for each reading. The app keeps the connection open and sends a few a second.
async function live() {
  for (;;) {
    if (ready && !document.hidden) {
      const stop = new AbortController();
      const hidden = () => document.hidden && stop.abort();
      document.addEventListener('visibilitychange', hidden);
      try {
        const answer = await fetch('/live', { headers, signal: stop.signal });
        const reader = answer.body.pipeThrough(new TextDecoderStream()).getReader();
        let text = '';
        for (;;) {
          const { done, value } = await reader.read();
          if (done) break;
          text += value;
          const lines = text.split('\n');
          text = lines.pop();
          for (const line of lines) if (line) tell({ cml: 'live', data: JSON.parse(line) });
        }
      } catch {}
      document.removeEventListener('visibilitychange', hidden);
      if (!document.hidden) tell({ cml: 'live', data: null });
    }
    await wait(1000);
  }
}

async function press({ id, action, hold }) {
  let status = 'failed';
  // Only just after the player touched the screen: a page that is only drawing data can't press anything.
  if (!navigator.userActivation || !navigator.userActivation.isActive) status = 'no_touch';
  else if (busy) status = 'rate_limited';
  else {
    busy = true;
    try {
      const body = JSON.stringify({ action, hold });
      const answer = await fetch('/press', { method: 'POST', headers: { ...headers, 'content-type': 'application/json' }, body });
      status = (await answer.json()).status;
    } catch {}
    busy = false;
  }
  tell({ cml: 'pressed', id, status });
}

addEventListener('message', (event) => {
  if (event.source !== frame.contentWindow || event.origin !== site || !event.data) return;
  if (event.data.cml === 'hello') {
    ready = true;
    tell({ cml: 'welcome' });
  } else if (event.data.cml === 'press') press(event.data);
  // The site doesn't know the link any more, for example after the site or the app restarted: get a new one.
  else if (event.data.cml === 'again') {
    ready = false;
    refused = viewKey;
    wait(3000).then(open);
  }
});
addEventListener('hashchange', () => location.reload());
open();
live();
