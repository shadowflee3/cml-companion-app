// Draws the app's window. The app sends what to show (`view` in linux/mod.rs), and gets back what the member chose.
'use strict';
const place = (id) => document.getElementById(id);
const wait = (ms) => new Promise((done) => setTimeout(done, ms));
let key = '', drawnPanel = '';

/** An element with a text in it. The text is never read as HTML. */
function make(tag, text = '', look = '') {
  const element = document.createElement(tag);
  element.textContent = text;
  if (look) element.className = look;
  return element;
}
function button(text, onClick, look = '') {
  const element = make('button', text, look);
  element.type = 'button';
  element.addEventListener('click', onClick);
  return element;
}
const row = (...elements) => {
  const element = make('div', '', 'row');
  element.append(...elements);
  return element;
};
const send = (path, body = '') =>
  fetch(path, { method: 'POST', headers: { 'x-cml-key': key }, body }).catch(() => {});

const panels = {
  pair({ page, code, url, paired, problem }) {
    if (paired) return [make('h2', 'This PC is paired'), make('p', `Paired as ${paired}.`), row(button('Continue', () => send('/yes'), 'main'))];
    const steps = make('ol');
    steps.append(make('li', `Press Open ${page} and sign in with Discord.`), make('li', 'Type the code below, tick the box and press Pair this PC.'));
    const open = button(`Open ${page}`, () => window.open(url, '_blank', 'noopener'), 'main');
    open.disabled = !url;
    const parts = [make('h2', 'Link this PC to your CML.tools account'), steps, make('div', code || '…', 'code')];
    if (problem) parts.push(make('p', problem, 'problem'), row(button('Try again', () => send('/yes'), 'main'), button('Close', () => send('/no'))));
    else parts.push(make('p', code ? 'Waiting for you to enter the code on CML.tools. The code works for 10 minutes.' : 'Asking the site for a pairing code…'), row(open, button('Close', () => send('/no'))));
    return parts;
  },
  passphrase({ problem }) {
    const form = make('form');
    const input = make('input');
    // Not a sign-in, so the browser has no reason to offer to save it.
    Object.assign(input, { type: 'password', autocomplete: 'off', id: 'passphrase', spellcheck: false });
    const label = make('label', 'Game Telemetry passphrase');
    label.htmlFor = 'passphrase';
    const go = make('button', 'Start sharing', 'main');
    form.append(label, input, make('p', problem, 'problem'), row(go, button('Cancel', () => send('/no'))));
    form.addEventListener('submit', (event) => {
      event.preventDefault();
      send('/passphrase', input.value);
      input.value = '';
    });
    return [
      make('h2', 'Paste your Game Telemetry passphrase'),
      make('p', 'In Star Citizen: Options > Comms, FOIP, VR & Head Tracking > Game Telemetry Passphrase'),
      make('p', "It is saved in your desktop's keyring, and never sent to CML.tools. Without a keyring, the app asks again at each start."),
      form,
    ];
  },
  question({ text, yes }) {
    const [title, ...rest] = text.split('\n\n');
    return [make('h2', title), ...rest.map((part) => make('p', part)), row(button(yes, () => send('/yes'), 'main'), button('Cancel', () => send('/no')))];
  },
  edge({ link }) {
    const input = make('input');
    Object.assign(input, { readOnly: true, value: link || '' });
    input.setAttribute('aria-label', 'Edge screen link');
    const copy = button('Copy link', async () => {
      await navigator.clipboard.writeText(link);
      copy.textContent = 'Copied';
    }, 'main');
    return [
      make('h2', 'Your Edge screen link'),
      make('p', 'Open it in a browser, on the screen where you want it. For the buttons, set Game Telemetry Actions to Yes in the game options. Whoever has this link can see your readings and press your buttons, so keep it to yourself.'),
      input,
      row(copy, button('Done', () => send('/no'))),
    ];
  },
};

function draw({ mood, items, panel, message, tray }) {
  // The first lines, up to the first gap, say how things are. The rest are choices.
  const gap = items.findIndex((item) => !item.text);
  const [name, ...lines] = items.slice(0, gap);
  place('name').textContent = name.text;
  place('status').className = mood;
  place('status').replaceChildren(...lines.map((line) => make('p', line.text)));

  const focused = document.activeElement?.dataset?.do;
  place('menu').replaceChildren(...items.slice(gap + 1).map((item) => {
    if (!item.text) return make('div', '', 'space');
    if (!item.do) return make('p', item.text);
    const element = button(item.text, () => send('/do', JSON.stringify(item.do)));
    element.dataset.do = item.do;
    if ('on' in item) {
      element.setAttribute('aria-pressed', item.on);
      element.classList.toggle('on', item.on);
      element.append(make('span', item.on ? 'On' : 'Off', 'state'));
    }
    return element;
  }));
  if (focused) document.querySelector(`[data-do="${focused}"]`)?.focus();

  place('message').hidden = !message;
  if (message) place('message').replaceChildren(make('h2', message.title), make('p', message.text));

  // Only when it changes, so that a text that is being typed stays.
  const wanted = JSON.stringify(panel);
  if (wanted !== drawnPanel) {
    drawnPanel = wanted;
    place('panel').hidden = !panel;
    place('panel').replaceChildren(...(panel ? panels[panel.kind](panel) : []));
    place('panel').querySelector('input:not([readonly]), button.main')?.focus();
  }
  place('note').textContent = tray
    ? 'You can close this page. CML Companion keeps running in the tray.'
    : 'You can close this page. CML Companion keeps running. To see this page again, open CML Companion from your apps.';
}

function over(text) {
  for (const id of ['panel', 'message', 'status', 'menu']) place(id).hidden = true;
  place('note').textContent = text;
}

/** The address holds a key that works once. It is traded for the one that this window keeps. */
async function getKey() {
  const first = location.hash.slice(1);
  if (first) {
    history.replaceState(null, '', '/');
    const answer = await fetch('/key', { method: 'POST', headers: { 'x-cml-key': first } });
    if (answer.ok) sessionStorage.setItem('key', (await answer.json()).key);
  }
  key = sessionStorage.getItem('key') || '';
}

async function follow() {
  const answer = await fetch('/view', { headers: { 'x-cml-key': key } });
  if (!answer.ok) return false;
  const reader = answer.body.pipeThrough(new TextDecoderStream()).getReader();
  let text = '';
  for (;;) {
    const { done, value } = await reader.read();
    if (done) return true;
    text += value;
    const lines = text.split('\n');
    text = lines.pop();
    for (const line of lines) if (line) draw(JSON.parse(line));
  }
}

async function run() {
  try {
    await getKey();
    // The stream ends when the app closes, or when a newer window is open. Asking again tells which.
    while (await follow()) await wait(500);
    over('This page is an old one. Open CML Companion from the tray or from your apps.');
  } catch {
    over('CML Companion is closed. To start it again, open it from your apps.');
  }
}
addEventListener('hashchange', () => location.reload());
run();
