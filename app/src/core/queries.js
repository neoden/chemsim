// Queries: what the engine answers about the world as it is now. A query is an array,
// [kind, ...arguments]; arguments that name places are selectors, points and axes (see
// select.js). The answer is { answer, rule?, ...details }: `rule` says by what rule the
// engine reads the world when it does (bonds, charges, axes). Units are in the field names.
//
// Queries that need the calculator (interaction, charges, part, energy at moved positions)
// use the side calculator, starting each time from a fresh SCF guess: the run's calculator
// keeps its own history, and the answers do not depend on what was asked before.
import { BOHR_ANGSTROM, KB } from '../units.js';
import { massesOf, electronsOf } from './world.js';
import { request, wallTerm, ekin, temperature } from './integrate.js';
import { bondPairs, composition, formula, bondKey, RULE as BOND_RULE } from './bonds.js';
import { resolve, one, point, axis, ctxOf, SelectorError } from './select.js';
import { sub, add, scale, dot, cross, norm, unit, atom, centroid, angleOf } from './geometry.js';

export const KCAL = 627.509474; // kcal/mol in a hartree
const A = BOHR_ANGSTROM, DEG = 180 / Math.PI, FORCE = KCAL / BOHR_ANGSTROM; // hartree/bohr -> kcal/mol/A
const PS = 41.341373335 * 1000; // atomic units of time in a picosecond
// van der Waals radii, angstrom (Bondi; Alvarez for the rest), for contacts
const VDW = { H: 1.2, He: 1.4, Li: 1.82, Be: 1.53, B: 1.92, C: 1.7, N: 1.55, O: 1.52, F: 1.47, Ne: 1.54, Na: 2.27, Mg: 1.73, Al: 1.84, Si: 2.1, P: 1.8, S: 1.8, Cl: 1.75, Ar: 1.88, K: 2.75, Br: 1.85, I: 1.98 };
const vdw = (el) => VDW[el] ?? 2.0;
const CONTACT_RULE = 'van der Waals radii: Bondi, Alvarez for the rest, 2.0 A where neither has one; bonded pairs left out';
const PARTS_RULE = 'charges of the parts: the Mulliken charges of the whole, summed and rounded; unpaired electrons: 0 or 1 by the parity of the electron count';

const ids = (w, idx) => idx.map((i) => w.atoms[i].id);
const others = (w, idx) => { const s = new Set(idx); return w.atoms.map((_, i) => i).filter((i) => !s.has(i)); };

// the side calculator on atoms idx with that charge and unpaired electrons
async function side(w, idx, charge, unpaired, orbitals = false) {
  const r = await w.calc.side.compute({ ...request(w, { idx, charge, unpaired, orbitals }), fresh: true });
  if (!r.ok) throw new Error(`the calculator failed: ${r.error}`);
  return r;
}

export function centreOfMass(w, idx, m = massesOf(w)) {
  let M = 0;
  const r = [0, 0, 0], v = [0, 0, 0];
  for (const i of idx) { M += m[i]; for (let k = 0; k < 3; k++) { r[k] += m[i] * w.x[3 * i + k]; v[k] += m[i] * w.v[3 * i + k]; } }
  return { M, r: scale(r, 1 / M), v: scale(v, 1 / M) };
}

// the closest atom pairs between two sets that are not bonded, against their van der Waals radii
export function contacts(c, Aidx, Bidx, top = 5) {
  const { w } = c, out = [], Bset = new Set(Bidx);
  for (const i of Aidx) for (const j of Bidx) {
    if (i === j || (Bset.has(i) && j < i) || c.bonds.has(bondKey(i, j))) continue;
    const d = norm(sub(atom(w.x, i), atom(w.x, j))) * A, s = vdw(w.atoms[i].element) + vdw(w.atoms[j].element);
    out.push({ atoms: [w.atoms[i].id, w.atoms[j].id], distance_A: d, vdw_sum_A: s, overlap_A: s - d });
  }
  return out.sort((a, b) => b.overlap_A - a.overlap_A).slice(0, top);
}

// charges of the parts (rounded Mulliken of the whole), unpaired by parity
async function partsOf(w, parts) {
  const all = parts.flat().sort((a, b) => a - b), whole = all.length === w.atoms.length;
  const total = whole ? w.charge : 0;
  const full = await side(w, all, total, whole ? w.unpaired : undefined, true);
  const pos = new Map(all.map((i, k) => [i, k]));
  const q = parts.map((p) => Math.round(p.reduce((s, i) => s + full.charges[pos.get(i)], 0)));
  q[q.length - 1] = total - q.slice(0, -1).reduce((s, x) => s + x, 0);
  const els = (idx) => idx.map((i) => w.atoms[i].element);
  return { full, pos, parts: parts.map((p, k) => ({ charge: q[k], unpaired: electronsOf(els(p), q[k]) % 2 })) };
}

