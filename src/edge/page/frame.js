// Reads the game's own frame. The app leaves out every value that is empty, false or 0, so inside a part that is there,
// a missing value means "no" or 0. A part that isn't there at all isn't known.

/** The ship you control, or null. */
export const ship = (frame) => frame?.vehicle?.state ?? null;

/** The end of one of CIG's long names: `word('VEHICLE_MASTER_MODE_SCM', 'VEHICLE_MASTER_MODE')` is `SCM`. */
export const word = (value, start) => String(value ?? '').replace(start + '_', '');

const MASTER_MODES = { NAVIGATION: 'NAV', SCM: 'SCM', STEALTH: 'Stealth' };
export const masterMode = (frame) =>
  MASTER_MODES[word(ship(frame)?.master_mode?.mode, 'VEHICLE_MASTER_MODE')] ?? null;

const SEAT_MODES = {
  INACTIVE: 'No mode', FLIGHT: 'Flying', COMBAT: 'Guns', TURRET: 'Turret', MISSILE: 'Missiles', SCANNING: 'Scanning',
  MINING: 'Mining', QUANTUM_NAVIGATION: 'Quantum', REFUEL: 'Refuelling', SALVAGE: 'Salvage',
};
export const seatMode = (frame) => SEAT_MODES[word(frame?.actor?.state?.operator_mode, 'ACTOR_OPERATOR_MODE')] ?? null;

const ROLES = { PILOT: 'Pilot', GUNNER: 'Gunner', CREW: 'Crew' };
export const role = (frame) => ROLES[word(frame?.actor?.state?.crew_role, 'ACTOR_CREW_ROLE')] ?? null;

/** OFF, IDLE, ALIGNING, TRAVELING or COOLDOWN. Empty without a quantum drive. */
export const quantumState = (frame) => word(ship(frame)?.quantum_travel?.state, 'QUANTUM_TRAVEL_STATE');
export const QUANTUM_WORDS = {
  OFF: 'Off', IDLE: 'Ready', ALIGNING: 'Lining up', TRAVELING: 'Jumping', COOLDOWN: 'Cooling down',
};

const PARTS = { DEPLOYED: 'Out', RETRACTED: 'In', DEPLOYING: 'Moving', RETRACTING: 'Moving' };
/** Where the landing gear, the VTOL engines or the wings are: `gear`, `vtol` or `transformation`. */
export const movingPart = (frame, name) =>
  PARTS[word(ship(frame)?.flight?.state?.[name], 'VEHICLE_COMPONENT_DEPLOYMENT_STATE')] ?? null;

/** NOMINAL, OFF, MINOR_ON, MINOR_FLASHING, MAJOR_ON or MAJOR_FLASHING. */
export const lamp = (frame, name) => word(ship(frame)?.annunciators?.[name], 'ANNUNCIATOR_STATE');
export const isLit = (state) => /^(MINOR|MAJOR)/.test(state);

/** Hydrogen reads 0 in every seat but the pilot's, and with the engines off. Then it isn't known. */
export function hydrogen(frame) {
  const now = ship(frame);
  const instruments = now?.flight?.instruments;
  const isReadable = role(frame) === 'Pilot' && (!now.power || now.power.engines);
  return instruments && isReadable ? instruments.hydrogen_fuel ?? 0 : null;
}

/** The shield sides: one all round, two (front, back), or four (front, back, left, right). Null without shields. */
export function shieldFaces(frame) {
  const shields = ship(frame)?.shields;
  return shields ? shields.faces ?? [shields.level ?? 0] : null;
}
export const FACE_NAMES = { 1: ['all round'], 2: ['front', 'back'], 4: ['front', 'back', 'left', 'right'] };

/** A gauge of the game from 0 to 1. */
export const ratio = (gauge) => (gauge?.max > 0 ? (gauge.current ?? 0) / gauge.max : null);
export const percent = (value) => (Number.isFinite(value) ? Math.round(value * 100) : null);

export function metres(value) {
  const size = Math.abs(value);
  if (size >= 1e9) return `${(value / 1e9).toFixed(1)} Gm`;
  if (size >= 1e6) return `${(value / 1e6).toFixed(1)} Mm`;
  if (size >= 1e4) return `${(value / 1e3).toFixed(1)} km`;
  return `${Math.round(value)} m`;
}

export const degrees = (value) => `${Math.round(value ?? 0)}\u00b0`;

/** 75 seconds are 1:15. */
export function clock(seconds) {
  const all = Math.max(0, Math.floor(seconds));
  const two = (n) => String(n).padStart(2, '0');
  const [hours, minutes] = [Math.floor(all / 3600), Math.floor(all / 60) % 60];
  return hours ? `${hours}:${two(minutes)}:${two(all % 60)}` : `${minutes}:${two(all % 60)}`;
}

export function ago(ms) {
  const minutes = Math.floor(ms / 60000);
  if (minutes < 1) return 'just now';
  return minutes < 60 ? `${minutes} min ago` : `${Math.floor(minutes / 60)} h ago`;
}

export function until(ms) {
  const minutes = Math.max(0, Math.round(ms / 60000));
  const [days, hours] = [Math.floor(minutes / 1440), Math.floor(minutes / 60)];
  if (days) return days === 1 ? '1 day' : `${days} days`;
  return hours ? `${hours} h ${minutes % 60} min` : `${minutes} min`;
}

export const capital = (text) => text.charAt(0).toUpperCase() + text.slice(1);
