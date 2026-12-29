// The Map tab: the star map of map/, with what the game and cml.tools say. The map itself is the same as on cml.tools.
import { keys, lastAnswer, readyLine } from './buttons.js';
import { h } from './dom.js';
import { starMap } from './map/map.js';
import { fromFrame, fromReports, fromShips } from './map/source.js';
import { orgNews } from './org.js';
import { obstacle, you } from './you.js';

/** The two buttons that every jump needs. The game takes no destination from an app, so you still pick that yourself. */
const FOR_A_JUMP = ['v_starmap', 'v_toggle_qdrive_engagement'];

function source() {
  const news = orgNews();
  const crews = fromShips(news?.ships ?? []);
  return {
    you: fromFrame(you.frame),
    note: obstacle()?.more ?? 'Your ship shows here once you’re in the game.',
    dangers: news?.dangers && fromReports(news.dangers),
    people: news?.mates ?? (crews.length ? crews : undefined),
    keys: [readyLine(), keys(FOR_A_JUMP), lastAnswer()],
  };
}

/** Made when the tab opens for the first time. After that it follows your route under the other tabs too. */
let map = null;

export function mapTab() {
  if (!map) {
    const node = document.createElement('div');
    node.className = 'map';
    map = { node, ...starMap(node, source) };
  }
  map.update();
  return h('div', { class: 'map-place', key: 'map', isOwn: true, made: (place) => place.append(map.node) });
}
