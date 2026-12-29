// The tests of the Edge screen's page (src/edge/page), for the parts that need no browser.
//
//   node --test scripts/page-tests.mjs
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { crc32, deflateRawSync } from 'node:zlib';

const file = (path) => readFileSync(new URL(`../${path}`, import.meta.url));
const page = (name) => import(new URL(`../src/edge/page/${name}`, import.meta.url));

// What the page finds in a browser, as far as these parts look at it.
globalThis.location ??= { hash: '#key' };
const { hitBetween, hitText, alongScale, landingOf, lagOf, touchdown, watch, NOTHING } = await page('flight.js');
const { CONTROLS, GROUPS, groupsFor, isOffered, quickFor } = await page('controls.js');
const { misfit, readModel, readZip, turn, upright } = await page('model.js');
const { LEFT_OUT, READINGS } = await page('readings.js');
const { partNumber } = await page('components.js');
const { drawingOf, shapeOf } = await page('drawing.js');
const { drawShip } = await page('drawn-ship.js');
const { drawSchematic } = await page('schematic.js');
const { unpack } = await page('ships.js');
const { clock, metres, until } = await page('frame.js');
const { BODIES } = await page('bodies.js');
const { bodyAt, compass, turnText, turnTo, wayTo } = await page('where.js');
const { answerText, wayText } = await page('spot.js');
const { Places, about, chain, distance, stopFor } = await page('map/places.js');
const { driveFrom, flightTime, minutes, stockDrive, unpackDrives } = await page('map/travel.js');
const { KINDS, Planner, isSame, passes } = await page('map/routes.js');
const { Guide, Track } = await page('map/guide.js');
const { fromFrame, fromReports, fromShips } = await page('map/source.js');

// ---- The lists fit those of the app ----

test('every reading of the game is on the page, or left out on purpose', () => {
  const lines = file('docs/telemetry-fields.txt').toString().split('\n');
  const fields = lines.filter((line) => line && !line.startsWith('#')).map((line) => line.split(/\s+/)[1]);
  const shown = READINGS.flatMap(({ lines: list, more }) => [...list.map(([, field]) => field), more?.[0] ?? []].flat());
  const isIn = (field, list) => list.some((each) => field === each || field.startsWith(`${each}.`));
  assert.ok(fields.length > 100);
  assert.deepEqual(fields.filter((field) => !isIn(field, shown) && !isIn(field, LEFT_OUT)), [], 'forgotten');
  const isKnown = (each) => fields.some((field) => isIn(field, [each]));
  assert.deepEqual([...shown, ...LEFT_OUT].filter((each) => !isKnown(each)), [], 'the game has no such field');
});

test('the buttons are the ones that the app allows', () => {
  const code = file('src/edge/actions.rs').toString();
  const list = code.slice(code.indexOf('const ALLOWED'));
  const allowed = [...list.slice(0, list.indexOf('];')).matchAll(/"(\w+)"/g)].map(([, name]) => name);
  assert.ok(allowed.length > 80);
  const isAllowed = (action) => allowed.includes(action) || action.startsWith('emote_');
  assert.deepEqual([...CONTROLS.keys()].filter((action) => !isAllowed(action)), [], 'the app would refuse these');
  // SCM and NAV have a button each, so the one that goes from one to the other isn't needed.
  assert.deepEqual(allowed.filter((action) => !CONTROLS.has(action)), ['v_master_mode_cycle']);
  assert.equal(GROUPS.flatMap((group) => group.list).length, CONTROLS.size, 'a button is in two groups');
});

test('there are buttons for every ship', () => {
  for (const name of ['Drake Cutlass Black', 'MISC Prospector', 'Drake Vulture', 'MISC Starfarer', '']) {
    for (const action of quickFor(name)) assert.ok(CONTROLS.has(action), `${name}: ${action}`);
    for (const onFoot of [true, false]) {
      const groups = groupsFor(name, onFoot);
      const known = GROUPS.map((group) => group.name);
      assert.deepEqual([...groups].sort(), ['Quick', ...known.filter((group) => group !== 'Quick')].sort());
    }
  }
});

