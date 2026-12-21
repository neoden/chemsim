// A scene is one or two molecules of the library put side by side: elements and positions
// (bohr, centred on the centroid). It keeps no record of which atom came with which
// molecule: what fragments it is in is read from where its atoms are (fragments(), below).
import { NUMBERS, VALENCE, COVALENT, BOHR_ANGSTROM } from '../engine/src/units.js';
import { namesOf } from './atom-names.js';

// bohr between the facing atoms of two molecules when the second is added. Measured for
// BH3 + NH3 at 300 K: from 6 bohr they bind on their own within 0.1–3 ps, from 8 bohr they
// did not in 4 ps (6 runs), so bringing them together is left to the hand.
const GAP = 8.0;

function centred(bohr) {
  const n = bohr.length / 3, c = [0, 0, 0];
  for (let i = 0; i < bohr.length; i++) c[i % 3] += bohr[i] / n;
  // already centred: leave the numbers untouched (a shift in the last digit is enough to
  // rotate degenerate orbitals among themselves)
  if (Math.hypot(...c) < 1e-9) return Float64Array.from(bohr);
  return Float64Array.from(bohr, (v, i) => v - c[i % 3]);
}

// number of valence electrons, and the unpaired electrons a molecule has on its own:
// what the library says (O2: 2), otherwise one if the count is odd
const electronsOf = (m) => m.elements.reduce((s, el) => s + VALENCE[NUMBERS[el]], 0) - (m.charge || 0);
export const unpairedOf = (m) => m.unpaired ?? electronsOf(m) % 2;

// The unpaired electrons two molecules have together: for two that each have some, the
// difference, their spins opposite, which is the arrangement that lets them form a bond.
export const unpairedTogether = (one, other) => (one && other ? Math.abs(one - other) : one + other);

// first, second: library entries with .bohr; second may be null.
// scene.unpaired is the number of unpaired electrons the scene starts with: a molecule's
// own; for two molecules with unpaired electrons the difference, i.e. their spins opposite,
// which is the arrangement that lets them form a bond.
export function buildScene(first, second) {
  if (!second) {
    return {
      key: first.key, name: first.name, note: first.note, charge: first.charge || 0, elements: first.elements,
      numbers: first.elements.map((el) => NUMBERS[el]), positions: centred(first.bohr),
      electrons: electronsOf(first), unpaired: unpairedOf(first),
    };
  }
  const u1 = unpairedOf(first), u2 = unpairedOf(second);
  // the second molecule goes to +x of the first, as in the library orientation: for
  // BH3 + NH3 that points the nitrogen lone pair at the empty orbital of boron
  const a = centred(first.bohr), b = centred(second.bohr);
  let right = -Infinity, left = Infinity;
  for (let i = 0; i < a.length; i += 3) right = Math.max(right, a[i]);
  for (let i = 0; i < b.length; i += 3) left = Math.min(left, b[i]);
  const shift = right - left + GAP, all = new Float64Array(a.length + b.length);
  all.set(a);
  for (let i = 0; i < b.length; i++) all[a.length + i] = b[i] + (i % 3 === 0 ? shift : 0);
  const elements = [...first.elements, ...second.elements];
  return {
    key: `${first.key}+${second.key}`, name: `${first.name} + ${second.name}`, note: '', charge: (first.charge || 0) + (second.charge || 0),
    elements, numbers: elements.map((el) => NUMBERS[el]), positions: centred(all),
    electrons: electronsOf(first) + electronsOf(second), unpaired: unpairedTogether(u1, u2),
  };
}

// The molecule under the editor's hands: any atoms, with the positions (bohr) as they are
// (the editor keeps it centred itself, and not while an atom is being dragged).
export function looseScene(elements, positions, charge = 0) {
  const electrons = electronsOf({ elements, charge });
  return {
    key: 'edit', name: '', note: '', charge, elements: [...elements], numbers: elements.map((el) => NUMBERS[el]), positions: Float64Array.from(positions),
    electrons, unpaired: electrons % 2,
  };
}