// E(A+B) - E(A) - E(B) and the force between them along the line of their centres
export async function interaction(w, Aidx, Bidx) {
  if (Aidx.some((i) => Bidx.includes(i))) throw new SelectorError('the two sets overlap');
  if (!Aidx.length || !Bidx.length) throw new SelectorError('one of the sets is empty');
  const { full, pos, parts: [pa, pb] } = await partsOf(w, [Aidx, Bidx]);
  const eA = await side(w, Aidx, pa.charge, pa.unpaired), eB = await side(w, Bidx, pb.charge, pb.unpaired);
  const cA = centroid(w.x, Aidx), cB = centroid(w.x, Bidx), u = unit(sub(cB, cA));
  const F = (idx) => idx.reduce((s, i) => add(s, [0, 1, 2].map((k) => full.forces[3 * pos.get(i) + k])), [0, 0, 0]);
  const apart = (dot(F(Bidx), u) - dot(F(Aidx), u)) / 2;
  return {
    answer: {
      energy_kcal_mol: (full.energy - eA.energy - eB.energy) * KCAL,
      force_kcal_mol_A: apart * FORCE, // positive: pushes apart
      force: apart > 0.0002 ? 'pushes apart' : apart < -0.0002 ? 'pulls together' : 'about zero',
      charges: [pa.charge, pb.charge], unpaired: [pa.unpaired, pb.unpaired],
    },
    rule: `${PARTS_RULE}; force: half the difference of the total forces on the two sets along the line of their centroids`,
  };
}

// relative motion of two sets
export function collision(w, Aidx, Bidx) {
  const a = centreOfMass(w, Aidx), b = centreOfMass(w, Bidx), d = sub(b.r, a.r), v = sub(b.v, a.v), mu = a.M * b.M / (a.M + b.M), u = unit(d);
  const radial = dot(v, u), speed = norm(v), T = w.model.dynamics.thermostat?.temperature_K;
  return {
    distance_A: norm(d) * A,
    closing_speed_A_ps: -radial * A * PS, // positive: approaching
    kinetic_kcal_mol: 0.5 * mu * speed * speed * KCAL,
    kinetic_along_line_kcal_mol: 0.5 * mu * radial * radial * KCAL * Math.sign(-radial), // negative: receding
    impact_A: speed > 1e-12 ? norm(cross(d, v)) / speed * A : null,
    ...(T !== undefined ? { thermal_kcal_mol: 1.5 * KB * T * KCAL } : {}), // 3/2 kT, for scale
  };
}

const sel2 = (c, a, b) => {
  const Ai = resolve(c, a);
  return [Ai, b === undefined ? others(c.w, Ai) : resolve(c, b)];
};