test('a button that the game does not offer is not shown', () => {
  assert.equal(isOffered(new Set(['v_lights']), null, 'v_lights'), true);
  assert.equal(isOffered(new Set(['v_lights']), null, 'v_vtol_toggle'), false);
  assert.equal(isOffered(new Set(), null, 'v_lights'), true, 'the game has not said yet');
});

// ---- Lag, hits and landing ----

const flying = (state = {}, instruments = {}, flight = {}) => ({
  vehicle: {
    state: {
      class_name: 'X', health: 1, power: { shield_generators: true }, shields: { faces: [1, 1, 1, 1] },
      flight: { instruments: { speed: 40, ...instruments }, state: { gear: 'DEPLOYED', ...flight } }, ...state,
    },
  },
});
const shields = (...faces) => flying({ shields: { faces } });

test('tells which side was hit', () => {
  assert.equal(hitText(hitBetween(shields(1, 1, 1, 1), shields(1, 1, 0.8, 1))), 'Hit from the left');
  assert.equal(hitText(hitBetween(shields(1, 1, 1, 1), shields(0.8, 1, 1, 0.85))), 'Hit from the front and right');
  assert.equal(hitText(hitBetween(flying(), flying({ health: 0.9 }))), 'Hull damaged');
});

test('does not take other changes for a hit', () => {
  assert.equal(hitBetween(shields(1, 1, 1, 1), shields(0.9, 0.9, 0.9, 0.9)), null, 'the generator lost power');
  assert.equal(hitBetween(shields(0.5, 0.5, 0.5, 0.5), shields(0.6, 0.4, 0.5, 0.5)), null, 'the pilot moved the shield');
  assert.equal(hitBetween(shields(1, 1, 1, 1), flying({ class_name: 'Y', health: 0.2 })), null, 'another ship');
  assert.equal(hitBetween(flying({ health: 0.5 }), flying({ health: 0.6 })), null, 'a repair');
});

test('says how hard you touch down', () => {
  const at = (fall, height) => landingOf(flying({}, { vertical_speed_indicator: -fall, radar_altitude: height }));
  assert.equal(at(2, 30).seconds, 15);
  assert.equal(at(2, 5000), null, 'far up');
  assert.equal(at(2, undefined), null, 'no ground below');
  assert.deepEqual([0.5, 2, 5, 10, 20, 99].map((fall) => touchdown(fall).name), [
    'Feather', 'Gentle', 'Bumpy', 'Hard', 'Crunch', 'Crunch',
  ]);
  assert.deepEqual([0, 1, 2, 24, 99].map(alongScale), [0, 0.2, 0.3, 1, 1]);
});

test('remembers how fast you fell just before you landed', () => {
  let seen = NOTHING;
  for (const [i, fall] of [3, 4, 2].entries()) {
    const frame = flying({}, { vertical_speed_indicator: -fall, radar_altitude: 10 - i });
    seen = watch(seen, frame, 1000 + i * 200);
  }
  seen = watch(seen, flying({}, {}, { is_landed: true }), 1600);
  assert.deepEqual(seen.landed, { fall: 4, at: 1600 });
  assert.equal(seen.landing, null);
  assert.equal(watch(seen, null, 1800), NOTHING, 'the game is gone');
});

test('says whether it is you or the server', () => {
  const sample = (change) => ({
    pc: 90, processor: 5, graphics: 8, memory: 0.5, connection: 40, loss: 0, server: 28, longest: 40, ...change,
  });
  const title = (change) => lagOf([sample(change)]).title;
  assert.equal(lagOf([]), null);
  assert.equal(title({}), 'All smooth');
  assert.equal(title({ server: 5 }), 'It’s the server, not you');
  assert.equal(title({ pc: 30 }), 'Your PC is slow, not the server');
  assert.equal(title({ pc: 30, server: 5 }), 'Mostly the server, and your PC is slow too');
  assert.equal(lagOf([sample({ server: null, connection: null })]).rows.length, 1, 'no debug info about the rest');
});

