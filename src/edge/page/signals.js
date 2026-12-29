// Lag, hits and landing on the screen. What they say is worked out in flight.js.
import { h } from './dom.js';
import { TOUCHDOWNS, alongScale, hitText, touchdown } from './flight.js';
import { openWindow, quiet, trail } from './ui.js';
import { you } from './you.js';

const LEVELS = ['good', 'warn', 'bad'];
/** The top of each line, unless the numbers go higher. */
const TOPS = { pc: 60, connection: 100, server: 30 };

/** The answer first, then the three places that lag can come from, each with its last minute. */
export function lagCard() {
  const { lag } = you;
  if (!lag) {
    return quiet(
      'Turn on ',
      h('b', null, 'Game Telemetry Debug Info'),
      ' in the game options, and this says if lag is your PC, your connection or the server.',
    );
  }
  return h(
    'div',
    { class: 'lag' },
    h('p', { class: `lead ${LEVELS[lag.level]}`, role: 'status' }, lag.title),
    lag.rows.map(({ key, name, level, value, note, trail: past }) =>
      h(
        'div',
        { class: 'lag-row' },
        h('span', null, name),
        h('b', { class: level ? LEVELS[level] : '' }, value),
        h('span', { class: 'small muted' }, note),
        trail(past, { to: Math.max(TOPS[key], ...past), length: 60, look: LEVELS[level] }),
      ),
    ),
  );
}

/** Under the tabs, whatever is open. A tap shows the whole answer. */
export function lagButton() {
  const { lag } = you;
  if (!lag) return null;
  const more = () =>
    openWindow(() => ({
      title: 'You or the server?',
      note: 'The last minute, from the game’s own numbers',
      body: lagCard(),
    }));
  return h(
    'button',
    { type: 'button', class: `lag-button ${LEVELS[lag.level]}`, 'aria-label': `Lag: ${lag.title}`, onclick: more },
    lag.short,
  );
}

/** A red edge on the side of the screen that the hit came from: the top for the front, the bottom for the back. */
export const hitEdges = () =>
  (you.flight.hit?.sides ?? []).map((side) => h('div', { class: `hit-edge ${side}`, 'aria-hidden': 'true' }));

/** Lies over the line under the ship's name. It takes no room, so no button moves away under a finger. */
export const hitBanner = () => you.flight.hit && h('p', { class: 'hit', role: 'status' }, hitText(you.flight.hit));

export function landingMeter() {
  const { landing, landed } = you.flight;
  if (!landing && !landed) return null;
  const { fall } = landing ?? landed;
  const now = touchdown(fall);
  return h(
    'div',
    { class: 'card landing', role: 'status' },
    h('p', { class: 'small muted' }, landing ? 'If you touch down now' : 'You landed'),
    h(
      'p',
      { class: 'ends' },
      h('b', { class: `big ${LEVELS[now.level]}` }, now.name),
      h('span', null, h('b', null, fall.toFixed(1)), h('span', { class: 'small muted' }, ' m/s')),
    ),
    h(
      'div',
      { class: 'scale', 'aria-hidden': 'true' },
      h('i', { class: 'scale-now', style: { left: `${alongScale(fall) * 100}%` } }),
      TOUCHDOWNS.map((step) => h('i', { class: `${LEVELS[step.level]} ${step === now ? 'now' : ''}` })),
    ),
    landing &&
      h('p', null, h('b', null, `${Math.round(landing.height)} m`), h('span', { class: 'muted' }, toGo(landing))),
    landing?.gearIsIn && h('p', { class: 'alarm' }, 'Landing gear is in'),
  );
}

function toGo({ seconds }) {
  return seconds !== null && seconds < 120 ? ` up, about ${Math.max(1, Math.round(seconds))} s to go` : ' up';
}
