// Which atoms are bonded now, and what follows from it: the pieces (the molecules as they
// are at this moment) and the events of a step (a bond formed or broken).
//
// A bond is judged by the distance against the sum of covalent radii r. With hysteresis, so
// that a bond stretching back and forth near the limit does not flicker:
//   forms when d < max(1.0 A, 1.2 r), breaks when d > max(1.25 A, 1.45 r).
// For a fresh judgement (no previous graph) the middle: d < max(1.05 A, 1.3 r), as in ../scene.js.
// B–N (r 1.55 A): forms at 1.86 A, breaks at 2.25 A; the adduct has 1.66 A. H–H: forms at
// 1.0 A, breaks at 1.25 A (H2 has 0.74 A and stretches past 0.81 A when it vibrates).
import { NUMBERS, COVALENT, BOHR_ANGSTROM } from '../units.js';

const key = (i, j) => (i < j ? `${i}-${j}` : `${j}-${i}`);
const FRESH = [1.05, 1.3], FORM = [1.0, 1.2], BREAK = [1.25, 1.45];
export const RULE = 'distance against the sum of covalent radii r (Cordero): forms below max(1.0 A, 1.2 r), breaks above max(1.25 A, 1.45 r); judged afresh: below max(1.05 A, 1.3 r)';

// set of 'i-j' keys (i < j, atom indices)
export function bondGraph(atoms, x, prev = null) {
  const n = atoms.length, r = atoms.map((a) => COVALENT[NUMBERS[a.element]]), bonds = new Set();
  for (let i = 0; i < n; i++) for (let j = i + 1; j < n; j++) {
    const d = Math.hypot(x[3 * i] - x[3 * j], x[3 * i + 1] - x[3 * j + 1], x[3 * i + 2] - x[3 * j + 2]) * BOHR_ANGSTROM;
    const s = r[i] + r[j], [lo, k] = !prev ? FRESH : prev.has(key(i, j)) ? BREAK : FORM;
    if (d < Math.max(lo, k * s)) bonds.add(key(i, j));
  }
  return bonds;
}

export const bondPairs = (bonds) => [...bonds].map((b) => b.split('-').map(Number));

export function neighbours(bonds, n) {
  const nb = Array.from({ length: n }, () => []);
  for (const [i, j] of bondPairs(bonds)) { nb[i].push(j); nb[j].push(i); }
  return nb;
}

// for every atom the number of its piece, and the pieces as lists of atom indices
export function piecesOf(bonds, n) {
  const p = Array.from({ length: n }, (_, i) => i);
  const find = (i) => (p[i] === i ? i : (p[i] = find(p[i])));
  for (const [i, j] of bondPairs(bonds)) p[find(i)] = find(j);
  const groups = new Map();
  for (let i = 0; i < n; i++) { const r = find(i); if (!groups.has(r)) groups.set(r, []); groups.get(r).push(i); }
  const list = [...groups.values()], of = new Int32Array(n);
  list.forEach((g, k) => { for (const i of g) of[i] = k; });
  return { of, list };
}

// formula of a set of atoms: carbon first, then hydrogen, then the rest alphabetically
// (Hill order; without carbon everything alphabetical)
export function formula(atoms, idx) {
  const n = {};
  for (const i of idx) n[atoms[i].element] = (n[atoms[i].element] || 0) + 1;
  const els = Object.keys(n).sort((a, b) => {
    if (n.C) { const o = (e) => (e === 'C' ? 0 : e === 'H' ? 1 : 2); if (o(a) !== o(b)) return o(a) - o(b); }
    return a.localeCompare(b);
  });
  return els.map((e) => e + (n[e] > 1 ? n[e] : '')).join('');
}

export function composition(atoms, pieces) {
  const count = new Map();
  for (const g of pieces.list) { const f = formula(atoms, g); count.set(f, (count.get(f) || 0) + 1); }
  return [...count].map(([f, k]) => (k > 1 ? `${k} ${f}` : f)).join(' + ');
}

// what changed between two graphs: [{ type: 'bond-formed' | 'bond-broken', atoms: [id, id] }]
export function bondEvents(atoms, before, after) {
  const ev = [];
  for (const b of after) if (!before.has(b)) ev.push({ type: 'bond-formed', atoms: b.split('-').map((i) => atoms[i].id) });
  for (const b of before) if (!after.has(b)) ev.push({ type: 'bond-broken', atoms: b.split('-').map((i) => atoms[i].id) });
  return ev;
}

// the world's bond graph: the remembered one, or a fresh judgement when there is none (at the
// start, after a load, after atoms were moved or added by hand)
export function bondsOf(w) {
  w.bonds ??= bondGraph(w.atoms, w.x);
  return w.bonds;
}

export const bondKey = key;
