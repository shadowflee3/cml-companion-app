/** What you chose stays in this browser. One that keeps nothing forgets it when the page closes. */
const KEPT = 'star map';
export const kept = { last: [], drives: {}, seen: {}, guide: null, start: null, isMoved: false };
try {
  Object.assign(kept, JSON.parse(localStorage.getItem(KEPT)));
} catch {
  // Nothing to read.
}
export function keep(change) {
  Object.assign(kept, change);
  try {
    localStorage.setItem(KEPT, JSON.stringify(kept));
  } catch {
    // This browser keeps nothing.
  }
}
