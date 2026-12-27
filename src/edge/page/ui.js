// The small pieces that every tab is made of. Sizes are in em, because the text grows with the screen (style.css).
import { h } from './dom.js';
import { percent } from './frame.js';

let redraw = () => {};
let isAsked = false;

/** Says how the whole page is drawn. */
export function drawWith(draw) {
  redraw = draw;
  update();
}

/** Asks for the page to be drawn again, once, however often this is called before that. */
export function update() {
  if (isAsked) return;
  isAsked = true;
  requestAnimationFrame(() => {
    isAsked = false;
    redraw();
  });
}

/** What you choose on this screen stays in this browser. One that keeps nothing forgets it when the page closes. */
const chosen = new Map();
export function recall(name, otherwise) {
  if (!chosen.has(name)) {
    let kept = null;
    try {
      kept = JSON.parse(localStorage.getItem(name));
    } catch {
      // Nothing to read.
    }
    chosen.set(name, kept ?? otherwise);
  }
  return chosen.get(name);
}
export function choose(name, value) {
  chosen.set(name, value);
  try {
    localStorage.setItem(name, JSON.stringify(value));
  } catch {
    // This browser keeps nothing.
  }
  update();
}

export const panel = ({ label, title, note, look = '', key }, ...content) =>
  h(
    'section',
    { class: `panel ${look}`, 'aria-label': label ?? title, key },
    title && h('div', { class: 'panel-head' }, h('h2', null, title), note && h('span', { class: 'small muted' }, note)),
    ...content,
  );

export const quiet = (...text) => h('p', { class: 'muted' }, ...text);

/** How worried a level from 0 to 1 looks. */
export const tone = (value) => (value === null ? 'unknown' : value < 0.3 ? 'bad' : value < 0.6 ? 'warn' : 'fine');

export function bar(label, value) {
  const known = percent(value);
  const words = known === null ? '—' : `${known}%`;
  return h(
    'div',
    { class: `bar ${tone(known === null ? null : value)}` },
    h('div', { class: 'ends' }, h('span', { class: 'muted' }, label), h('b', null, words)),
    h('div', { class: 'bar-back' }, h('i', { style: { width: `${Math.min(100, known ?? 0)}%` } })),
  );
}

/** A name with its value. Nothing without a value. */
export function row(name, value, look = '') {
  if (value === null || value === undefined || value === '') return null;
  return h('div', { class: 'row' }, h('span', { class: 'muted' }, name), h('b', { class: look }, value));
}
export const rows = (...list) => h('div', { class: 'rows' }, ...list);

export const chip = (text, onclick, { look = '', ...more } = {}) =>
  h('button', { type: 'button', class: `chip ${look}`, onclick, ...more }, text);

/** One of a few: `choices` holds [value, text, isUrgent]. */
export const pick = (label, choices, now, set) =>
  h(
    'div',
    { class: 'pick', role: 'group', 'aria-label': label },
    choices.map(([value, text, isUrgent]) =>
      h(
        'button',
        {
          type: 'button',
          class: isUrgent && value !== now ? 'urgent' : '',
          'aria-pressed': String(value === now),
          onclick: () => set(value),
        },
        text,
      ),
    ),
  );

const ICONS = {
  op: 'M5 21V4h13l-3 4.5L18 13H7',
  ship: 'M12 3l3 8 6 5v2l-6-1.5V19l2 2H7l2-2v-2.5L3 18v-2l6-5z',
  map: 'M9 4L3 6.500v13.500l6-2.500 6 2.500 6-2.500V4l-6 2.500zM9 4v13.500M15 6.500V20',
  people:
    'M9 11a3.5 3.5 0 100-7 3.5 3.5 0 000 7zM2.5 20c.5-4 3-6 6.5-6s6 2 6.5 6M16 4.5a3.5 3.5 0 010 6.5' +
    'M18 14.5c2 .8 3.2 2.6 3.5 5.5',
  info: 'M8 6h12M8 12h12M8 18h12M4 6h.01M4 12h.01M4 18h.01',
  close: 'M6 6l12 12M18 6L6 18',
};
export const icon = (name) =>
  h('svg', { viewBox: '0 0 24 24', class: 'icon', 'aria-hidden': 'true' }, h('path', { d: ICONS[name] }));

/** A line through the newest values, the last one at the right edge. */
export function trail(values, { from = 0, to, length, look = '' }) {
  if (values.length < 2) return null;
  const step = 120 / (length - 1);
  const x = (i) => 120 - (values.length - 1 - i) * step;
  const y = (value) => 21 - ((value - from) / (to - from)) * 20;
  const points = values.map((value, i) => `${x(i).toFixed(1)},${y(value).toFixed(1)}`).join(' ');
  return h(
    'svg',
    { viewBox: '0 0 120 22', class: `trail ${look}`, preserveAspectRatio: 'none', 'aria-hidden': 'true' },
    h('polyline', { points }),
  );
}

// ---- One window at a time over the page ----

let shown = null;

/** `describe` gives { title, note, body }, anew for every reading. */
export function openWindow(describe) {
  shown = describe;
  update();
}
export function closeWindow() {
  shown = null;
  update();
}
export function openedWindow() {
  if (!shown) return null;
  const { title, note, body } = shown();
  // The window itself is only hit beside its content, so that is a tap next to it.
  const beside = (event) => event.target === event.currentTarget && closeWindow();
  return h(
    'dialog',
    { key: 'window', 'aria-label': title, onclose: closeWindow, onclick: beside, made: (node) => node.showModal() },
    h(
      'div',
      { class: 'window' },
      h(
        'div',
        { class: 'window-head' },
        h('div', null, h('h2', { class: 'big' }, title), note && h('p', { class: 'muted' }, note)),
        h('button', { type: 'button', class: 'close', onclick: closeWindow }, icon('close'), 'Close'),
      ),
      body,
    ),
  );
}

export const help = (title, ...body) =>
  chip('Help', () => openWindow(() => ({ title, body })), { look: 'outline' });
