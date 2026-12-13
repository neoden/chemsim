// The scene core: one shared scene that the UI and an AI both act on and watch. No DOM: it
// runs in node and (later) in the browser's worker alike.
//
//   const scene = await Scene.create({ library, createEngine });
//   await scene.apply({ op: 'add', mol: 'nh3' });           // commands, see COMMANDS below
//   await scene.observe([['distance', 'B1', 'N1']]);       // queries, see QUERIES below
//   const snap = scene.save(); await scene.load(snap);      // the whole state, as JSON
//
// Units at this boundary: angstrom, fs, K, kcal/mol (and degrees). Inside: atomic units.
// Commands are applied between steps of the run, and each one is written to the journal
// with the step it took effect at: replaying the journal replays the run.
//
// The engine: createEngine() returns { compute(request) } (sync or async), see
// engine/xtb.js. The scene keeps two: one for the run and one for everything it is asked
// on the side (interaction energies, charges), because the engine starts each calculation
// from the electrons of the previous one: a side calculation on the run's engine would
// change the run.
import { BOHR_ANGSTROM, HARTREE_EV, NUMBERS, KB } from '../units.js';
import { emptyWorld, addAtoms, removeAtoms, saveWorld, loadWorld, massesOf, electronsOf, pairUp } from './world.js';
import { evaluate, step, thermalize, temperature, ekin, gaussian, removeDrift } from './integrate.js';
import { bondGraph, bondPairs, neighbours, piecesOf, composition, formula, bondEvents } from './bonds.js';
import { resolve, one, point, axis, SelectorError } from './select.js';
import { sub, add, scale, dot, cross, norm, unit, atom, centroid, angleOf, rotateAtoms, rotate, rotationBetween, bestRotation, applyMatrix } from './geometry.js';

export { SelectorError };
export const KCAL = 627.509474; // kcal/mol in a hartree
const A = BOHR_ANGSTROM, DEG = 180 / Math.PI, FORCE = KCAL / BOHR_ANGSTROM; // hartree/bohr -> kcal/mol/A
const GAP = 8.0; // bohr between facing atoms when a fragment is added beside the others (as scene.js)
// van der Waals radii, angstrom (Bondi; Alvarez for the rest), for contacts
const VDW = { H: 1.2, He: 1.4, Li: 1.82, Be: 1.53, B: 1.92, C: 1.7, N: 1.55, O: 1.52, F: 1.47, Ne: 1.54, Na: 2.27, Mg: 1.73, Al: 1.84, Si: 2.1, P: 1.8, S: 1.8, Cl: 1.75, Ar: 1.88, K: 2.75, Br: 1.85, I: 1.98 };
const vdw = (el) => VDW[el] ?? 2.0;
const r3 = (v) => Math.round(v * 1000) / 1000, r2 = (v) => Math.round(v * 100) / 100, r1 = (v) => Math.round(v * 10) / 10;

export class Scene {
  static async create({ library, createEngine, accuracy = 0.1, seed = 1 }) {
    const s = new Scene();
    s.library = library;
    s.createEngine = createEngine;
    s.accuracy = accuracy;
    s.engine = await createEngine();
    s.side = await createEngine();
    s.world = emptyWorld(seed);
    s.journal = [];
    s.events = [];
    s.bonds = new Set();
    return s;
  }

  // ---- state
  ctx() {
    const n = this.world.atoms.length;
    return { w: this.world, bonds: this.bonds, nb: neighbours(this.bonds, n), pieces: piecesOf(this.bonds, n) };
  }
  ids(idx) { return idx.map((i) => this.world.atoms[i].id); }
  rejudge() { this.bonds = bondGraph(this.world.atoms, this.world.x); }

  save() {
    const ids = (b) => b.split('-').map((i) => this.world.atoms[i].id);
    return { world: saveWorld(this.world), bonds: [...this.bonds].map(ids), journal: structuredClone(this.journal), events: structuredClone(this.events) };
  }
  async load(o) {
    this.world = loadWorld(o.world);
    const at = new Map(this.world.atoms.map((a, i) => [a.id, i]));
    this.bonds = new Set(o.bonds.map(([a, b]) => { const i = at.get(a), j = at.get(b); return i < j ? `${i}-${j}` : `${j}-${i}`; }));
    this.journal = structuredClone(o.journal ?? []);
    this.events = structuredClone(o.events ?? []);
  }

  async ensureForces() {
    if (this.world.f || !this.world.atoms.length) return;
    const r = await evaluate(this.world, this.engine, this.accuracy);
    if (!r.ok) throw new Error(`the engine failed at this geometry: ${r.error}`);
  }

