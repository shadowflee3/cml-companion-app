// The ship models that you loaded from your own PC. They are kept as they are in this browser (IndexedDB), and found
// again for the ship you fly. Nothing here sends a file, or anything about one, anywhere.
import { misfit, turn } from './model.js';
import { update } from './ui.js';

/** `items` holds { id, file, size, turns } for each model. `busy` says what is being read, `note` how that went. */
export const models = { items: [], logo: null, busy: null, note: null, isKept: true };
let isRead = false;

function set(change) {
  Object.assign(models, change);
  update();
}

// ---- What the browser keeps ----

const done = (request) =>
  new Promise((resolve, reject) => {
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });

let database = null;
function openDatabase() {
  if (!database) {
    const request = indexedDB.open('ship-models', 1);
    request.onupgradeneeded = () => {
      request.result.createObjectStore('items', { keyPath: 'id' });
      request.result.createObjectStore('files');
    };
    database = done(request);
  }
  return database;
}
const store = async (name, mode) => (await openDatabase()).transaction(name, mode).objectStore(name);
const readFile = async (id) => done((await store('files', 'readonly')).get(id));
const keepFile = async (id, bytes) => done((await store('files', 'readwrite')).put(bytes, id));
const keepItem = async (item) => done((await store('items', 'readwrite')).put(item));

/** Files that this browser refused to keep. They last until the page closes. */
const unkept = new Map();

async function keep(work) {
  try {
    await work();
  } catch {
    set({ isKept: false });
  }
}

const picture = (bytes) => URL.createObjectURL(new Blob([bytes], { type: 'image/png' }));

/** Finds what was kept the last time. */
export async function readKept() {
  if (isRead) return;
  isRead = true;
  await keep(async () => {
    const items = await done((await store('items', 'readonly')).getAll());
    const logo = await readFile('logo');
    set({ items, logo: logo ? picture(logo) : null });
  });
}

// ---- Loading a zip ----

const newWorker = () => new Worker(new URL('model-worker.js', import.meta.url), { type: 'module' });
/** "RSI_Aquila.ctm" is "RSI Aquila". */
export const nameOf = (file) => file.replace(/\.[a-z0-9]+$/i, '').replaceAll('_', ' ');

export function load(zip) {
  if (models.busy) return;
  set({ busy: 'Opening the zip', note: null });
  const worker = newWorker();
  const stop = (note) => {
    worker.terminate();
    set({ busy: null, note });
  };
  worker.onerror = () => stop('That file could not be read.');
  worker.onmessage = async ({ data }) => {
    if (data.error) stop(data.error);
    else if (data.logo) await takeLogo(data.logo);
    else if (data.now) set({ busy: `Reading ${nameOf(data.now)}, ${data.number} of ${data.count}` });
    else if (data.bytes) await takeModel(data);
    else {
      // Asks the browser not to throw the models away when the disk is full.
      navigator.storage?.persist?.();
      stop(outcome(data));
    }
  };
  worker.postMessage({ zip });
}

async function takeLogo(bytes) {
  set({ logo: picture(bytes) });
  await keep(() => keepFile('logo', bytes));
}

async function takeModel({ name, bytes, size }) {
  const id = name.toLowerCase();
  const others = models.items.filter((item) => item.id !== id);
  const turns = models.items.find((item) => item.id === id)?.turns ?? [];
  const item = { id, file: name, size, turns };
  unkept.set(id, bytes);
  opened = { id: null, ship: null };
  set({ items: [...others, item].sort((a, b) => a.file.localeCompare(b.file)) });
  await keep(async () => {
    await keepFile(id, bytes);
    await keepItem(item);
    unkept.delete(id);
  });
}

function outcome({ loaded, failed }) {
  if (!loaded) return failed.length ? 'The ships in there could not be read.' : 'There are no ship models in that zip.';
  const missing = failed.length ? ` Not read: ${failed.map(nameOf).join(', ')}.` : '';
  return `${loaded === 1 ? '1 ship' : `${loaded} ships`} loaded.${missing}`;
}

export async function removeAll() {
  unkept.clear();
  opened = { id: null, ship: null };
  set({ items: [], logo: null, note: 'All models are gone from this browser.' });
  await keep(async () => {
    await done((await store('files', 'readwrite')).clear());
    await done((await store('items', 'readwrite')).clear());
  });
}

/** Turns a model that came out the wrong way round. */
export function turnModel(item, way) {
  let turns = [...item.turns, way];
  // Two half turns, or four quarter turns, are none.
  if (turns.slice(-2).join() === 'round,round') turns = turns.slice(0, -2);
  if (turns.slice(-4).join() === 'roll,roll,roll,roll') turns = turns.slice(0, -4);
  const turned = { ...item, turns };
  set({ items: models.items.map((other) => (other.id === item.id ? turned : other)) });
  keep(() => keepItem(turned));
}

