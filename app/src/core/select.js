// Selectors: how to point at atoms without knowing their numbers. A selector is a string,
// resolved against the scene as it is now:
//   N1                 an atom by id
//   nh3, from nh3      the atoms a fragment brought (history: true after any reaction)
//   N from nh3         those of one element
//   bonded to N1       the atoms bonded to it now;  H bonded to N1: of one element
//   nearest H to B1    the nearest atom of that element (or 'atom') to a point, outside it
//   piece of N1        the molecule the atom is in now
//   all                every atom
//   site               a label set earlier (see the 'label' command)
// Points (for placing, aiming, distances): a selector stands for the centroid of its atoms;
// also 'mid N1 B1' (the middle between two), or [x, y, z] in angstrom.
// Axes: 'nh3.lp' (lone pair: the most bonded atom of the fragment, the direction away from
// its bonds), 'bh3.normal' (normal of a planar fragment, either sign), or { from, to }
// (from a point towards another; what turns with it is the molecule `from` is in now).
import { BOHR_ANGSTROM } from '../units.js';
import { atom, centroid, sub, add, scale, norm, unit, eigenSym3 } from './geometry.js';

const ID = /^[A-Z][a-z]?\d+$/, EL = /^[A-Z][a-z]?$/;

export class SelectorError extends Error {}

export function resolve(ctx, sel) {
  const { w } = ctx, s = String(sel).trim();
  const byEl = (el, idx) => (el === 'atom' ? idx : idx.filter((i) => w.atoms[i].el === el));
  let m;
  if (s === 'all') return w.atoms.map((_, i) => i);
  if ((m = s.match(/^piece of (.+)$/))) {
    const p = new Set(resolve(ctx, m[1]).map((i) => ctx.pieces.of[i]));
    return w.atoms.map((_, i) => i).filter((i) => p.has(ctx.pieces.of[i]));
  }
  if ((m = s.match(/^(?:([A-Z][a-z]?|atom) )?bonded to (.+)$/))) {
    const base = new Set(resolve(ctx, m[2])), out = new Set();
    for (const i of base) for (const j of ctx.nb[i]) if (!base.has(j)) out.add(j);
    return byEl(m[1] ?? 'atom', [...out].sort((a, b) => a - b));
  }
  if ((m = s.match(/^nearest ([A-Z][a-z]?|atom) to (.+)$/))) {
    const base = new Set(safe(ctx, m[2]));
    const p = point(ctx, m[2]);
    let best = -1, bd = Infinity;
    for (const i of byEl(m[1], w.atoms.map((_, k) => k))) {
      if (base.has(i)) continue;
      const d = norm(sub(atom(w.x, i), p));
      if (d < bd) { bd = d; best = i; }
    }
    if (best < 0) throw new SelectorError(`no ${m[1]} other than ${m[2]}`);
    return [best];
  }
  if ((m = s.match(/^([A-Z][a-z]?) from (.+)$/))) return byEl(m[1], fragmentAtoms(ctx, m[2]));
  if ((m = s.match(/^from (.+)$/))) return fragmentAtoms(ctx, m[1]);
  if (w.labels[s]) return w.labels[s].map((id) => idx(ctx, id));
  if (ID.test(s)) return [idx(ctx, s)];
  if (w.fragments.some((f) => f.name === s)) return fragmentAtoms(ctx, s);
  throw new SelectorError(`unknown selector "${s}"`);
}

// a selector that may also be a bare point word; [] if it is not a selector
function safe(ctx, s) { try { return resolve(ctx, s); } catch { return []; } }

function idx(ctx, id) {
  const i = ctx.w.atoms.findIndex((a) => a.id === id);
  if (i < 0) throw new SelectorError(`no atom ${id}`);
  return i;
}

function fragmentAtoms(ctx, name) {
  const f = ctx.w.fragments.find((g) => g.name === name);
  if (!f) throw new SelectorError(`no fragment ${name}`);
  return f.atoms.map((id) => idx(ctx, id));
}

// exactly one atom, or an error listing the candidates
export function one(ctx, sel) {
  const r = resolve(ctx, sel);
  if (r.length !== 1) throw new SelectorError(r.length ? `"${sel}" is ambiguous: ${r.map((i) => ctx.w.atoms[i].id).join(', ')}` : `"${sel}" matches no atom`);
  return r[0];
}

// a point in bohr
export function point(ctx, p) {
  if (Array.isArray(p)) return p.map((v) => v / BOHR_ANGSTROM);
  const m = String(p).match(/^mid (\S+) (\S+)$/);
  if (m) return scale(add(point(ctx, m[1]), point(ctx, m[2])), 0.5);
  const r = resolve(ctx, p);
  if (!r.length) throw new SelectorError(`"${p}" matches no atom`);
  return centroid(ctx.w.x, r);
}

// { origin (bohr), dir (unit), twoSided, atoms (the fragment's, to move with it) }
export function axis(ctx, a) {
  const { w } = ctx;
  if (typeof a === 'object' && a && !Array.isArray(a)) {
    const o = point(ctx, a.from), t = point(ctx, a.to);
    return { origin: o, dir: unit(sub(t, o)), twoSided: false, atoms: safe(ctx, `piece of ${a.from}`) }; // turning it turns the molecule `from` is in
  }
  const m = String(a).match(/^(.+)\.(lp|normal)$/);
  if (!m) throw new SelectorError(`unknown axis "${a}": use fragment.lp, fragment.normal or { from, to }`);
  const atoms = fragmentAtoms(ctx, m[1]);
  if (m[2] === 'lp') {
    const inside = new Set(atoms);
    let c = -1, nmax = 0;
    for (const i of atoms) { const k = ctx.nb[i].filter((j) => inside.has(j)).length; if (k > nmax) { nmax = k; c = i; } }
    if (c < 0) throw new SelectorError(`${m[1]} has no bonds: no lone pair direction`);
    const o = atom(w.x, c);
    let s = [0, 0, 0];
    for (const j of ctx.nb[c]) if (inside.has(j)) s = add(s, unit(sub(atom(w.x, j), o)));
    // a planar or linear centre has its bonds summing to (nearly) nothing: no direction
    if (nmax > 1 && norm(s) < 0.25 * nmax / 3) throw new SelectorError(`${m[1]}: the bonds of ${w.atoms[c].id} are (nearly) planar, there is no lone pair direction`);
    return { origin: o, dir: unit(scale(s, -1)), twoSided: false, atoms, centre: w.atoms[c].id };
  }
  if (atoms.length < 3) throw new SelectorError(`${m[1]} has fewer than 3 atoms: no plane`);
  const c = centroid(w.x, atoms), M = [[0, 0, 0], [0, 0, 0], [0, 0, 0]];
  for (const i of atoms) { const d = sub(atom(w.x, i), c); for (let p = 0; p < 3; p++) for (let q = 0; q < 3; q++) M[p][q] += d[p] * d[q]; }
  const e = eigenSym3(M);
  // out-of-plane spread against in-plane spread
  if (e[0].value > 0.02 * e[1].value) throw new SelectorError(`${m[1]} is not planar (out of plane ${Math.sqrt(e[0].value / atoms.length) * BOHR_ANGSTROM} A rms)`);
  return { origin: c, dir: unit(e[0].vector), twoSided: true, atoms };
}
