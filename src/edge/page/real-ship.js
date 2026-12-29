// RSI's own model of your ship from their Fan Kit, beside our drawing, and the panel where you load the kit from your
// PC (models.js). The kit's rules: the model stays as it is, with the community logo and RSI's notice at it, and it
// isn't sold or passed on. So labels, colors and markers are only on our drawing.
import { h } from './dom.js';
import { broken, stage } from './hologram.js';
import { load, match, modelFor, models, nameOf, readKept, removeAll, shapeOf, turnModel } from './models.js';
import { PlainDrawing } from './plain.js';
import { chip, row, rows, update } from './ui.js';

const NOTICE =
  'This site is not endorsed by or affiliated with the Cloud Imperium or Roberts Space Industries group of ' +
  'companies. All game content and materials are copyright Cloud Imperium Rights LLC and Cloud Imperium Rights Ltd.. ' +
  'Star Citizen®, Squadron 42®, Roberts Space Industries®, and Cloud Imperium® are registered trademarks of ' +
  'Cloud Imperium Rights LLC. All rights reserved.';

let model = null;

/** Null when there is no model for this ship. `turntable` is the one of our drawing, so both turn together. */
export function realShip(layout, turntable) {
  readKept();
  const found = modelFor(layout);
  const ship = found && shapeOf(found.item);
  if (!ship) return null;
  model ??= stage('model', { Drawing: PlainDrawing, turntable, onBroken: broken });
  const name = nameOf(found.item.file);
  const logo = models.logo
    ? h('img', { class: 'logo', src: models.logo, alt: 'Made by the Community' })
    : h('b', { class: 'logo' }, 'Made by the Community');
  return h(
    'figure',
    { class: 'real', key: 'real' },
    h('p', null, h('b', null, `RSI’s model of the ${name}.`), found.how === 'variant' && otherVersion(layout)),
    h('div', { class: 'real-box' }, model.describe({ ship }, { 'aria-label': `RSI’s model of the ${name}` }), logo),
    h('figcaption', null, `${NOTICE} Official site: robertsspaceindustries.com`),
  );
}

const otherVersion = (layout) =>
  h('b', { class: 'warn' }, ` Your ${layout.name} has the same size, but can look different.`);

// ---- Loading the kit ----

let isOpen = false;
export const isLoaderOpen = () => isOpen;
export function openLoader() {
  isOpen = true;
  update();
}
export function closeLoader() {
  isOpen = false;
  update();
}

const steps = () =>
  h(
    'ol',
    null,
    h('li', null, 'On this PC, open ', h('b', null, 'robertsspaceindustries.com/en/fankit'), ' in your browser.'),
    h('li', null, 'Sign in, accept the terms and download the Fan Kit.'),
    h('li', null, 'Choose the zip here. You don’t need to unpack it.'),
  );

/** The button and the file field behind it. */
function zipField() {
  const { busy, items } = models;
  const take = ({ target }) => {
    if (target.files[0]) load(target.files[0]);
    target.value = '';
  };
  return h(
    'label',
    { class: `file ${busy ? 'busy' : ''}` },
    busy ? 'Reading…' : items.length ? 'Load a newer zip' : 'Choose the zip',
    h('input', { type: 'file', accept: '.zip', disabled: busy !== null, onchange: take }),
  );
}

function list(layout) {
  const { items } = models;
  if (!items.length) return null;
  const count = items.length === 1 ? '1 ship' : `${items.length} ships`;
  const isHere = models.busy || items.some((item) => match(item, layout));
  const how = { exact: 'Your ship', variant: 'Same size' };
  return h(
    'div',
    null,
    h('h3', null, isHere ? count : `${count}. None of them is the ${layout.name}, so you only see the blue drawing.`),
    rows(...items.map((item) => row(nameOf(item.file), how[match(item, layout)] ?? ' ', 'good'))),
    chip('Remove all models', removeAll),
  );
}

export function loaderPanel(layout) {
  readKept();
  const mine = modelFor(layout)?.item;
  return [
    h('div', { class: 'ends' }, h('h2', { class: 'big' }, 'Official ship models'), chip('Close', closeLoader)),
    h(
      'div',
      { class: 'scroll stack', key: 'loader' },
      mine &&
        h(
          'div',
          { class: 'chips' },
          h('p', null, 'Wrong way round?'),
          chip('Swap nose and tail', () => turnModel(mine, 'round')),
          chip('Roll', () => turnModel(mine, 'roll')),
        ),
      !models.items.length && steps(),
      zipField(),
      h('p', { class: 'lead', role: 'status' }, models.busy ?? models.note),
      h('p', { class: 'small muted' }, 'The models stay in this browser on this PC. Nothing is sent to anyone.'),
      !models.isKept &&
        h('p', { class: 'small muted' }, 'This browser can’t keep them, so you’d load them again next time.'),
      list(layout),
    ),
  ];
}
