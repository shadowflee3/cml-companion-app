// Puts what the game and cml.tools say into the form that `starMap` takes.

const word = (value, start) => String(value ?? '').replace(`${start}_`, '');

/** `you` from the game's own frame. `at` is when the frame was read, because the time that is left runs on. */
export function fromFrame(frame, at = Date.now()) {
  if (!frame) return null;
  const ship = frame.vehicle?.state;
  const travel = ship?.quantum_travel;
  const age = (Date.now() - at) / 1000;
  return {
    path: (frame.actor?.state?.location?.hierarchy ?? []).map((place) => place.display_name).filter(Boolean),
    ship: ship?.name,
    shipClass: ship?.class_name,
    isLanded: Boolean(ship?.flight?.state?.is_landed),
    quantum: word(travel?.state, 'QUANTUM_TRAVEL_STATE'),
    to: travel?.destination?.display_name,
    left: travel?.remaining_distance_m,
    eta: travel?.eta_seconds === undefined ? undefined : Math.max(0, travel.eta_seconds - age),
  };
}

function ago(iso) {
  const minutes = Math.floor((Date.now() - Date.parse(iso)) / 60000);
  return minutes < 1 ? 'just now' : `${minutes} min ago`;
}

/** Danger reports from cml.tools. One on another game server is no danger to you. */
export const fromReports = (reports) =>
  reports
    .filter(({ here }) => here !== false)
    .map(({ what, place, at, here }) => ({ what, place, ago: ago(at), isMaybe: here === null }));

/** The others in ships, with the place that they share. cml.tools leaves the place out for who may not see it. */
export const fromShips = (ships) =>
  ships.flatMap(({ location, crew }) => (location ? crew.filter(({ own }) => !own).map(({ name }) => ({ name, path: location.split(' > ') })) : []));
