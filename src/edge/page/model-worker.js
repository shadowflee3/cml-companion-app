// Reads the ship models away from the page, so that the buttons keep working meanwhile. See model.js and models.js.
import { readModel, readZip, upright } from './model.js';

const say = (message, moved = []) => self.postMessage(message, moved);

/** One model for the screen. */
function open(buffer) {
  const ship = upright(readModel(buffer));
  say({ ship }, [ship.places.buffer, ship.normals.buffer, ship.corners.buffer]);
}

/** Every model in the zip, one after the other, and the community logo that has to stand beside them. */
async function load(zip) {
  const files = await readZip(zip);
  const models = files.filter((file) => /\.ctm$/i.test(file.name));
  const logo = files.find((file) => /madebythecommunity_?white\.png$/i.test(file.name));
  if (logo && models.length) say({ logo: await logo.read() });
  const failed = [];
  for (const [i, file] of models.entries()) {
    const name = file.name.split(/[\\/]/).pop();
    say({ now: name, number: i + 1, count: models.length });
    try {
      const bytes = await file.read();
      const { size } = upright(readModel(bytes), false);
      say({ name, bytes, size }, [bytes]);
    } catch {
      failed.push(name);
    }
  }
  say({ loaded: models.length - failed.length, failed });
}

self.onmessage = async ({ data }) => {
  try {
    if (data.open) open(data.open);
    else await load(data.zip);
  } catch (error) {
    say({ error: error.message === 'not a zip' ? 'That file is not a zip.' : 'That file could not be read.' });
  }
};