export const QUERIES = {
  distance(c, a, b) { return { answer: norm(sub(point(c, a), point(c, b))) * A, unit: 'A' }; },
  angle(c, a, b, d) { const o = point(c, b); return { answer: angleOf(sub(point(c, a), o), sub(point(c, d), o)) * DEG, unit: 'deg' }; },
  dihedral(c, a, b, d, e) {
    const p = [a, b, d, e].map((s) => point(c, s)), b1 = sub(p[1], p[0]), b2 = sub(p[2], p[1]), b3 = sub(p[3], p[2]);
    const n1 = cross(b1, b2), n2 = cross(b2, b3);
    return { answer: Math.atan2(dot(cross(n1, n2), unit(b2)), dot(n1, n2)) * DEG, unit: 'deg' };
  },
  // angle between an axis and the direction from its origin to a point (two-sided: the nearer end)
  axis(c, ax, toward) {
    const x = axis(c, ax), t = sub(point(c, toward), x.origin), a = angleOf(x.dir, t) * DEG;
    return {
      answer: x.twoSided ? Math.min(a, 180 - a) : a, unit: 'deg',
      rule: x.centre ? `lone pair: away from the bonds of ${x.centre}, the most bonded atom of the fragment` : x.twoSided ? 'normal of the best plane through the fragment, the nearer end' : undefined,
    };
  },
  bond(c, a, b) {
    const i = one(c, a), j = one(c, b);
    return { answer: c.bonds.has(bondKey(i, j)), distance_A: norm(sub(atom(c.w.x, i), atom(c.w.x, j))) * A, rule: BOND_RULE };
  },
  bonds(c, sel) {
    const inside = sel === undefined ? null : new Set(resolve(c, sel));
    const list = bondPairs(c.bonds).filter(([i, j]) => !inside || inside.has(i) || inside.has(j)).sort((p, q) => p[0] - q[0] || p[1] - q[1]);
    return { answer: list.map(([i, j]) => [c.w.atoms[i].id, c.w.atoms[j].id]), rule: BOND_RULE };
  },
  composition(c) { return { answer: composition(c.w.atoms, c.pieces), rule: BOND_RULE }; },
  pieces(c) { return { answer: c.pieces.list.map((g) => ({ formula: formula(c.w.atoms, g), atoms: ids(c.w, g) })), rule: BOND_RULE }; },
  near(c, sel, within_A) {
    const p = point(c, sel), base = new Set(typeof sel === 'string' || Array.isArray(sel) ? resolve(c, sel) : []);
    return {
      answer: c.w.atoms.map((at, i) => ({ id: at.id, distance_A: norm(sub(atom(c.w.x, i), p)) * A }))
        .filter((o, i) => !base.has(i) && o.distance_A < within_A).sort((p1, q) => p1.distance_A - q.distance_A),
    };
  },
  // between two sets, or between the pieces if none are given
  contacts(c, a, b) {
    if (a !== undefined) { const [Ai, Bi] = sel2(c, a, b); return { answer: contacts(c, Ai, Bi), rule: CONTACT_RULE }; }
    const out = [];
    c.pieces.list.forEach((g, k) => c.pieces.list.slice(k + 1).forEach((h) => out.push(...contacts(c, g, h))));
    return { answer: out.sort((p, q) => q.overlap_A - p.overlap_A).slice(0, 5), rule: CONTACT_RULE };
  },
  async interaction(c, a, b) { const [Ai, Bi] = sel2(c, a, b); return interaction(c.w, Ai, Bi); },
  collision(c, a, b) { const [Ai, Bi] = sel2(c, a, b); return { answer: collision(c.w, Ai, Bi) }; },
  async charges(c, sel = 'all') {
    const w = c.w, all = w.atoms.map((_, i) => i), r = await side(w, all, w.charge, w.unpaired, true);
    return { answer: Object.fromEntries(resolve(c, sel).map((i) => [w.atoms[i].id, r.charges[i]])), rule: 'Mulliken charges of the whole world' };
  },
  // charge and unpaired electrons of a part if it were taken away: a hint for remove
  async part(c, sel) {
    const w = c.w, P = resolve(c, sel), rest = others(w, P);
    if (!rest.length) return { answer: { charge: w.charge, unpaired: w.unpaired }, rule: 'the whole world' };
    const { parts: [p] } = await partsOf(w, [P, rest]);
    const bonded = bondPairs(c.bonds).some(([i, j]) => P.includes(i) !== P.includes(j));
    return { answer: p, rule: PARTS_RULE, ...(bonded ? { warning: 'the part is still bonded to the rest: the hint means little' } : {}) };
  },
  async energy(c) {
    const w = c.w, m = massesOf(w);
    let epot = w.epot;
    if (epot === null && w.atoms.length) {
      const r = await side(w, w.atoms.map((_, i) => i), w.charge, w.unpaired);
      epot = r.energy + wallTerm(w.model, w.x, new Float64Array(3 * w.atoms.length), w.atoms.length);
    }
    const ek = ekin(w.v, m);
    return { answer: { potential_Eh: epot, kinetic_Eh: ek, total_Eh: epot === null ? null : epot + ek }, rule: 'potential: the calculator plus the wall' };
  },
  temperature(c) {
    const w = c.w;
    return { answer: w.atoms.length > 1 ? temperature(w.v, massesOf(w)) : 0, unit: 'K', rule: 'kinetic energy over 3N - 3 degrees of freedom' };
  },
};

// one query; errors come back as { error, candidates? }, not thrown
export async function query(w, q) {
  if (!Array.isArray(q) || typeof q[0] !== 'string') return { error: `a query is [kind, ...arguments], not ${JSON.stringify(q)}` };
  const Q = QUERIES[q[0]];
  if (!Q) return { error: `unknown query "${q[0]}"; known: ${Object.keys(QUERIES).join(', ')}` };
  try {
    const r = await Q(ctxOf(w), ...q.slice(1));
    if (r.rule === undefined) delete r.rule;
    return r;
  } catch (e) {
    return { error: e.message, ...(e.candidates ? { candidates: e.candidates } : {}) };
  }
}