// Whether two atoms of a scene count as bonded: closer than 1.3 times the sum of their
// covalent radii, and never less than 1.05 A (a vibrating H2 stretches past 0.81 A, which
// the radii alone would call broken). This is the engine's rule for a geometry it judges
// afresh (engine/core/src/bonds.rs).
function areBonded(scene, first, second) {
  const p = scene.positions;
  const dx = p[3 * first] - p[3 * second];
  const dy = p[3 * first + 1] - p[3 * second + 1];
  const dz = p[3 * first + 2] - p[3 * second + 2];
  const separation = Math.hypot(dx, dy, dz) * BOHR_ANGSTROM;
  const radii = COVALENT[NUMBERS[scene.elements[first]]] + COVALENT[NUMBERS[scene.elements[second]]];
  return separation < Math.max(1.05, 1.3 * radii);
}

// The fragments a scene is in: the atoms that bonds join together. A fragment is a molecule,
// an ion, a radical or an atom on its own. Nothing of it is kept: it is read from where the
// atoms are, so after a molecule falls apart each part is a fragment, and two that have
// joined are one.
// Returns { fragmentOf: for every atom the number of its fragment, count }. Fragments are
// numbered in the order of their first atoms.
// A run has the engine's own reading, which remembers the bonds of the step before so that
// a bond stretching near the limit does not flicker: see fragmentsNow in main.js.
export function fragments(scene) {
  const atomCount = scene.elements.length;
  const fragmentOf = new Int32Array(atomCount).fill(-1);
  let count = 0;
  for (let start = 0; start < atomCount; start++) {
    if (fragmentOf[start] >= 0) continue;
    // everything that can be reached from this atom through bonds is its fragment
    fragmentOf[start] = count;
    const toVisit = [start];
    while (toVisit.length) {
      const atom = toVisit.pop();
      for (let other = 0; other < atomCount; other++) {
        if (fragmentOf[other] >= 0) continue;
        if (!areBonded(scene, atom, other)) continue;
        fragmentOf[other] = count;
        toVisit.push(other);
      }
    }
    count++;
  }
  return { fragmentOf, count };
}

// The names of the atoms of a scene: those its world has given them (a run whose atoms were
// added or removed, a scenario an agent loaded), or else the names a world started from this
// scene gives (atom-names.js).
export function idsOf(scene) {
  return scene.ids ?? namesOf(scene.elements);
}

// The bonded pairs of a scene, each as the places of its two atoms, the lower first: read
// from where the atoms are, by the rule fragments() goes by. A run has the engine's own.
export function bondsOf(scene) {
  const bonds = [];
  const atomCount = scene.elements.length;
  for (let first = 0; first < atomCount; first += 1) {
    for (let second = first + 1; second < atomCount; second += 1) {
      if (areBonded(scene, first, second)) bonds.push([first, second]);
    }
  }
  return bonds;
}

// A reading of fragments from the number of its fragment for every atom.
export function readingOf(fragmentOf) {
  let count = 0;
  for (const fragment of fragmentOf) count = Math.max(count, fragment + 1);
  return { fragmentOf, count };
}

// For the picture of an orbital: for every atom 0 or 1, which of the two fragments of the
// scene it is in, so that the parts of the orbital on each can be told apart. A scene that
// is in one fragment, or in more than two, is drawn as one: every atom is 0.
export function marksOfTwo(reading) {
  const marks = new Uint8Array(reading.fragmentOf.length);
  if (reading.count !== 2) return marks;
  reading.fragmentOf.forEach((fragment, atom) => {
    marks[atom] = fragment;
  });
  return marks;
}