test('writes numbers the short way', () => {
  assert.deepEqual([clock(75), clock(3700)], ['1:15', '1:01:40']);
  assert.deepEqual([metres(950), metres(12_300), metres(2.2e8)], ['950 m', '12.3 km', '220.0 Mm']);
  assert.equal(until(26 * 3600e3), '1 day');
});

// ---- The hologram ----

const ships = JSON.parse(file('src/edge/page/ships.json')).map((ship) => ({
  ...unpack(ship),
  class_name: ship.classes[0],
}));

/** How far outside its ship a spot may be, as a share of the size of the ship. */
function checkShip(layout, { hull, parts, spots, half }, outside) {
  for (const list of [hull.triangles, hull.lines, parts.triangles, parts.lines]) {
    assert.ok(list.length % 7 === 0 && list.every(Number.isFinite), layout.name);
  }
  assert.ok(hull.triangles.length > 0, `${layout.name} has no hull`);
  assert.ok(spots.length > 0, `${layout.name} has no parts`);
  for (const { kind, place } of spots) {
    const isNear = place.every((value, k) => Math.abs(value) <= half[k] * (1 + outside) + outside / 3);
    assert.ok(isNear, `${layout.name}: ${kind} is far outside at ${place}`);
  }
}

test('every ship has our schematic', () => {
  assert.ok(ships.length > 250);
  for (const layout of ships) checkShip(layout, drawSchematic(layout), 0.6);
});

test('most ships have a drawing of their own shape, with every system inside', () => {
  const drawn = ships.filter(({ class_name }) => drawingOf(class_name));
  assert.ok(drawn.length >= 240, `only ${drawn.length}`);
  for (const layout of drawn) {
    const drawing = drawShip(layout);
    checkShip(layout, drawing, 0.02);
    const systems = new Set(drawing.spots.map((spot) => spot.system));
    for (const { system, kind } of layout.parts) {
      if (system !== 'cargo' && kind !== 'mav') assert.ok(systems.has(system), `${layout.name} has no ${system}`);
    }
  }
});

test('a special edition has the shape of its ship, and a ship without a drawing has none', () => {
  assert.equal(drawingOf('ARGO_MOLE_BTALA'), drawingOf('ARGO_MOLE'));
  assert.equal(drawingOf('DRAK_Golem_OX_New'), drawingOf('DRAK_Golem_OX'));
  assert.notEqual(drawingOf('DRAK_Golem_OX'), drawingOf('DRAK_Golem'));
  for (const name of ['', 'DRAK', 'TMBL_Cyclone', 'GRIN_ROC']) assert.equal(drawingOf(name), null, name);
});

test('lights up the guns and engines that are in a drawing', () => {
  const { weapons, hull, engines } = shapeOf(drawingOf('ARGO_MOLE'));
  const partsOf = (list) => new Set(list.filter((_, i) => i % 7 === 6));
  assert.deepEqual([...partsOf(weapons.triangles)], [partNumber('weapons')]);
  assert.ok(!partsOf(hull.triangles).has(partNumber('weapons')));
  assert.equal(engines.length, 4);
});

test('Sokren’s drawings keep their licence', () => {
  for (const name of ['holo-data.js', 'holo-mesh.js']) {
    assert.match(String(file(`src/edge/page/sokren/${name}`)), /^\/\/ SPDX-License-Identifier: MPL-2\.0\n/);
  }
  assert.match(String(file('licenses/MPL-2.0.txt')), /Copyright \(c\) 2026 Sokren/);
});

// ---- Models from the Fan Kit. The ship in these tests is made up. ----

const madeUp = (kind) => {
  const bytes = file(`scripts/page-tests/made-up-ship-${kind}.ctm`);
  return bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.length);
};

test('reads both kinds of packed models', () => {
  const [exact, rounded] = [readModel(madeUp('mg1')), readModel(madeUp('mg2'))];
  assert.equal(exact.places.length, rounded.places.length);
  assert.equal(exact.corners.length, rounded.corners.length);
  const sizes = [exact, rounded].map((model) => upright(model, false).size);
  assert.ok(sizes[0].every((value, k) => Math.abs(value - sizes[1][k]) < 1e-3), `${sizes}`);
});

