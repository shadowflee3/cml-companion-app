// The page itself: five tabs, and whatever is open. link.js brings the readings, and each one draws the page anew.
import { draw, h } from './dom.js';
import { follow, live } from './link.js';
import { myShip } from './my-ship.js';
import { askForNews, calls, infoTab, newsAge, opTab, peopleTab } from './org.js';
import { hitEdges, lagButton } from './signals.js';
import { mapTab } from './star-map.js';
import { choose, drawWith, icon, openedWindow, recall, update } from './ui.js';
import { takeIn } from './you.js';

const TABS = [
  { name: 'op', label: 'Op', show: opTab },
  { name: 'ship', label: 'My ship', show: myShip },
  { name: 'map', label: 'Map', show: mapTab },
  { name: 'people', label: 'People', show: peopleTab },
  { name: 'info', label: 'Info', show: infoTab },
];
const openTab = () => TABS.find((tab) => tab.name === recall('tab', 'ship')) ?? TABS[1];

/** The org's news comes this often: sooner while its tabs are open. */
const NEWS_MS = 5000;
const NEWS_BESIDE_MS = 15000;

function tabButton({ name, label }) {
  const isOpen = openTab().name === name;
  const { count, isNew } = calls();
  const calling = name === 'op' && !isOpen && count > 0;
  return h(
    'button',
    {
      type: 'button',
      class: calling && isNew ? 'urgent' : '',
      'aria-current': isOpen && 'page',
      onclick: () => {
        choose('tab', name);
        if (name !== 'ship') askForNews();
      },
    },
    icon(name),
    h('b', null, calling ? `${label} (${count})` : label),
  );
}

const FOOT = { starting: 'Starting…', on: null, closed: 'The app isn’t answering', wrong_key: 'This link is old' };

function foot() {
  const problem = FOOT[live.app];
  if (problem) return h('p', { class: 'warn', role: 'status' }, problem);
  return h('p', { class: 'muted', role: 'status' }, newsAge() ?? (live.game === 'connected' ? 'Live' : 'No game yet'));
}

drawWith(() => {
  draw(
    document.body,
    h('nav', { 'aria-label': 'Screens' }, TABS.map(tabButton), h('div', { class: 'foot' }, lagButton(), foot())),
    h('main', null, openTab().show()),
    hitEdges(),
    openedWindow(),
  );
});

follow((events) => {
  takeIn(events);
  update();
});

let newsAt = 0;
setInterval(() => {
  if (document.hidden) return;
  // Clocks go on without a new reading.
  update();
  const every = openTab().name === 'ship' ? NEWS_BESIDE_MS : NEWS_MS;
  if (Date.now() - newsAt < every) return;
  newsAt = Date.now();
  askForNews();
}, 1000);

// A new link in iCUE only changes the end of the address, and the browser doesn't load the page again for that.
window.addEventListener('hashchange', () => location.reload());