// The formula of some atoms of a scene, in Hill order: carbon first, then hydrogen, then the
// rest by the alphabet; without carbon, everything by the alphabet.
export function formulaOf(elements) {
  const countOf = {};
  for (const element of elements) countOf[element] = (countOf[element] || 0) + 1;
  const hasCarbon = countOf.C > 0;
  const rank = (element) => {
    if (element === 'C') return 0;
    if (element === 'H' && hasCarbon) return 1;
    return 2;
  };
  const ordered = Object.keys(countOf).sort((a, b) => rank(a) - rank(b) || a.localeCompare(b));
  return ordered.map((element) => element + (countOf[element] > 1 ? countOf[element] : '')).join('');
}

// What the scene consists of right now, as the formulas of its fragments, equal ones
// counted: 'H2O + H4N', '2 H2'. reading: the fragments, if they were read already.
export function composition(scene, reading = fragments(scene)) {
  const timesSeen = new Map();
  for (let fragment = 0; fragment < reading.count; fragment++) {
    const elements = scene.elements.filter((_, atom) => reading.fragmentOf[atom] === fragment);
    const formula = formulaOf(elements);
    timesSeen.set(formula, (timesSeen.get(formula) || 0) + 1);
  }
  const written = [];
  for (const [formula, times] of timesSeen) {
    written.push(times > 1 ? `${times} ${formula}` : formula);
  }
  return written.join(' + ');
}

// positions with every atom for which member(k) is true moved by `delta`
export function translated(scene, member, delta) {
  const p = Float64Array.from(scene.positions);
  for (let k = 0; k < scene.elements.length; k++) if (member(k)) for (let c = 0; c < 3; c++) p[3 * k + c] += delta[c];
  return p;
}

// Turns put together into one. A turn is kept as a quaternion [w, x, y, z]; NO_TURN is the
// turn that turns nothing. The turns are right-handed, as those of `rotated` below and of
// the engine's action `rotate`.
export const NO_TURN = [1, 0, 0, 0];

// The turn that is `before` followed by a turn about the unit axis by the angle, radians.
export function thenTurned(before, axis, angle) {
  const half = angle / 2;
  const sine = Math.sin(half);
  const [w2, x2, y2, z2] = [Math.cos(half), axis[0] * sine, axis[1] * sine, axis[2] * sine];
  const [w1, x1, y1, z1] = before;
  // the product of the two quaternions, the later turn on the left
  return [
    w2 * w1 - x2 * x1 - y2 * y1 - z2 * z1,
    w2 * x1 + x2 * w1 + y2 * z1 - z2 * y1,
    w2 * y1 - x2 * z1 + y2 * w1 + z2 * x1,
    w2 * z1 + x2 * y1 - y2 * x1 + z2 * w1,
  ];
}

// A turn as one turn about an axis: { axis (unit), angle (radians, not negative) }.
export function asOneTurn(turn) {
  const [w, x, y, z] = turn;
  const sine = Math.hypot(x, y, z);
  const angle = 2 * Math.atan2(sine, w);
  // a turn by nothing has no axis of its own
  if (sine < 1e-12) return { axis: [0, 0, 1], angle: 0 };
  return { axis: [x / sine, y / sine, z / sine], angle };
}

// positions with the atoms for which member(k) is true rotated about their own centroid:
// by `a` about unit axis u, then by `b` about unit axis w
export function rotated(scene, member, u, a, w, b) {
  const p = Float64Array.from(scene.positions), c = [0, 0, 0];
  let n = 0;
  for (let k = 0; k < scene.elements.length; k++) if (member(k)) { n++; for (let d = 0; d < 3; d++) c[d] += p[3 * k + d]; }
  const rot = (v, axis, angle) => {
    const cs = Math.cos(angle), sn = Math.sin(angle), dt = axis[0] * v[0] + axis[1] * v[1] + axis[2] * v[2];
    const cr = [axis[1] * v[2] - axis[2] * v[1], axis[2] * v[0] - axis[0] * v[2], axis[0] * v[1] - axis[1] * v[0]];
    return v.map((x, i) => x * cs + cr[i] * sn + axis[i] * dt * (1 - cs));
  };
  for (let k = 0; k < scene.elements.length; k++) if (member(k)) {
    const v = rot(rot([0, 1, 2].map((d) => p[3 * k + d] - c[d] / n), u, a), w, b);
    for (let d = 0; d < 3; d++) p[3 * k + d] = c[d] / n + v[d];
  }
  return p;
}