test('refuses a broken model', () => {
  const whole = madeUp('mg2');
  assert.throws(() => readModel(whole.slice(0, whole.byteLength / 2)));
  assert.throws(() => readModel(new Uint8Array(100).buffer));
  for (let at = 0; at < whole.byteLength; at += 7) {
    const bent = new Uint8Array(whole.slice(0));
    bent[at] ^= 0xff;
    try {
      const { corners, places } = readModel(bent.buffer);
      assert.ok(corners.every((corner) => corner * 3 < places.length), `a corner without a place, byte ${at}`);
    } catch (error) {
      assert.ok(!(error instanceof assert.AssertionError), error.message);
    }
  }
});

test('turns a model the right way round, whichever way it lay', () => {
  const { corners, places } = readModel(madeUp('mg1'));
  /** How wide the ship is near its nose and near its tail. */
  const ends = ({ places: turned, size }) =>
    [1, -1].map((end) => {
      let width = 0;
      for (let i = 0; i < turned.length; i += 3) {
        if (turned[i + 2] * end > size[2] * 0.4) width = Math.max(width, Math.abs(turned[i]));
      }
      return Math.round(width * 100);
    });
  const straight = upright({ corners, places });
  assert.equal(straight.normals.length, corners.length * 3);
  assert.ok(ends(straight)[0] < ends(straight)[1], 'the nose is the thin end');
  const ways = {
    'on its side': ([x, y, z]) => [-y, x, z], 'nose up': ([x, y, z]) => [x, -z, y], backwards: ([x, y, z]) => [-x, y, -z],
    'to the left': ([x, y, z]) => [z, y, -x], larger: (place) => place.map((value) => value * 40 + 5),
  };
  for (const [name, way] of Object.entries(ways)) {
    const lying = new Float32Array(places.length);
    for (let i = 0; i < places.length; i += 3) lying.set(way([...places.slice(i, i + 3)]), i);
    const ship = upright({ corners, places: lying });
    assert.ok(ship.size.every((value, k) => Math.abs(value - straight.size[k]) < 1e-3), `${name}: ${ship.size}`);
    assert.deepEqual(ends(ship), ends(straight), name);
  }
  const before = [...straight.places.slice(0, 3)];
  turn(turn(straight, 'round'), 'round');
  assert.deepEqual([...straight.places.slice(0, 3)], before);
});

test('knows a ship by its sides', () => {
  const layout = { length: 30, width: 20, height: 10 };
  assert.ok(misfit([2, 1, 3], layout) < 1e-9, 'the same ship, smaller');
  assert.ok(misfit([3, 1, 2], layout) > 0.2);
});

/** A zip with these files, packed or not, as a zip program writes it. */
function zipOf(files) {
  const [parts, list] = [[], []];
  let at = 0;
  for (const { name, bytes, isPacked } of files) {
    const [title, data] = [Buffer.from(name), isPacked ? deflateRawSync(bytes) : Buffer.from(bytes)];
    const about = Buffer.alloc(26);
    about.writeUInt16LE(20, 0);
    about.writeUInt16LE(isPacked ? 8 : 0, 4);
    about.writeUInt32LE(crc32(bytes), 10);
    about.writeUInt32LE(data.length, 14);
    about.writeUInt32LE(bytes.length, 18);
    about.writeUInt16LE(title.length, 22);
    const place = Buffer.alloc(14);
    place.writeUInt32LE(at, 10);
    const entry = [Buffer.from('PK\x03\x04'), about, title, data];
    list.push(Buffer.from('PK\x01\x02\x14\x00'), about, place, title);
    parts.push(...entry);
    at += entry.reduce((sum, part) => sum + part.length, 0);
  }
  const end = Buffer.alloc(22);
  end.write('PK\x05\x06');
  end.writeUInt16LE(files.length, 8);
  end.writeUInt16LE(files.length, 10);
  end.writeUInt32LE(Buffer.concat(list).length, 12);
  end.writeUInt32LE(at, 16);
  return new Blob([...parts, ...list, end]);
}

