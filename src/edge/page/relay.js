// The way between this page and CML Companion on your PC when the page comes from cml.tools: for iCUE's URL widget, which
// wants https, or for a tablet. cml.tools passes the lines on and can't read them. They are closed with a key that is only
// in your link, after the #, and a browser never sends that part to a site. The app does the same in relay.rs and seal.rs.

const text = new TextEncoder();
const NUMBER = 12;
/** The app says something at least every 2 seconds. After this long without a word it is gone. */
const SILENCE_MS = 8000;
const ANSWER_MS = 30000;

const bytesOf = (line) => Uint8Array.from(atob(line), (letter) => letter.charCodeAt(0));
const lineOf = (bytes) => btoa(Array.from(bytes, (byte) => String.fromCharCode(byte)).join(''));
const hexadecimal = (bytes) => Array.from(bytes, (byte) => byte.toString(16).padStart(2, '0')).join('');

/** What follows from the key in the link: the name of the room at cml.tools, and a key for each direction. */
export async function keysOf(linkKey) {
  const key = await crypto.subtle.importKey('raw', text.encode(linkKey), 'HKDF', false, ['deriveBits']);
  const derive = async (what, length) => {
    const how = { name: 'HKDF', hash: 'SHA-256', salt: text.encode('cml-edge'), info: text.encode(what) };
    return new Uint8Array(await crypto.subtle.deriveBits(how, key, length * 8));
  };
  const aes = async (what, use) => crypto.subtle.importKey('raw', await derive(what, 32), 'AES-GCM', false, [use]);
  return {
    room: hexadecimal(await derive('room', 16)),
    toPage: await aes('to page', 'decrypt'),
    toApp: await aes('to app', 'encrypt'),
  };
}

export async function close({ toApp }, words, number = crypto.getRandomValues(new Uint8Array(NUMBER))) {
  const closed = await crypto.subtle.encrypt({ name: 'AES-GCM', iv: number }, toApp, text.encode(words));
  return lineOf([...number, ...new Uint8Array(closed)]);
}

export async function open({ toPage }, line) {
  const bytes = bytesOf(line);
  const how = { name: 'AES-GCM', iv: bytes.subarray(0, NUMBER) };
  return new TextDecoder().decode(await crypto.subtle.decrypt(how, toPage, bytes.subarray(NUMBER)));
}

/** The same two functions as `here` in link.js. */
export function relayed(linkKey) {
  const keys = keysOf(linkKey);
  const address = async () => `/api/edge/${(await keys).room}`;
  /** From the newest reading. The app takes an ask only with a stamp of the last few seconds. */
  let stamp = null;
  const waiting = new Map();

  async function readings(onReading, signal) {
    const stop = new AbortController();
    signal.addEventListener('abort', () => stop.abort());
    let silence = null;
    const heard = () => {
      clearTimeout(silence);
      silence = setTimeout(() => stop.abort(), SILENCE_MS);
    };
    try {
      heard();
      const answer = await fetch(await address(), { signal: stop.signal });
      if (!answer.ok) return;
      await eachLine(answer, async (line) => {
        const { answer: id, body, stamp: newest, ...reading } = JSON.parse(await open(await keys, line));
        heard();
        if (id) {
          waiting.get(id)?.(body);
          return;
        }
        stamp = newest;
        onReading(reading);
      });
    } finally {
      clearTimeout(silence);
      stamp = null;
    }
  }

  async function ask(path, body) {
    if (!stamp) throw new Error('The app isn’t there.');
    const id = hexadecimal(crypto.getRandomValues(new Uint8Array(8)));
    const answered = new Promise((done, fail) => {
      waiting.set(id, done);
      setTimeout(() => fail(new Error('No answer.')), ANSWER_MS);
    });
    try {
      const line = await close(await keys, JSON.stringify({ id, stamp, path, body }));
      const sent = await fetch(await address(), { method: 'POST', body: line });
      if (!sent.ok) throw new Error('The app isn’t there.');
      return await answered;
    } finally {
      waiting.delete(id);
    }
  }

  return { readings, ask };
}

/** Calls `onLine` for each line of an answer that goes on and on. */
export async function eachLine(answer, onLine) {
  const reader = answer.body.pipeThrough(new TextDecoderStream()).getReader();
  let rest = '';
  for (;;) {
    const { done, value } = await reader.read();
    if (done) return;
    const lines = (rest + value).split('\n');
    rest = lines.pop();
    for (const line of lines) if (line) await onLine(line);
  }
}
