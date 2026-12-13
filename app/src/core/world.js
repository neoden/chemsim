// The state of a scene as plain data: everything a run needs to go on, and nothing else.
// It is saved to JSON and loaded back as it is; the core never keeps physics anywhere else.
//
// Atom ids are the element and a running number per element over the whole scene (B1, N1,
// H1…H6): the element is the only thing about an atom that never changes, so the id never
// becomes untrue. Numbers are not reused. A fragment is a historical set: the atoms that
// one command added. Which molecule an atom belongs to now is state, see bonds.js.
import { NUMBERS, VALENCE, MASS_AMU, AMU, BOHR_ANGSTROM } from '../units.js';

export function emptyWorld(seed = 1) {
  return {
    version: 1,
    atoms: [], // { id, el, frag }
    x: new Float64Array(0), // bohr
    v: new Float64Array(0), // atomic units
    f: null, // forces at x, hartree/bohr: part of the state (velocity Verlet carries them over)
    epot: 0, // hartree, engine energy plus the wall
    fragments: [], // { name, key, charge, unpaired, atoms: [ids] }
    counters: {}, // element -> last number used
    labels: {}, // name -> [ids]
    charge: 0,
    unpaired: 0,
    params: {
      dt: 0.5, // fs
      thermostat: true,
      temperature: 300, // K
      tau: 100, // fs
      etemp: 300, // K, electronic temperature
      wall: { radius: null, center: [0, 0, 0], k: 0.1 }, // radius in bohr, null: no wall; k in hartree/bohr^2
    },
    seed,
    rng: seed >>> 0,
    time: 0, // fs
    steps: 0,
  };
}

export const numbersOf = (w) => w.atoms.map((a) => NUMBERS[a.el]);
export const massesOf = (w) => Float64Array.from(w.atoms, (a) => MASS_AMU[NUMBERS[a.el]] * AMU);
export const indexOf = (w, id) => w.atoms.findIndex((a) => a.id === id);

export const electronsOf = (elements, charge = 0) => elements.reduce((s, el) => s + VALENCE[NUMBERS[el]], 0) - charge;

// the fewest unpaired electrons fragments with these counts can have together: spins opposite
// where that helps, which is the arrangement that lets them bond
export function pairUp(counts) {
  let best = Infinity;
  const n = counts.length;
  for (let mask = 0; mask < 1 << Math.min(n, 16); mask++) {
    let s = 0;
    counts.forEach((u, k) => { s += (mask >> k) & 1 ? -u : u; });
    best = Math.min(best, Math.abs(s));
  }
  return n ? best : 0;
}

export function recount(w) {
  w.charge = w.fragments.reduce((s, f) => s + f.charge, 0);
  w.unpaired = pairUp(w.fragments.map((f) => f.unpaired));
}

const grow = (a, extra) => { const b = new Float64Array(a.length + extra); b.set(a); return b; };

// adds the atoms of a library entry, positions in angstrom as given; returns the fragment
export function addAtoms(w, { key, name, elements, xyz, charge = 0, unpaired }) {
  let fname = name;
  if (!fname) {
    fname = key;
    for (let k = 2; w.fragments.some((f) => f.name === fname); k++) fname = `${key}#${k}`;
  } else if (w.fragments.some((f) => f.name === fname)) throw new Error(`there is already a fragment called ${fname}`);
  if (/^[A-Z][a-z]?\d+$/.test(fname)) throw new Error(`${fname} looks like an atom id: pick another name`);
  const ids = elements.map((el) => { w.counters[el] = (w.counters[el] ?? 0) + 1; return el + w.counters[el]; });
  const n0 = w.atoms.length;
  w.x = grow(w.x, xyz.length);
  w.v = grow(w.v, xyz.length);
  for (let k = 0; k < xyz.length; k++) w.x[3 * n0 + k] = xyz[k] / BOHR_ANGSTROM;
  elements.forEach((el, k) => w.atoms.push({ id: ids[k], el, frag: fname }));
  const frag = { name: fname, key, charge, unpaired: unpaired ?? electronsOf(elements, charge) % 2, atoms: ids };
  w.fragments.push(frag);
  w.f = null;
  recount(w);
  return frag;
}

export function removeAtoms(w, idx) {
  const gone = new Set(idx), keep = w.atoms.map((_, i) => i).filter((i) => !gone.has(i));
  const pick = (a) => Float64Array.from({ length: 3 * keep.length }, (_, k) => a[3 * keep[(k / 3) | 0] + k % 3]);
  const ids = new Set(idx.map((i) => w.atoms[i].id));
  w.x = pick(w.x); w.v = pick(w.v); w.f = null;
  w.atoms = keep.map((i) => w.atoms[i]);
  for (const f of w.fragments) f.atoms = f.atoms.filter((id) => !ids.has(id));
  w.fragments = w.fragments.filter((f) => f.atoms.length);
  for (const k of Object.keys(w.labels)) { w.labels[k] = w.labels[k].filter((id) => !ids.has(id)); if (!w.labels[k].length) delete w.labels[k]; }
  recount(w);
}

// JSON numbers keep doubles exactly, so a saved world loads back bit for bit
export function saveWorld(w) {
  return JSON.parse(JSON.stringify({ ...w, x: [...w.x], v: [...w.v], f: w.f ? [...w.f] : null }));
}
export function loadWorld(o) {
  const w = JSON.parse(JSON.stringify(o));
  w.x = Float64Array.from(o.x); w.v = Float64Array.from(o.v); w.f = o.f ? Float64Array.from(o.f) : null;
  return w;
}