  // ---- commands
  async apply(cmd, by = 'user') {
    const fn = COMMANDS[cmd.op];
    if (!fn) throw new Error(`unknown command "${cmd.op}"; known: ${Object.keys(COMMANDS).join(', ')}`);
    const at = { step: this.world.steps, time: this.world.time };
    const result = await fn.call(this, cmd);
    if (!QUIET.has(cmd.op)) this.journal.push({ ...at, by, cmd });
    return result;
  }

  // ---- observation
  // with no queries: the summary; otherwise the answers alone (['summary'] asks for it too)
  async observe(queries = []) {
    if (!queries.length) return this.summary();
    const out = [];
    for (const q of queries) {
      if (q[0] === 'summary') { out.push({ q: 'summary', a: this.summary() }); continue; }
      try { out.push({ q: q.join(' '), a: await this.query(q) }); } catch (e) { out.push({ q: q.join(' '), error: e.message }); }
    }
    return out;
  }

  summary() {
    const w = this.world, c = this.ctx(), mass = massesOf(w);
    return {
      time_fs: r1(w.time), steps: w.steps,
      temperature_K: w.atoms.length > 1 ? r1(temperature(w, mass)) : 0,
      composition: composition(w.atoms, c.pieces),
      pieces: c.pieces.list.map((g) => ({ formula: formula(w.atoms, g), atoms: this.ids(g).join(' ') })),
      bonds: bondPairs(this.bonds).map(([i, j]) => `${w.atoms[i].id}-${w.atoms[j].id}`).join(' '),
      fragments: w.fragments.map((f) => ({ name: f.name, atoms: f.atoms.join(' ') })),
      labels: Object.fromEntries(Object.entries(w.labels).map(([k, v]) => [k, v.join(' ')])),
      charge: w.charge, unpaired: w.unpaired,
      params: { ...w.params, wall: w.params.wall.radius === null ? null : r2(w.params.wall.radius * A) },
    };
  }

  async query(q) {
    const [kind, ...args] = q, c = this.ctx();
    const Q = QUERIES[kind];
    if (!Q) throw new Error(`unknown query "${kind}"; known: ${Object.keys(QUERIES).join(', ')}`);
    return Q.call(this, c, ...args);
  }

  // engine on the side, for a subset of atoms with its own charge and unpaired electrons
  async sideCompute(idx, charge, unpaired, orbitals = false) {
    const w = this.world, x = Float64Array.from({ length: 3 * idx.length }, (_, k) => w.x[3 * idx[(k / 3) | 0] + k % 3]);
    const r = await this.side.compute({ numbers: idx.map((i) => NUMBERS[w.atoms[i].el]), positions: x, charge, etemp: w.params.etemp, unpaired, forces: true, orbitals, accuracy: this.accuracy });
    if (!r.ok) throw new Error(`the engine failed: ${r.error}`);
    return r;
  }

  // E(A+B) - E(A) - E(B), kcal/mol, and the force between them along the line of their centres
  async interaction(Aidx, Bidx) {
    const w = this.world, all = [...Aidx, ...Bidx].sort((a, b) => a - b);
    if (Aidx.some((i) => Bidx.includes(i))) throw new Error('the two sets overlap');
    const whole = all.length === w.atoms.length;
    const els = (idx) => idx.map((i) => w.atoms[i].el);
    // charges of the parts: the Mulliken charges of the whole, rounded
    const full = await this.sideCompute(all, whole ? w.charge : 0, whole ? w.unpaired : undefined, true);
    const pos = new Map(all.map((i, k) => [i, k]));
    const total = whole ? w.charge : 0;
    const qA = Math.round(Aidx.reduce((s, i) => s + full.charges[pos.get(i)], 0)), qB = total - qA;
    const uA = electronsOf(els(Aidx), qA) % 2, uB = electronsOf(els(Bidx), qB) % 2;
    const eA = await this.sideCompute(Aidx, qA, uA), eB = await this.sideCompute(Bidx, qB, uB);
    const cA = centroid(w.x, Aidx), cB = centroid(w.x, Bidx), u = unit(sub(cB, cA));
    const F = (idx) => idx.reduce((s, i) => add(s, [0, 1, 2].map((k) => full.forces[3 * pos.get(i) + k])), [0, 0, 0]);
    const apart = (dot(F(Bidx), u) - dot(F(Aidx), u)) / 2;
    return {
      energy_kcal: r2((full.energy - eA.energy - eB.energy) * KCAL),
      force_kcal_per_A: r2(apart * FORCE), force: apart > 0.0002 ? 'pushes apart' : apart < -0.0002 ? 'pulls together' : 'about zero',
      charges: [qA, qB],
    };
  }