// positions with the atoms for which member(k) is true turned about the line through
// `center` along the unit `axis`, by `angle` radians, right-handed: as the engine's action
// `rotate` turns them.
export function turnedAbout(scene, member, center, axis, angle) {
  const positions = Float64Array.from(scene.positions);
  const cosine = Math.cos(angle);
  const sine = Math.sin(angle);
  for (let atom = 0; atom < scene.elements.length; atom += 1) {
    if (!member(atom)) continue;
    const fromCenter = [0, 1, 2].map((part) => positions[3 * atom + part] - center[part]);
    const along = axis[0] * fromCenter[0] + axis[1] * fromCenter[1] + axis[2] * fromCenter[2];
    const across = [
      axis[1] * fromCenter[2] - axis[2] * fromCenter[1],
      axis[2] * fromCenter[0] - axis[0] * fromCenter[2],
      axis[0] * fromCenter[1] - axis[1] * fromCenter[0],
    ];
    for (let part = 0; part < 3; part += 1) {
      const turned = fromCenter[part] * cosine + across[part] * sine + axis[part] * along * (1 - cosine);
      positions[3 * atom + part] = center[part] + turned;
    }
  }
  return positions;
}

// Where the middle of a molecule goes when it is added to a scene: beside what is there, in
// the direction `rightward` (a unit vector), on the line through the middle of the scene,
// so far that GAP is left between the two along that direction. No atom of the molecule is
// then nearer than GAP to an atom of the scene.
// molecule: the positions of its atoms about their own middle, bohr, flat. Answers the
// place of its middle in the coordinates of the scene.
export function placeBeside(scene, molecule, rightward) {
  const along = (positions, atom) => (
    positions[3 * atom] * rightward[0] + positions[3 * atom + 1] * rightward[1] + positions[3 * atom + 2] * rightward[2]
  );
  const atomsThere = scene.positions.length / 3;
  // into a scene with nothing in it: at the point the view looks at
  if (atomsThere === 0) return [0, 0, 0];
  const middle = [0, 0, 0];
  let farthestThere = -Infinity;
  for (let atom = 0; atom < atomsThere; atom += 1) {
    for (let part = 0; part < 3; part += 1) middle[part] += scene.positions[3 * atom + part] / atomsThere;
    farthestThere = Math.max(farthestThere, along(scene.positions, atom));
  }
  let nearestOfNew = Infinity;
  for (let atom = 0; atom < molecule.length / 3; atom += 1) {
    nearestOfNew = Math.min(nearestOfNew, along(molecule, atom));
  }
  const middleAlong = middle[0] * rightward[0] + middle[1] * rightward[1] + middle[2] * rightward[2];
  const shift = farthestThere - middleAlong - nearestOfNew + GAP;
  return middle.map((part, index) => part + shift * rightward[index]);
}

// The positions of a molecule about their own middle (bohr, flat).
export function aboutItsMiddle(positions) {
  return centred(positions);
}

// The two atoms nearest to each other, one of those for which member(k) is true and one of
// the others: { from, to, distance (bohr) }, or null if either set is empty.
export function nearestAcross(scene, member) {
  const positions = scene.positions;
  let nearest = null;
  for (let own = 0; own < scene.elements.length; own += 1) {
    if (!member(own)) continue;
    for (let other = 0; other < scene.elements.length; other += 1) {
      if (member(other)) continue;
      const distance = Math.hypot(
        positions[3 * own] - positions[3 * other],
        positions[3 * own + 1] - positions[3 * other + 1],
        positions[3 * own + 2] - positions[3 * other + 2],
      );
      if (!nearest || distance < nearest.distance) nearest = { from: own, to: other, distance };
    }
  }
  return nearest;
}