test('reads the files in a zip', async () => {
  const model = Buffer.from(madeUp('mg2'));
  const zip = zipOf([
    { name: 'Kit/', bytes: Buffer.alloc(0) },
    { name: 'Kit/Ship.ctm', bytes: model, isPacked: true },
    { name: '__MACOSX/Kit/._Ship.ctm', bytes: model },
    { name: 'Kit/logo.png', bytes: Buffer.from('logo') },
  ]);
  const files = await readZip(zip);
  assert.deepEqual(files.map(({ name }) => name), ['Kit/Ship.ctm', 'Kit/logo.png']);
  assert.deepEqual(Buffer.from(await files[0].read()), model);
  assert.equal(Buffer.from(await files[1].read()).toString(), 'logo');
  await assert.rejects(readZip(new Blob(['no zip'])), /not a zip/);
});

// ---- The way to someone ----

/** A place on a planet or moon by its latitude and longitude in degrees, `up` metres above the ground. */
function placeOn(name, latitude, longitude, up = 0) {
  const body = BODIES.find((each) => each.name === name);
  const [lat, lon] = [latitude, longitude].map((angle) => (angle * Math.PI) / 180);
  const far = body.radius + up;
  return {
    x: body.x + far * Math.cos(lat) * Math.cos(lon),
    y: body.y + far * Math.cos(lat) * Math.sin(lon),
    z: body.z + far * Math.sin(lat),
    at: 0,
  };
}
const isNear = (value, wanted, most, what) => assert.ok(Math.abs(value - wanted) <= most, `${what}: ${value}`);

test('the way to someone on the same moon', () => {
  // A degree on Daymar, 295 km from its middle, is 5149 metres.
  for (const [latitude, longitude, bearing] of [[1, 20, 0], [0, 21, 90], [-1, 20, 180], [0, 19, 270]]) {
    const way = wayTo(placeOn('Daymar', latitude, longitude), placeOn('Daymar', 0, 20, 500), 500);
    isNear(turnTo(way.bearing, bearing), 0, 0.1, `bearing to ${latitude}, ${longitude}`);
    isNear(way.distance, 5149, 1, 'distance');
    isNear(way.above, -500, 0.01, 'height');
  }
  const close = wayTo(placeOn('Daymar', 10, 20), placeOn('Daymar', 10.0001, 20));
  isNear(close.distance, 0.51, 0.1, 'half a metre');
});

test('a spot turns with its planet', () => {
  const hour = 3600000;
  const spot = placeOn('Daymar', 10, 20);
  // Daymar turns once in 2.48 hours. So an hour later the same spot is this much further.
  const later = { ...placeOn('Daymar', 10, 20 + 360 / 2.48), at: hour };
  isNear(wayTo(spot, later).distance, 0, 1, 'the same spot an hour later');
  assert.ok(wayTo(spot, { ...spot, at: 60000 }).distance > 10000, 'who hangs still among the stars doesn’t stay there');
  // This one doesn't turn.
  isNear(wayTo(placeOn('Delamar', 5, 5), { ...placeOn('Delamar', 5, 5), at: hour }).distance, 0, 1, 'Delamar');
});

test('no direction where it would be a guess', () => {
  const spot = placeOn('Yela', 0, 0);
  assert.equal(wayTo(spot, placeOn('Daymar', 0, 0)).body.name, 'Yela');
  const space = { x: 1e9, y: 0, z: 0, at: 0 };
  assert.deepEqual(wayTo(space, { x: 1e9, y: 3000, z: 4000, at: 0 }), { distance: 5000 });
  // The game says another height than the list of moons does, so something about it is wrong.
  assert.deepEqual(Object.keys(wayTo(spot, placeOn('Yela', 1, 0, 1000), 90000)), ['distance']);
  assert.ok('bearing' in wayTo(spot, placeOn('Yela', 1, 0, 1000), 1400));
});

test('every planet and moon has its own room', () => {
  assert.equal(new Set(BODIES.map(({ name }) => name)).size, BODIES.length);
  for (const body of BODIES) assert.equal(bodyAt(placeOn(body.name, 30, 40, 1000)), body, body.name);
});