  // the closest atom pairs between two sets that are not bonded, against their van der Waals radii
  contacts(Aidx, Bidx, top = 5) {
    const w = this.world, out = [], Bset = new Set(Bidx);
    for (const i of Aidx) for (const j of Bidx) {
      if (i === j || (Bset.has(i) && j < i) || this.bonds.has(i < j ? `${i}-${j}` : `${j}-${i}`)) continue;
      const d = norm(sub(atom(w.x, i), atom(w.x, j))) * A, s = vdw(w.atoms[i].el) + vdw(w.atoms[j].el);
      out.push({ atoms: `${w.atoms[i].id}…${w.atoms[j].id}`, distance: r2(d), vdw_sum: r2(s), overlap: r2(s - d) });
    }
    return out.sort((a, b) => b.overlap - a.overlap).slice(0, top);
  }

  // relative motion of two sets: distance and speed of their centres of mass, kinetic energy
  // of the relative motion (all of it and the part along the line), impact parameter
  collision(Aidx, Bidx) {
    const w = this.world, m = massesOf(w);
    const com = (idx) => { let M = 0; const r = [0, 0, 0], v = [0, 0, 0]; for (const i of idx) { M += m[i]; for (let k = 0; k < 3; k++) { r[k] += m[i] * w.x[3 * i + k]; v[k] += m[i] * w.v[3 * i + k]; } } return { M, r: scale(r, 1 / M), v: scale(v, 1 / M) }; };
    const a = com(Aidx), b = com(Bidx), d = sub(b.r, a.r), v = sub(b.v, a.v), mu = a.M * b.M / (a.M + b.M), u = unit(d);
    const radial = dot(v, u), speed = norm(v);
    return {
      distance_A: r3(norm(d) * A),
      closing_speed_A_per_ps: r2(-radial * A * 41.341373335 * 1000), // positive: approaching
      kinetic_kcal: r2(0.5 * mu * speed * speed * KCAL),
      kinetic_along_line_kcal: r2(0.5 * mu * radial * radial * KCAL * Math.sign(-radial)), // negative: receding
      impact_parameter_A: speed > 1e-12 ? r3(norm(cross(d, v)) / speed * A) : null,
      thermal_kcal: r2(1.5 * KB * w.params.temperature * KCAL), // 3/2 kT, for scale
    };
  }

  // what a placing command left behind: contacts, interaction with the rest, bonds it made
  async placement(moved, before) {
    const w = this.world, rest = w.atoms.map((_, i) => i).filter((i) => !moved.includes(i));
    this.rejudge();
    const out = { bonds_changed: bondEvents(w.atoms, before, this.bonds).map((e) => `${e.type === 'bond-formed' ? '+' : '-'}${e.atoms.join('-')}`) };
    if (!rest.length) return out;
    out.contacts = this.contacts(moved, rest, 3);
    try { out.interaction = await this.interaction(moved, rest); } catch (e) { out.interaction = { error: e.message }; }
    return out;
  }

  // charge and unpaired electrons of each current molecule: from the fragments when a
  // molecule is made of whole fragments, otherwise the rounded Mulliken charges of the whole
  async partsCharges(list) {
    const w = this.world, at = new Map(w.atoms.map((a, i) => [a.id, i]));
    let mull = null;
    const out = [];
    for (const g of list) {
      const set = new Set(g), whole = w.fragments.filter((f) => f.atoms.some((id) => set.has(at.get(id))));
      if (whole.every((f) => f.atoms.every((id) => set.has(at.get(id)))) && whole.reduce((s2, f) => s2 + f.atoms.length, 0) === g.length) {
        out.push({ charge: whole.reduce((s2, f) => s2 + f.charge, 0), unpaired: pairUp(whole.map((f) => f.unpaired)) });
        continue;
      }
      mull ??= (await this.sideCompute(w.atoms.map((_, i) => i), w.charge, w.unpaired, true)).charges;
      const q = Math.round(g.reduce((s2, i) => s2 + mull[i], 0));
      out.push({ charge: q, unpaired: electronsOf(g.map((i) => w.atoms[i].el), q) % 2 });
    }
    return out;
  }

