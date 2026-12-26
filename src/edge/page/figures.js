// The two pictures of you: a body that fills up with your health, and a ship inside its shields. The game says how much
// health and hull there is, not where the damage sits, so neither shows a damaged part.
import { h } from './dom.js';
import { FACE_NAMES, percent } from './frame.js';
import { tone } from './ui.js';

const BODY =
  'M60 6a15 15 0 1 1 0 30a15 15 0 1 1 0-30zM53 40h14l3 5c10 1 19 4 22 13l11 40c2 7-7 10-10 3L82 72l-2 40l3 46' +
  'c2 22 0 44-3 62c-1 7-13 7-14 0l-4-84h-4l-4 84c-1 7-13 7-14 0c-3-18-5-40-3-62l3-46l-2-40L27 101' +
  'c-3 7-12 4-10-3l11-40c3-9 12-12 22-13z';

/** Fills from the feet up. */
export function body(health, isDown) {
  const known = isDown ? 0 : percent(health);
  const top = 6 + 220 * (1 - (known ?? 0) / 100);
  const label = isDown ? 'You are down' : known === null ? 'Your body' : `Your health, ${known}%`;
  return h(
    'svg',
    { viewBox: '0 0 120 232', role: 'img', 'aria-label': label, class: `body ${isDown ? 'bad' : tone(health)}` },
    h('defs', null, h('clipPath', { id: 'body-shape' }, h('path', { d: BODY }))),
    h('path', { d: BODY, class: 'body-back' }),
    h(
      'g',
      { 'clip-path': 'url(#body-shape)', class: 'body-level' },
      h('rect', { x: 0, y: top, width: 120, height: 232 - top }),
    ),
    h('path', { d: BODY, class: 'body-line' }),
  );
}

/** A ship of no kind in particular, for those that have no hologram. */
const SHIP =
  'M100 42l12 14l5 32l27 16l7 34l-20 4l-8-10l-5 24h-36l-5-24l-8 10l-20-4l7-34l27-16l5-32z' +
  'M92 60h16l3 16h-22zM88 86h24v44h-24zM66 112v18M134 112v18';

/** Where each shield side is on the ring: its middle and half its width in degrees, and the place of its number. */
const FACES = {
  1: [[0, 178, 100, 4]],
  2: [[0, 82, 100, 4], [180, 82, 100, 206]],
  4: [[0, 38, 100, 4], [180, 38, 100, 206], [270, 38, -10, 104], [90, 38, 210, 104]],
};

const RADIUS = 86;
function arc(middle, half) {
  const point = (degrees) => {
    const angle = (degrees * Math.PI) / 180;
    return `${(100 + RADIUS * Math.sin(angle)).toFixed(1)} ${(100 - RADIUS * Math.cos(angle)).toFixed(1)}`;
  };
  return `M${point(middle - half)}A${RADIUS} ${RADIUS} 0 ${half > 90 ? 1 : 0} 1 ${point(middle + half)}`;
}

/** `struck` holds the names of the sides that were just hit. `isEmpty`: only the shields, for a hologram inside. */
export function shipRing({ hull, faces, struck = [], isHit = false, isEmpty = false }) {
  const names = FACE_NAMES[faces?.length] ?? [];
  const known = percent(hull);
  const label = [
    `Hull ${known === null ? 'not known' : `${known}%`}`,
    ...names.map((name, i) => `shield ${name} ${percent(faces[i])}%`),
  ].join(', ');
  return h(
    'svg',
    { viewBox: '-28 -8 256 216', role: 'img', 'aria-label': label, class: 'ring' },
    !names.length && h('circle', { cx: 100, cy: 100, r: RADIUS, class: 'ring-none' }),
    names.map((name, i) => {
      const [middle, half, x, y] = FACES[faces.length][i];
      const isStruck = struck.includes(name);
      return h(
        'g',
        { class: isStruck ? 'bad struck' : tone(faces[i]) },
        h('path', { d: arc(middle, half), class: 'ring-back' }),
        faces[i] > 0 && h('path', { d: arc(middle, Math.max(1, half * faces[i])), class: 'ring-level' }),
        h('text', { x, y }, `${percent(faces[i])}%`),
      );
    }),
    !isEmpty && h('path', { d: SHIP, class: `ring-ship ${isHit ? 'bad' : tone(hull)}` }),
  );
}