test('says the way in few words', () => {
  assert.deepEqual([0, 4, -40, 90, 178].map(turnText), [
    'Straight ahead', 'Straight ahead', 'Turn left 40\u00b0', 'Turn right 90\u00b0', 'Turn around',
  ]);
  assert.equal(turnTo(10, 350), 20);
  assert.deepEqual([0, 44, 359, 225].map(compass), ['north', 'north-east', 'north', 'south-west']);

  const own = { ...placeOn('Daymar', 0, 20, 8000), altitude: 8000 };
  const spot = placeOn('Daymar', 0, 21);
  const flying = wayText(spot, own, 50);
  assert.equal(flying.words, 'Turn right 40\u00b0');
  assert.equal(flying.more, '5149 m along the ground, 8000 m lower, heading 90\u00b0');
  assert.equal(wayText(spot, own, null).words, 'Go east, 90\u00b0');
  const [there, here] = [0, 4000].map((y) => ({ x: 1e9, y, z: 0, at: 0 }));
  assert.equal(wayText(there, here, 50).words, '4000 m away', 'a straight line, in open space');
  assert.match(wayText(spot, null, 50).words, /^Check where you are/);
  assert.match(wayText({ ...spot, here: false }, own, 50).words, /another game server/);
  assert.match(wayText(placeOn('Yela', 0, 0), own, 50).words, /^Go to Yela first/);
});