  // Every molecule on its own is shaken at the run's temperature for `fs`, then laid back
  // onto its place by the best (mass-weighted) overlay, its velocities turned the same way;
  // then each molecule gets a thermal velocity as a whole. Uses this scene's random numbers.
  async shakeMolecules(fs) {
    const w = this.world, m = massesOf(w), pieces = piecesOf(this.bonds, w.atoms.length).list, charges = await this.partsCharges(pieces);
    for (const [k, g] of pieces.entries()) {
      if (g.length > 1) {
        const sub0 = emptyWorld(((w.rng ^ Math.imul(k + 1, 0x9e3779b1)) >>> 0) || 1);
        sub0.atoms = g.map((i) => ({ ...w.atoms[i] }));
        sub0.x = Float64Array.from({ length: 3 * g.length }, (_, q) => w.x[3 * g[(q / 3) | 0] + q % 3]);
        sub0.v = new Float64Array(3 * g.length);
        Object.assign(sub0.params, { ...w.params, wall: { radius: null, center: [0, 0, 0], k: w.params.wall.k }, thermostat: true });
        sub0.charge = charges[k].charge; sub0.unpaired = charges[k].unpaired;
        const r = await evaluate(sub0, this.side, this.accuracy);
        if (!r.ok) throw new Error(`could not shake ${formula(w.atoms, g)} on its own: ${r.error}`);
        thermalize(sub0, w.params.temperature);
        const sm = massesOf(sub0), n = Math.round(fs / w.params.dt);
        for (let s2 = 0; s2 < n; s2++) { const q = await step(sub0, this.side, this.accuracy, sm); if (!q.ok) throw new Error(`shaking ${formula(w.atoms, g)} failed: ${q.error}`); }
        // overlay onto the original place
        const M = g.reduce((s2, i) => s2 + m[i], 0);
        const comOf = (x, idx, mass) => idx.reduce((c, i, q) => add(c, scale(atom(x, i), mass[q] / M)), [0, 0, 0]);
        const gm = g.map((i) => m[i]), local = g.map((_, q) => q);
        const c0 = comOf(w.x, g, gm), c1 = comOf(sub0.x, local, gm);
        const R = bestRotation(local.map((q) => sub(atom(sub0.x, q), c1)), g.map((i) => sub(atom(w.x, i), c0)), gm);
        g.forEach((i, q) => {
          const xr = applyMatrix(R, sub(atom(sub0.x, q), c1)), vr = applyMatrix(R, atom(sub0.v, q));
          for (let d = 0; d < 3; d++) { w.x[3 * i + d] = c0[d] + xr[d]; w.v[3 * i + d] = vr[d]; }
        });
      } else for (let d = 0; d < 3; d++) w.v[3 * g[0] + d] = 0;
      // the molecule as a whole: a thermal velocity of its centre of mass
      const M = g.reduce((s2, i) => s2 + m[i], 0), sd = Math.sqrt(KB * w.params.temperature / M), V = [0, 1, 2].map(() => sd * gaussian(w));
      for (const i of g) for (let d = 0; d < 3; d++) w.v[3 * i + d] += V[d];
    }
    removeDrift(w, m);
    w.f = null;
  }
}

// commands that do not change the scene are not journalled
const QUIET = new Set(['fork']);

