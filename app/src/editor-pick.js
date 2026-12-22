// What is under the pointer in the molecule editor: an atom or a bond of the skeleton. No
// DOM: it works on where the atoms are on the screen, so it runs in Node as well.
//
//   points   for each atom [x, y, depth]: its place on the screen, px, and how far it is
//            from the viewer
//   discs    for each atom the radius of the disc it is drawn as, px
//   bonds    [[first, second, order]], as editor.js has them
//
// The rule, in this order:
//   1. an atom, where the pointer is on its disc;
//   2. a bond, where the pointer is near its middle part;
//   3. an atom, where the pointer is in the wider ring around it.
// So what is seen is what is hit: the disc of an atom is the atom, and what shows of a bond
// between two discs is the bond, also where the bond is short on the screen or is looked at
// nearly from its end. And an atom is still easy to hit where nothing else is near.

// How far from its nucleus an atom is hit where no bond is nearer, px.
const ATOM_WITHIN = 13;
// Of atoms about this much apart in distance from the pointer, px, the one nearer to the
// viewer is taken.
const ABOUT_AS_CLOSE = 4;
// How far from its line a bond is hit, px, and the part of it that is hit: the ends belong
// to the atoms.
const BOND_WITHIN = 6;
const BOND_FROM = 0.2;
const BOND_TO = 0.8;

// The atom within reach(atom) px of (x, y): the nearest, and of those about as near the
// one in front. -1 for none. except: an atom that is not taken.
function atomWithin(points, x, y, reach, except) {
  let best = -1;
  let bestDistance = Infinity;
  let bestDepth = Infinity;
  points.forEach(([atomX, atomY, depth], atom) => {
    if (atom === except) return;
    const distance = Math.hypot(atomX - x, atomY - y);
    if (distance >= reach(atom)) return;
    const isClearlyNearer = distance < bestDistance - ABOUT_AS_CLOSE;
    const isAboutAsNearAndInFront = distance < bestDistance + ABOUT_AS_CLOSE && depth < bestDepth;
    if (isClearlyNearer || isAboutAsNearAndInFront) {
      best = atom;
      bestDistance = distance;
      bestDepth = depth;
    }
  });
  return best;
}

// The atom the pointer is near, whatever bonds there are: -1 for none. except: an atom
// that is not taken (the one a bond is being drawn from).
export function atomNear(points, x, y, except = -1) {
  return atomWithin(points, x, y, () => ATOM_WITHIN, except);
}

// The bond whose middle part the pointer is near: its number, -1 for none.
export function bondNear(points, bonds, x, y) {
  let best = -1;
  let bestDistance = BOND_WITHIN;
  bonds.forEach(([first, second], bond) => {
    const [x1, y1] = points[first];
    const [x2, y2] = points[second];
    const lengthSquared = (x2 - x1) ** 2 + (y2 - y1) ** 2 || 1;
    // how far along the bond the pointer is, 0 at the first atom and 1 at the second
    const along = ((x - x1) * (x2 - x1) + (y - y1) * (y2 - y1)) / lengthSquared;
    if (along < BOND_FROM || along > BOND_TO) return;
    const distance = Math.hypot(x - x1 - along * (x2 - x1), y - y1 - along * (y2 - y1));
    if (distance < bestDistance) {
      bestDistance = distance;
      best = bond;
    }
  });
  return best;
}

// What the pointer is on: { atom, bond }, each a number or -1; at most one of them is not -1.
export function targetAt(points, discs, bonds, x, y) {
  const onDisc = atomWithin(points, x, y, (atom) => discs[atom], -1);
  if (onDisc >= 0) return { atom: onDisc, bond: -1 };
  const bond = bondNear(points, bonds, x, y);
  if (bond >= 0) return { atom: -1, bond };
  return { atom: atomNear(points, x, y), bond: -1 };
}