test('each word of the app about your spot has a text', () => {
  const code = ['src/chat/mod.rs', 'src/chat/typing.rs', 'src/edge/desk.rs', 'src/edge/org.rs'].map((path) => file(path).toString());
  const parts = code.map((text) => text.split('#[cfg(test)]')[0]).join('\n');
  const words = [...parts.matchAll(/(?:Err\(|ok_or\(|=> |return )"([a-z]+_[a-z_]+)"/g)].map(([, word]) => word);
  assert.ok(words.length > 12, words.join());
  const missing = words.filter((word) => word !== 'by_hand' && answerText(word) === answerText('what?'));
  assert.deepEqual(missing, []);
});

// ---- The star map ----

const places = new Places(JSON.parse(file('src/edge/page/map/places.json')));
const drives = unpackDrives(JSON.parse(file('src/edge/page/map/drives.json')));
const driveNamed = (name) => drives.drives.find((drive) => drive.name === name);
const placeNamed = (name, system = 'Stanton') => places.named(system, name);

test('the map has every planet, moon and city, each in its place', () => {
  for (const { name } of BODIES) if (name !== 'Delamar') assert.ok(places.anywhere(name), name);
  for (const city of ['Lorville', 'Orison', 'Area 18', 'New Babbage', 'Levski']) assert.ok(places.search(city)[0], city);
  for (const place of places.all) {
    assert.ok(place.kind === 'star' || chain(place).at(-1).kind === 'star', `${place.name} belongs to no star`);
    if (place.isGround) assert.ok(distance(place, place.parent) < place.parent.radius * 1.2, `${place.name} is off its ground`);
  }
  assert.equal(about(placeNamed('Yela')), 'Moon of Crusader');
  assert.equal(stopFor(placeNamed('Yela')), placeNamed('Yela'));
});

test('finds places by the names that the game sends, and by what you type', () => {
  const at = (...path) => places.find(path);
  assert.equal(at('Stanton System', 'Stanton', 'Crusader', 'Daymar').place, placeNamed('Daymar'));
  assert.equal(at('Stanton System', 'Stanton', 'Crusader', 'Daymar', 'A cave').place, placeNamed('Daymar'));
  assert.deepEqual(at('Stanton System', 'Stanton'), { system: 'Stanton', place: null });
  assert.deepEqual(at(), { system: null, place: null });
  assert.equal(places.search('tress')[0].name, 'Port Tressler');
  for (const words of ['HUR-L1', 'hur l1', 'hurl1']) assert.match(places.search(words)[0].name, /^HUR-L1 /);
  assert.equal(places.search('stanton gate', 'Nyx')[0].system, 'Nyx', 'your own system comes first');
  assert.deepEqual(places.search('  '), []);
});

test('jumps take as long as real ones', () => {
  // Read from the game by members: the drive, kilometres, and the game's own seconds at the start.
  const real = [['Odyssey', 54468500, 267.4], ['Huracan', 34700000, 153], ['Huracan', 1900000, 29.15]];
  for (const [name, km, seconds] of real) {
    const ours = flightTime(driveNamed(name), km);
    assert.ok(Math.abs(ours - seconds) / seconds < 0.04, `${name}: ${ours} and not ${seconds}`);
  }
  const drive = driveNamed('Odyssey');
  let before = 0;
  for (const km of [1e3, 1e5, 1e6, 3e6, 1e7, 5e7]) {
    const now = flightTime(drive, km);
    assert.ok(now > before, `${km} km`);
    before = now;
  }
  assert.deepEqual([4, 48, 61, 200, 3700].map(minutes), ['5 s', '50 s', '1 min', '3 min', '1 h 2 min']);
});

test('every ship on the list has a drive', () => {
  for (const shipClass of Object.keys(drives.ships)) assert.ok(stockDrive(drives, shipClass)?.speed > 0, shipClass);
  assert.equal(stockDrive(drives, 'SOMETHING_New'), null);
});

test('tells the drive from a long jump, and never from a short one', () => {
  const [stock, own] = [driveNamed('Voyage'), drives.drives.find(({ size, name }) => size === 1 && name === 'Atlas')];
  const readings = (speed) => [0, 3000, 6000, 9000, 12000].map((at) => ({ at, left: 4e10 - speed(at) * at }));
  assert.equal(driveFrom(readings(() => own.speed), drives, stock.size)?.name ?? 'Atlas', 'Atlas');
  assert.equal(driveFrom(readings((at) => own.speed * (0.5 + at / 24000)), drives, stock.size), null, 'still speeding up');
  assert.equal(driveFrom(readings(() => own.speed).slice(0, 2), drives, stock.size), null);
});

const planner = new Planner(places, driveNamed('Odyssey'));

test('no way leads through a planet, and each one ends where you want to be', () => {
  const ends = [
    ['Daymar'], ['Lorville'], ['Port Tressler'], ['Area18'], ['microTech'], ['Levski', 'Nyx'], ['Ruin Station', 'Pyro'],
  ].map((end) => placeNamed(...end));
  for (const from of ends) {
    for (const to of ends.filter((end) => end !== from && stopFor(from) !== end)) {
      for (const kind of KINDS) {
        const way = planner.way(kind, from, to);
        const name = `${kind} from ${from.name} to ${to.name}`;
        if (kind === 'quiet' && !way) continue;
        assert.equal(way.jumps.at(-1).to, to, name);
        assert.equal(way.hasTunnel, from.system !== to.system, name);
        for (const jump of way.jumps.filter(({ isTunnel }) => !isTunnel)) {
          assert.equal(jump.from.system, jump.to.system, name);
          assert.ok(jump.to.isGround || !planner.isBlocked(jump.from, jump.to), name);
        }
      }
      assert.ok(isSame(planner.way('fastest', from, to), planner.way('clear', from, to)), 'without a danger, both are the same');
    }
  }
});

test('the quiet way comes in from the side, and the third way goes round a danger', () => {
  const [from, to] = [placeNamed('Hurston'), placeNamed('microTech')];
  const fastest = planner.way('fastest', from, to);
  const quiet = planner.way('quiet', from, to);
  assert.equal(quiet.jumps.length, 2);
  assert.ok(quiet.seconds > fastest.seconds);

  // Somebody waits right on the line of the fastest way.
  const [a, b] = [fastest.jumps[0].from, fastest.jumps[0].to];
  const onLine = { kind: 'station', name: 'trap', system: 'Stanton', x: (a.x + b.x) / 2, y: (a.y + b.y) / 2, z: (a.z + b.z) / 2 };
  const dangers = [{ what: 'Pirates', place: onLine }];
  assert.equal(planner.way('fastest', from, to, dangers).passed.length, 1, 'the fastest way says so');
  const clear = planner.way('clear', from, to, dangers);
  assert.equal(clear.passed.length, 0);
  for (const jump of clear.jumps) assert.ok(passes(jump.from, jump.to, onLine) > 1500);

  const there = [{ what: 'Pirates', place: to }];
  assert.equal(planner.way('clear', from, to, there).inside.length, 1, 'where you want to be can’t be gone round');
});

const inGame = (path, more = {}) => ({ path: ['Stanton System', 'Stanton', ...path], quantum: 'IDLE', ...more });

test('the guide goes on by itself, jump by jump', () => {
  const track = new Track(places);
  const to = placeNamed('Port Tressler');
  track.take(inGame(['Crusader', 'Daymar']), 0);
  assert.equal(track.place, placeNamed('Daymar'));
  const guide = new Guide(planner.way('quiet', track.place, to), 0);
  const [first, second] = guide.way.jumps;
  assert.equal(guide.follow(track, 1000), null);

  const jumping = (jump, left, eta) => inGame([], { quantum: 'TRAVELING', to: jump.to.name, left, eta });
  track.take(jumping(first, 9e9, 90), 10000);
  track.take(jumping(first, 4e9, 40), 60000);
  assert.equal(track.jump.total, 9e9);
  assert.equal(guide.follow(track, 60000), null);
  track.take(jumping(first, 1e6, 1), 99000);
  // The game can take a while to name the place, so the end of the jump is enough.
  track.take(inGame([], { quantum: 'COOLDOWN' }), 100500);
  assert.equal(guide.follow(track, 100500), 'next');
  assert.equal(guide.jump, second);

  // Pulled out early: the same jump again.
  track.take(jumping(second, 9e9, 90), 200000);
  track.take(inGame([]), 230000);
  assert.equal(guide.follow(track, 230000), null);
  assert.equal(track.ended.isThere, false);

  track.take(inGame(['microTech', 'Port Tressler']), 300000);
  assert.equal(guide.follow(track, 300000), 'next');
  assert.ok(guide.isDone);
});

test('the guide notices that you went elsewhere, but not a stop beside the way', () => {
  const track = new Track(places);
  track.take(inGame(['Crusader', 'Daymar']), 0);
  const guide = new Guide(planner.way('fastest', track.place, placeNamed('Port Tressler')), 0);
  track.take(inGame(['Crusader']), 10000);
  assert.equal(guide.follow(track, 20000), null, 'the planet of the moon that you leave');
  track.take(inGame(['Hurston', 'Lorville']), 30000);
  assert.equal(guide.follow(track, 31000), null, 'not right away');
  assert.equal(guide.follow(track, 40000), 'lost');
});

test('the map takes what the game and cml.tools send', () => {
  assert.equal(fromFrame(null), null);
  const travel = { state: 'QUANTUM_TRAVEL_STATE_TRAVELING', destination: { display_name: 'Hurston' }, eta_seconds: 30, remaining_distance_m: 5 };
  const frame = {
    actor: { state: { location: { hierarchy: [{ display_name: 'Stanton System' }, { display_name: 'Stanton' }] } } },
    vehicle: { state: { name: 'Drake Cutlass Black', class_name: 'DRAK_Cutlass_Black', quantum_travel: travel } },
  };
  const own = fromFrame(frame, Date.now() - 10000);
  assert.deepEqual([own.quantum, own.to, own.left, Math.round(own.eta)], ['TRAVELING', 'Hurston', 5, 20]);
  assert.deepEqual(fromFrame({}).path, []);
  const report = (here) => ({ what: 'Pirates', place: 'Yela', at: new Date().toISOString(), here });
  assert.deepEqual(fromReports([report(true), report(false), report(null)]).map(({ isMaybe }) => isMaybe), [false, true]);
  const crew = [{ name: 'Rook', own: true }, { name: 'Tarn' }];
  assert.deepEqual(fromShips([{ location: 'Stanton System > Stanton', crew }, { location: null, crew }]), [
    { name: 'Tarn', path: ['Stanton System', 'Stanton'] },
  ]);
});