const COMMANDS = {
  // { op: 'add', mol: 'nh3', as?: 'base', at?: point }  a library molecule; beside the others along +x unless `at`
  async add({ mol, as, at }) {
    const m = this.library.find((x) => x.key === mol);
    if (!m) throw new Error(`no molecule "${mol}" in the library`);
    const w = this.world, n0 = w.atoms.length, before = this.bonds;
    const c = [0, 1, 2].map((k) => m.xyz.filter((_, i) => i % 3 === k).reduce((s, v) => s + v, 0) / m.elements.length);
    const xyz = m.xyz.map((v, i) => v - c[i % 3]);
    let shift = [0, 0, 0]; // angstrom
    if (at !== undefined) shift = scale(point(this.ctx(), at), A);
    else if (n0) {
      let right = -Infinity, left = Infinity;
      for (let i = 0; i < n0; i++) right = Math.max(right, w.x[3 * i] * A);
      for (let i = 0; i < xyz.length; i += 3) left = Math.min(left, xyz[i]);
      const cy = centroid(w.x, w.atoms.map((_, i) => i));
      shift = [right - left + GAP * A, cy[1] * A, cy[2] * A];
    }
    const frag = addAtoms(w, { key: m.key, name: as, elements: m.elements, xyz: xyz.map((v, i) => v + shift[i % 3]), charge: m.charge || 0, unpaired: m.unpaired });
    const moved = Array.from({ length: m.elements.length }, (_, k) => n0 + k);
    return { fragment: frag.name, atoms: frag.atoms.join(' '), charge: w.charge, unpaired: w.unpaired, ...(await this.placement(moved, before)) };
  },

  // { op: 'remove', what }
  async remove({ what }) {
    const idx = resolve(this.ctx(), what), ids = this.ids(idx);
    const keep = new Set(ids), old = this.save();
    removeAtoms(this.world, idx);
    // the graph keeps its judgement for the atoms that stay
    const at = new Map(this.world.atoms.map((a, i) => [a.id, i]));
    this.bonds = new Set(old.bonds.filter(([a, b]) => !keep.has(a) && !keep.has(b)).map(([a, b]) => { const i = at.get(a), j = at.get(b); return i < j ? `${i}-${j}` : `${j}-${i}`; }));
    return { removed: ids.join(' '), charge: this.world.charge, unpaired: this.world.unpaired };
  },

  // { op: 'place', what, anchor?, at }  moves the atoms `what` so that `anchor` (default: their
  // centroid) lands at `at`: a point, or { from, distance, along? } with `along` an axis or a
  // point to head for (default: keep the direction from `from` to the anchor)
  async place({ what, anchor, at }) {
    const c = this.ctx(), w = this.world, idx = resolve(c, what), before = this.bonds;
    const p0 = anchor ? point(c, anchor) : centroid(w.x, idx);
    let target;
    if (at && typeof at === 'object' && !Array.isArray(at)) {
      if (resolve(c, at.from).some((i) => idx.includes(i))) throw new Error(`"${at.from}" is among the atoms being moved`);
      const o = point(c, at.from);
      let dir;
      if (at.along === undefined) dir = unit(sub(p0, o));
      else if (typeof at.along === 'object' || /\.(lp|normal)$/.test(at.along)) {
        const ax = axis(c, at.along);
        dir = ax.twoSided && dot(ax.dir, sub(p0, o)) < 0 ? scale(ax.dir, -1) : ax.dir;
      } else dir = unit(sub(point(c, at.along), o));
      target = add(o, scale(dir, at.distance / A));
    } else target = point(c, at);
    const d = sub(target, p0);
    for (const i of idx) for (let k = 0; k < 3; k++) w.x[3 * i + k] += d[k];
    w.f = null;
    return { moved: this.ids(idx).join(' '), ...(await this.placement(idx, before)) };
  },

  // { op: 'orient', axis, toward, what?, roll?: { atom, toward } }  turns the atoms `what`
  // (default: the axis's fragment) about the axis origin so that the axis points at `toward`;
  // `roll` then turns them about that line until `atom` faces `toward` as well as it can
  async orient({ axis: ax0, toward, what, roll }) {
    const c = this.ctx(), w = this.world, ax = axis(c, ax0), before = this.bonds;
    const idx = what ? resolve(c, what) : ax.atoms;
    if (!idx.length) throw new Error('nothing to turn');
    let t = unit(sub(point(c, toward), ax.origin));
    let dir = ax.twoSided && dot(ax.dir, t) < 0 ? scale(ax.dir, -1) : ax.dir;
    const turn = (u, a) => {
      rotateAtoms(w.x, idx, ax.origin, u, a);
      for (const i of idx) { const v = rotate([w.v[3 * i], w.v[3 * i + 1], w.v[3 * i + 2]], u, a); for (let k = 0; k < 3; k++) w.v[3 * i + k] = v[k]; }
    };
    const { axis: u, angle } = rotationBetween(dir, t);
    turn(u, angle);
    let rolled = 0;
    if (roll) {
      const c2 = this.ctx(), a = sub(atom(w.x, one(c2, roll.atom)), ax.origin), b = sub(point(c2, roll.toward), ax.origin);
      const pa = sub(a, scale(t, dot(a, t))), pb = sub(b, scale(t, dot(b, t)));
      if (norm(pa) > 1e-6 && norm(pb) > 1e-6) { rolled = Math.atan2(dot(cross(pa, pb), t), dot(pa, pb)); turn(t, rolled); }
    }
    w.f = null;
    const after = axis(this.ctx(), ax0);
    const ang = angleOf(after.twoSided && dot(after.dir, t) < 0 ? scale(after.dir, -1) : after.dir, sub(point(this.ctx(), toward), after.origin));
    return { turned_deg: r1(angle * DEG), rolled_deg: r1(rolled * DEG), axis_to_target_deg: r1(ang * DEG), ...(await this.placement(idx, before)) };
  },

  // { op: 'push', what, toward, energy (kcal/mol), impact? (A), side? (point) }  sets the
  // relative motion of the centres of mass of two sets: kinetic energy `energy` of the
  // relative motion, aimed to pass `impact` from the other's centre (offset towards `side`).
  // Momentum is kept, the motion inside each set too.
  async push({ what, toward, energy, impact = 0, side }) {
    const c = this.ctx(), w = this.world, Ai = resolve(c, what), Bi = resolve(c, toward), m = massesOf(w);
    if (Ai.some((i) => Bi.includes(i))) throw new Error('the two sets overlap');
    const com = (idx) => { let M = 0; const r = [0, 0, 0], v = [0, 0, 0]; for (const i of idx) { M += m[i]; for (let k = 0; k < 3; k++) { r[k] += m[i] * w.x[3 * i + k]; v[k] += m[i] * w.v[3 * i + k]; } } return { M, r: scale(r, 1 / M), v: scale(v, 1 / M) }; };
    const a = com(Ai), b = com(Bi), M = a.M + b.M, mu = a.M * b.M / M, d = sub(b.r, a.r), dist = norm(d), dir = unit(d);
    let aim = dir;
    if (impact) {
      const bb = impact / A;
      if (bb >= dist) throw new Error(`impact parameter ${impact} A is not less than the distance ${r2(dist * A)} A`);
      let ref = side !== undefined ? sub(point(c, side), a.r) : [0, 0, 1];
      if (norm(cross(ref, dir)) < 1e-6 * norm(ref)) ref = [1, 0, 0];
      const p = unit(sub(ref, scale(dir, dot(ref, dir)))), th = Math.asin(bb / dist);
      aim = add(scale(dir, Math.cos(th)), scale(p, Math.sin(th)));
    }
    const urel = Math.sqrt(2 * (energy / KCAL) / mu), vcm = scale(add(scale(a.v, a.M), scale(b.v, b.M)), 1 / M);
    const va = add(vcm, scale(aim, urel * b.M / M)), vb = sub(vcm, scale(aim, urel * a.M / M));
    const da = sub(va, a.v), db = sub(vb, b.v);
    for (const i of Ai) for (let k = 0; k < 3; k++) w.v[3 * i + k] += da[k];
    for (const i of Bi) for (let k = 0; k < 3; k++) w.v[3 * i + k] += db[k];
    return { collision: this.collision(Ai, Bi) };
  },

  // { op: 'set', temperature?, thermostat?, dt?, tau?, etemp?, wall? (A or null), seed?, charge?, unpaired? }
  async set(o) {
    const w = this.world, p = w.params;
    for (const k of ['temperature', 'thermostat', 'dt', 'tau']) if (o[k] !== undefined) p[k] = o[k];
    if (o.etemp !== undefined) { p.etemp = o.etemp; w.f = null; }
    if (o.wall !== undefined) { p.wall.radius = o.wall === null ? null : o.wall / A; w.f = null; }
    if (o.seed !== undefined) { w.seed = o.seed; w.rng = o.seed >>> 0; }
    if (o.charge !== undefined) { w.charge = o.charge; w.f = null; }
    if (o.unpaired !== undefined) { w.unpaired = o.unpaired; w.f = null; }
    return { params: this.summary().params, charge: w.charge, unpaired: w.unpaired, seed: w.seed };
  },

  // { op: 'thermalize', temperature? }  Maxwell–Boltzmann velocities at that temperature
  async thermalize({ temperature: T }) {
    thermalize(this.world, T ?? this.world.params.temperature);
    return { temperature_K: r1(temperature(this.world, massesOf(this.world))) };
  },

  // { op: 'label', name, what }  a name for the atoms the selector matches now
  async label({ name, what }) {
    if (/^[A-Z][a-z]?\d+$/.test(name) || this.world.fragments.some((f) => f.name === name)) throw new Error(`"${name}" is taken`);
    const idx = resolve(this.ctx(), what);
    this.world.labels[name] = this.ids(idx);
    return { [name]: this.ids(idx).join(' ') };
  },

  // { op: 'run', fs, until?, hold? }  advances the run; stops early when `until` holds (for
  // `hold` fs without a break, if given: a product that has arrived and stays):
  //   { bond: [a, b] }, { broken: [a, b] }, { distance: [a, b], below | above: A }, { composition: 'BH3NH3' }
  // reached_fs is when the condition began to hold.
  async run({ fs, until, hold = 0 }) {
    await this.ensureForces();
    const w = this.world, mass = massesOf(w), n = Math.round(fs / w.params.dt), first = this.events.length, t0 = w.time;
    let comp = composition(w.atoms, piecesOf(this.bonds, w.atoms.length)), reached = null, since = null, failed = null;
    const holds = () => {
      const c = this.ctx();
      if (until.bond) { const [i, j] = until.bond.map((x) => one(c, x)); return this.bonds.has(i < j ? `${i}-${j}` : `${j}-${i}`); }
      if (until.broken) { const [i, j] = until.broken.map((x) => one(c, x)); return !this.bonds.has(i < j ? `${i}-${j}` : `${j}-${i}`); }
      if (until.distance) { const d = norm(sub(point(c, until.distance[0]), point(c, until.distance[1]))) * A; return until.below !== undefined ? d < until.below : d > until.above; }
      if (until.composition) return composition(w.atoms, c.pieces) === until.composition;
      throw new Error(`unknown condition ${JSON.stringify(until)}`);
    };
    for (let s = 0; s < n; s++) {
      const r = await step(w, this.engine, this.accuracy, mass);
      if (!r.ok) { failed = r.error; this.events.push({ time: r1(w.time), step: w.steps, type: 'engine-failed', error: r.error }); break; }
      const nb = bondGraph(w.atoms, w.x, this.bonds);
      if (nb.size !== this.bonds.size || [...nb].some((b) => !this.bonds.has(b))) {
        for (const e of bondEvents(w.atoms, this.bonds, nb)) this.events.push({ time: r1(w.time), step: w.steps, ...e });
        this.bonds = nb;
        const c2 = composition(w.atoms, piecesOf(nb, w.atoms.length));
        if (c2 !== comp) { this.events.push({ time: r1(w.time), step: w.steps, type: 'composition', from: comp, to: c2 }); comp = c2; }
      }
      if (until) {
        if (!holds()) since = null;
        else if (since === null) since = w.time;
        if (since !== null && w.time - since >= hold) { reached = r1(since); break; }
      }
    }
    return {
      from_fs: r1(t0), to_fs: r1(w.time), ...(until ? { reached_fs: reached } : {}),
      ...(until && reached === null && since !== null ? { holding_since_fs: r1(since) } : {}), ...(failed ? { failed } : {}),
      temperature_K: r1(temperature(w, mass)), composition: comp,
      events: this.events.slice(first).map(eventText),
    };
  },

  // { op: 'fork', seeds: 12 | [..], vary?, equilibrate?, steps: [commands] }  runs copies of
  // the scene, one per seed, each with a fresh engine; the shared scene does not change.
  // What differs between the copies (vary):
  //   'velocities' (default)  new thermal velocities for every atom: does a reaction start
  //                           from this arrangement? (the committor of this configuration)
  //   'noise'                 only the thermostat's random kicks: how firm is this very start?
  //   'configuration'         every molecule on its own is first shaken at the temperature for
  //                           `equilibrate` fs (default 500), then laid back onto its place by
  //                           the best overlay: thermal inner geometry and motion, the same
  //                           arrangement, then thermal velocities of the molecules as wholes
  // The share of copies where the last command's `until` was reached comes with its 95 %
  // interval (Wilson), the conditions of the runs and the criterion.
  async fork({ seeds = 12, vary = 'velocities', equilibrate = 500, steps }) {
    if (!['velocities', 'noise', 'configuration'].includes(vary)) throw new Error(`vary: velocities, noise or configuration, not "${vary}"`);
    const list = Array.isArray(seeds) ? seeds : Array.from({ length: seeds }, (_, k) => k + 1), snap = this.save(), runs = [];
    const p = this.world.params, last = steps[steps.length - 1];
    for (const seed of list) {
      const s = await Scene.create({ library: this.library, createEngine: this.createEngine, accuracy: this.accuracy });
      await s.load(snap);
      await s.apply({ op: 'set', seed }, 'fork');
      if (vary === 'velocities') thermalize(s.world, p.temperature);
      if (vary === 'configuration') await s.shakeMolecules(equilibrate);
      let r = null;
      for (const cmd of steps) r = await s.apply(cmd, 'fork');
      runs.push({ seed, reached_fs: r?.reached_fs ?? null, composition: r?.composition ?? composition(s.world.atoms, s.ctx().pieces) });
    }
    const hit = runs.filter((r) => r.reached_fs !== null), [lo, hi] = wilson(hit.length, runs.length);
    const notes = [];
    if (vary === 'noise') notes.push(p.thermostat ? 'all copies start with the same velocities: this tests one start, not the arrangement' : 'the thermostat is off: the copies are identical');
    if (p.thermostat) notes.push(`the thermostat (Langevin, tau ${p.tau} fs) acts like a surrounding medium: it takes away the energy a bond releases and damps the motion`);
    return {
      reached: `${hit.length}/${runs.length}`, share: r2(hit.length / runs.length), ci95: [r2(lo), r2(hi)], times_fs: hit.map((r) => r.reached_fs),
      varied: { velocities: `thermal velocities of every atom at ${p.temperature} K`, noise: 'only the random kicks of the thermostat', configuration: `inner geometry and motion of each molecule (${equilibrate} fs on its own at ${p.temperature} K), then velocities of the molecules as wholes; arrangement kept` }[vary] + `; seeds ${list[0]}…${list[list.length - 1]}`,
      conditions: { temperature_K: p.temperature, thermostat: p.thermostat, tau_fs: p.tau, wall_A: p.wall.radius === null ? null : r2(p.wall.radius * A), dt_fs: p.dt },
      criterion: last?.until ? `${JSON.stringify(last.until)}${last.hold ? ` holding ${last.hold} fs` : ''} within ${last.fs} fs` : 'none: no until in the last step',
      notes,
      runs,
    };
  },
};

