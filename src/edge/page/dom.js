// Draws the page from data. `h` describes an element, and `draw` changes the page until it looks like the description.
// Only what differs is touched, so the page can be described anew for every reading of the game.
// Text goes in as text, never as HTML. So a name that somebody typed can't do anything here.

const SVG = 'http://www.w3.org/2000/svg';
/** What `draw` remembers about an element: its tag and key, its props, and what to call when it goes. */
const memory = new WeakMap();

/**
 * Describes an element. Props are attributes, except:
 * - `key` tells elements apart that change places;
 * - `style` is an object, and `on...` a listener;
 * - `made` is called with a new element, once it is in the page. What it gives back is called when the element goes;
 * - `isOwn` leaves the children alone: whoever made the element draws them.
 */
export function h(tag, props, ...children) {
  return { tag, props: props ?? {}, children: children.flat(Infinity).filter((child) => child || child === 0) };
}

/** Makes the children of `parent` look like `children`. What has to go is gone before something new is made. */
export function draw(parent, ...children) {
  const old = [...parent.childNodes];
  const byKey = new Map(old.filter(hasKey).map((node) => [memory.get(node).key, node]));
  const free = old.filter((node) => !hasKey(node));
  const wanted = h('', null, ...children).children;
  const isElement = (child) => typeof child === 'object';
  const nodes = wanted.map((child) => (isElement(child) ? elementFor(parent, child, byKey, free) : textFor(child, free)));
  const staying = new Set(nodes);
  for (const node of old) {
    if (staying.has(node)) continue;
    forget(node);
    node.remove();
  }
  let next = parent.firstChild;
  nodes.forEach((node, i) => {
    if (node === next) next = next.nextSibling;
    else parent.insertBefore(node, next);
    if (isElement(wanted[i])) fill(node, wanted[i]);
  });
}

function hasKey(node) {
  return memory.get(node)?.key !== undefined;
}

function textFor(value, free) {
  const words = String(value);
  const at = free.findIndex((node) => node.nodeType === Node.TEXT_NODE);
  if (at < 0) return document.createTextNode(words);
  const [node] = free.splice(at, 1);
  if (node.data !== words) node.data = words;
  return node;
}

/** An element that is there already and fits, or a new one. */
function elementFor(parent, { tag, props: { key } }, byKey, free) {
  if (key !== undefined) {
    const node = byKey.get(key);
    byKey.delete(key);
    if (node && memory.get(node).tag === tag) return node;
  } else {
    const at = free.findIndex((node) => memory.get(node)?.tag === tag);
    if (at >= 0) return free.splice(at, 1)[0];
  }
  const isSvg = tag === 'svg' || parent.namespaceURI === SVG;
  const node = isSvg ? document.createElementNS(SVG, tag) : document.createElement(tag);
  memory.set(node, { tag, key, props: {}, isNew: true });
  return node;
}

function fill(node, { props, children }) {
  const known = memory.get(node);
  for (const name of new Set([...Object.keys(known.props), ...Object.keys(props)])) {
    if (known.props[name] !== props[name]) set(node, name, props[name], known.props[name]);
  }
  known.props = props;
  if (!props.isOwn) draw(node, ...children);
  if (known.isNew) {
    known.isNew = false;
    known.gone = props.made?.(node);
  }
}

function set(node, name, value, before) {
  if (name === 'key' || name === 'made' || name === 'isOwn') return;
  if (name === 'style') {
    for (const property of Object.keys({ ...before, ...value })) {
      if (value?.[property] !== before?.[property]) node.style.setProperty(property, value?.[property] ?? '');
    }
  } else if (name.startsWith('on')) {
    node[name] = value ?? null;
  } else if (value === undefined || value === null || value === false) {
    node.removeAttribute(name);
  } else {
    node.setAttribute(name, value === true ? '' : value);
  }
}

function forget(node) {
  if (!memory.get(node)?.props.isOwn) for (const child of node.childNodes) forget(child);
  const gone = memory.get(node)?.gone;
  if (typeof gone === 'function') gone();
  memory.delete(node);
}