// ---- Which model belongs to which ship ----

/**
 * The ships of the kit of December 2026: the file's name, the game's own name for the ship, its size in metres, and the
 * versions that are exactly as big in the game's data. The kit doesn't say which F7C-M it holds, so its shape decides.
 */
const KIT = [
  [/sabre/, 'AEGS_Sabre', [24.5, 24.5, 5], /^aegs_sabre_/],
  [/f7cm/, 'ANVL_Hornet_F7CM', [28.25, 25.5, 7.5], /^anvl_hornet_f7(a_mk1|c|c_wildfire|cm_heartseeker|cr|cs)$/],
  [/f7cm/, 'ANVL_Hornet_F7CM_Mk2', [24, 24, 6.5], /^anvl_hornet_f7cm_mk2_heartseeker$/],
  [/khartual/, 'XIAN_Scout', [32, 13.5, 8.75]],
  [/mpuv/, 'ARGO_MPUV', [10.5, 9, 5], /^argo_mpuv_transport$/],
  [/defender/, 'BANU_Defender', [24.5, 24.5, 5]],
  [/mustang/, 'CNOU_Mustang_Alpha', [21.5, 18, 9], /^cnou_mustang_/],
  [/mercury/, 'CRUS_Star_Runner', [55, 51, 19]],
  [/cutlass/, 'DRAK_Cutlass_Black', [37.5, 26.5, 11.5], /^drak_cutlass_/],
  [/blade/, 'VNCL_Blade', [20.5, 16.5, 5.5]],
  [/merlin/, 'KRIG_P52_Merlin', [12, 7.75, 3.25], /^krig_p72_archimedes/],
  [/freelancermax/, 'MISC_Freelancer_MAX', [38, 34, 9.5]],
  [/600i/, 'ORIG_600i', [91.5, 52, 17], /^orig_600i_/],
  [/aquila/, 'RSI_Constellation_Aquila_GS', [62, 26.6, 16.3], /^rsi_constellation_andromeda_gs$/],
  [/cyclone/, 'TMBL_Cyclone', [8.75, 6, 3.5], /^tmbl_cyclone_/],
];

const words = (name) => name.replace(/\.ctm$/i, '').toLowerCase().split(/[^a-z0-9]+/).filter(Boolean);

/** `exact`, `variant` when it is another version of the same ship, or null. */
export function match(item, layout) {
  const file = words(item.file).join('');
  const className = layout.class_name.toLowerCase();
  const sorted = (size) => [...size].sort((a, b) => a - b);
  const [low, middle, long] = sorted(item.size);
  const off = (size) => {
    const [height, width, length] = sorted(size);
    return misfit([middle, low, long], { height, width, length });
  };
  const [known] = KIT.filter(([name]) => name.test(file)).sort((a, b) => off(a[2]) - off(b[2]));
  if (known) {
    const [, ship, , versions] = known;
    if (className === ship.toLowerCase()) return 'exact';
    return versions?.test(className) ? 'variant' : null;
  }
  // A ship of a later kit: the file has to have the ship's name, with at most one word before it, such as its maker.
  const name = words(layout.name).join('');
  const more = words(item.file).length - words(layout.name).length;
  return name.length > 2 && file.endsWith(name) && more <= 1 ? 'exact' : null;
}

/** The model for this ship: { item, how }. An exact one goes before another version. */
export function modelFor(layout) {
  const found = models.items.map((item) => ({ item, how: match(item, layout) })).filter(({ how }) => how);
  return found.find(({ how }) => how === 'exact') ?? found[0] ?? null;
}

/** Only one model is in memory: the one of the ship you fly. */
let opened = { id: null, ship: null };

/** The shape of a model, or null while it is being read. */
export function shapeOf(item) {
  const id = `${item.id} ${item.turns.join()}`;
  if (opened.id !== id) {
    opened = { id, ship: null };
    readShape(item).then((ship) => {
      if (opened.id !== id || !ship) return;
      opened.ship = ship;
      update();
    });
  }
  return opened.ship;
}

async function readShape({ id, turns }) {
  const bytes = unkept.get(id) ?? (await readFile(id).catch(() => null));
  if (!bytes) return null;
  const worker = newWorker();
  const { ship } = await new Promise((resolve) => {
    worker.onmessage = ({ data }) => resolve(data);
    worker.onerror = () => resolve({});
    worker.postMessage({ open: bytes });
  });
  worker.terminate();
  return ship ? turns.reduce(turn, ship) : null;
}