// 95 % interval of a share k/n (Wilson score)
function wilson(k, n, z = 1.96) {
  if (!n) return [0, 1];
  const p = k / n, d = 1 + z * z / n, c = (p + z * z / (2 * n)) / d, h = z * Math.sqrt(p * (1 - p) / n + z * z / (4 * n * n)) / d;
  return [Math.max(0, c - h), Math.min(1, c + h)];
}

const eventText = (e) => e.type === 'composition' ? `${e.time} fs: composition ${e.from} -> ${e.to}`
  : e.type === 'engine-failed' ? `${e.time} fs: engine failed: ${e.error}`
  : `${e.time} fs: ${e.type === 'bond-formed' ? 'bond formed' : 'bond broken'} ${e.atoms.join('-')}`;

const QUERIES = {
  distance(c, a, b) { return r3(norm(sub(point(c, a), point(c, b))) * A); },
  angle(c, a, b, d) { const o = point(c, b); return r1(angleOf(sub(point(c, a), o), sub(point(c, d), o)) * DEG); },
  dihedral(c, a, b, d, e) {
    const p = [a, b, d, e].map((s) => point(c, s)), b1 = sub(p[1], p[0]), b2 = sub(p[2], p[1]), b3 = sub(p[3], p[2]);
    const n1 = cross(b1, b2), n2 = cross(b2, b3);
    return r1(Math.atan2(dot(cross(n1, n2), unit(b2)), dot(n1, n2)) * DEG);
  },
  // angle between an axis and the direction from its origin to a point (two-sided axes: the nearer end)
  axis(c, ax, toward) {
    const x = axis(c, ax), t = sub(point(c, toward), x.origin), a = angleOf(x.dir, t) * DEG;
    return { angle_deg: r1(x.twoSided ? Math.min(a, 180 - a) : a), ...(x.centre ? { centre: x.centre } : {}) };
  },
  // contacts between two sets, or between the pieces if none are given
  contacts(c, a, b) {
    if (a !== undefined) return this.contacts(resolve(c, a), resolve(c, b ?? 'all'));
    const out = [];
    c.pieces.list.forEach((g, k) => c.pieces.list.slice(k + 1).forEach((h) => out.push(...this.contacts(g, h, 5))));
    return out.sort((p, q) => q.overlap - p.overlap).slice(0, 5);
  },
  async interaction(c, a, b) { const Ai = resolve(c, a), Bi = b === undefined ? c.w.atoms.map((_, i) => i).filter((i) => !Ai.includes(i)) : resolve(c, b); return this.interaction(Ai, Bi); },
  collision(c, a, b) { return this.collision(resolve(c, a), resolve(c, b)); },
  near(c, sel, within) { const p = point(c, sel), base = new Set(resolve(c, sel)); return c.w.atoms.map((at, i) => ({ id: at.id, d: norm(sub(atom(c.w.x, i), p)) * A })).filter((o, i) => !base.has(i) && o.d < within).sort((p1, q) => p1.d - q.d).map((o) => `${o.id} ${r2(o.d)}`).join(', '); },
  async charges(c, sel = 'all') {
    const w = c.w, r = await this.sideCompute(w.atoms.map((_, i) => i), w.charge, w.unpaired, true);
    return resolve(c, sel).map((i) => `${w.atoms[i].id} ${r2(r.charges[i])}`).join(', ');
  },
  energy(c) { const w = c.w; return { epot_eV: w.f ? r3(w.epot * HARTREE_EV) : null, ekin_eV: r3(ekin(w) * HARTREE_EV) }; },
  events(c, last = 20) { return this.events.slice(-last).map(eventText); },
};
