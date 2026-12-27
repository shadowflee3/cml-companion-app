// What the parts inside a ship look like, and where they go. Both kinds of drawing use this: our own schematic
// (schematic.js) and the ships that Sokren drew by hand (drawn-ship.js).

/**
 * What a drawing is made of, for its colors. Most are systems of the ship. `glass` is the cockpit, and `detail` the
 * fine lines on the hull.
 */
export const PARTS = [
  'hull', 'glass', 'detail', 'power', 'cooling', 'shields', 'quantum', 'radar', 'life', 'gravity', 'fuel', 'weapons',
  'thrusters', 'cargo',
];
export const partNumber = (system) => PARTS.indexOf(system);

/** Where a part sits: -1, 0 or 1 from left to right, from bottom to top, and from rear to front. */
export const sideOf = ({ sides }) => (sides.includes('left') ? -1 : sides.includes('right') ? 1 : 0);
export const heightOf = ({ sides }) => (sides.includes('top') ? 1 : sides.includes('bottom') ? -1 : 0);
export const alongOf = ({ sides }) => (sides.includes('front') ? 1 : sides.includes('rear') ? -1 : 0);

/** Where a component goes when the ship's data doesn't say: how far along, and how high. */
export const USUAL_PLACES = {
  radar: [0.37, 0.1], life: [0.22, -0.7], shield: [0.1, 0.9], gravity: [0.02, -1.1], cooler: [-0.07, 0.35],
  tank: [-0.03, -0.75], plant: [-0.2, 0.55], qtank: [-0.24, -0.95], drive: [-0.34, 0],
};

/** Several of a kind stand next to each other. */
export function spread(kind, k, count) {
  if (count === 2) return k ? 0.62 : -0.62;
  if (count > 2) return [-0.7, 0, 0.7][k % 3];
  return kind === 'life' ? 0.5 : 0;
}

const scaled = (radius, steps) => steps.map(([distance, r]) => [distance * radius, r * radius]);

function tank(length) {
  return (pen, place, r, part) => {
    const steps = [[-length, 0.31], [-length * 0.82, 0.62], [length * 0.82, 0.62], [length, 0.31]];
    pen.round(place, 'z', scaled(r, steps), part, 10);
  };
}

/** The look of each kind of component. */
export const COMPONENTS = {
  plant(pen, place, r, part) {
    const steps = [[-1.3, 0.55], [-1, 1], [-0.35, 1], [-0.3, 0.72], [0.3, 0.72], [0.35, 1], [1, 1], [1.3, 0.55]];
    pen.round(place, 'z', scaled(r, steps), part, 12);
  },
  cooler(pen, [x, y, z], r, part) {
    for (const t of [-0.75, -0.25, 0.25, 0.75]) pen.box([x, y, z + t * r], [r * 1.7, r * 1.5, r * 0.28], part);
    pen.box([x, y, z], [r * 0.8, r * 0.7, r * 1.9], part);
  },
  shield(pen, place, r, part) {
    pen.ball(place, r * 0.72, part);
    pen.hoop(place, r * 1.12, r * 0.12, part);
  },
  drive(pen, [x, y, z], r, part) {
    pen.hoop([x, y, z - r * 0.5], r * 1.05, r * 0.26, part);
    pen.hoop([x, y, z + r * 0.5], r * 1.05, r * 0.26, part);
    pen.round([x, y, z], 'z', scaled(r, [[-1.4, 0.25], [-0.4, 0.55], [0.4, 0.55], [1.4, 0.25]]), part, 10);
  },
  radar(pen, [x, y, z], r, part) {
    pen.round([x, y, z], 'z', scaled(r, [[-0.5, 0.3], [0, 0.35], [0.7, 1.15]]), part, 14);
    pen.ball([x, y, z + r * 0.8], r * 0.25, part);
  },
  life(pen, place, r, part) {
    pen.round(place, 'y', scaled(r, [[-1.1, 0.35], [-0.75, 0.7], [0.75, 0.7], [1.1, 0.35]]), part, 12);
  },
  gravity(pen, place, r, part) {
    pen.round(place, 'y', scaled(r, [[-0.25, 1.2], [0.25, 1.2]]), part, 16);
    pen.round(place, 'y', scaled(r, [[0.25, 0.5], [0.55, 0.35]]), part, 10);
  },
  tank: tank(2.4),
  qtank: tank(1.7),
};
