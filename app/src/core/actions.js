// Interventions: what the scenario, the user and an AI do to the world. Each one is read in
// two stages. First it is resolved against the world as it is now (selectors, axes, the
// engine's reading of bonds) into the resolved form, which has no interpretation left in it:
//   add        atoms with ids, elements and positions (bohr), the fragment name, and the
//              charge and unpaired electrons of the world after it
//   remove     atom ids, and the charge and unpaired electrons of the world after it
//   translate  atoms, a shift (bohr)
//   rotate     atoms, a centre (bohr), a unit axis, an angle (rad); velocities turn with them
//   set_state  atoms, their new positions (bohr) and/or velocities (atomic units)
//   set        fields of the model, or the charge and unpaired electrons of the world
// Then the world changes by applying the resolved form, and only by that: the journal keeps
// the resolved form, so replaying it gives the same world to the bit, on any engine with
// the same model, without asking the engine anything.
import { BOHR_ANGSTROM, NUMBERS } from '../units.js';
import { ScenarioError } from './params.js';
import { checkModel, checkSpin, checkNames, emptyWorld, massesOf, electronsOf, ID } from './world.js';
import { evaluate, step, maxwell, temperature } from './integrate.js';
import { bondEvents, bondsOf } from './bonds.js';
import { resolve, one, point, axis, ctxOf, SelectorError } from './select.js';
import { sub, add, scale, dot, cross, norm, unit, atom, centroid, angleOf, rotate, rotationBetween, bestRotation, applyMatrix } from './geometry.js';
import { stream } from './rng.js';
import { contacts, interaction, collision, centreOfMass, KCAL } from './queries.js';

export class ActionError extends Error {}

const A = BOHR_ANGSTROM, DEG = 180 / Math.PI;
const num = (v) => typeof v === 'number' && Number.isFinite(v);
const vec3 = (v) => Array.isArray(v) && v.length === 3 && v.every(num);
const need = (cond, msg) => { if (!cond) throw new ActionError(msg); };
const indices = (w, ids) => {
  const at = new Map(w.atoms.map((a, i) => [a.id, i]));
  return ids.map((id) => { need(at.has(id), `no atom ${id}`); return at.get(id); });
};
const idsOf = (w, idx) => idx.map((i) => w.atoms[i].id);

// ---- the resolved form

export const RESOLVED = ['add', 'remove', 'translate', 'rotate', 'set_state', 'set'];

export function applyResolved(w, op) {
  switch (op.op) {
    case 'add': {
      need(Array.isArray(op.atoms) && op.atoms.length, 'add: no atoms');
      const seen = new Set();
      for (const a of op.atoms) {
        need(a.element in NUMBERS, `add: unknown element ${JSON.stringify(a.element)}`);
        need(typeof a.id === 'string' && ID.test(a.id), `add: atom id ${JSON.stringify(a.id)} is not valid`);
        need(!w.used.has(a.id) && !seen.has(a.id), `add: atom id ${a.id} is ${w.atoms.some((b) => b.id === a.id) ? 'in use' : seen.has(a.id) ? 'given twice' : 'used before in this world: ids are not reused'}`);
        need(vec3(a.position_bohr), `add: atom ${a.id} needs position_bohr, three numbers`);
        seen.add(a.id);
      }
      checkSpin([...w.atoms, ...op.atoms].map((a) => a.element), op.world_charge, op.world_unpaired, 'the world after add');
      const frag = { name: op.as, atoms: op.atoms.map((a) => a.id) };
      checkNames({ atoms: [...w.atoms, ...op.atoms], fragments: [...w.fragments, frag] });
      const n0 = w.atoms.length, n = op.atoms.length, x = new Float64Array(3 * (n0 + n)), v = new Float64Array(3 * (n0 + n));
      x.set(w.x); v.set(w.v);
      op.atoms.forEach((a, k) => { for (let c = 0; c < 3; c++) x[3 * (n0 + k) + c] = a.position_bohr[c]; });
      w.x = x; w.v = v;
      for (const a of op.atoms) { w.atoms.push({ id: a.id, element: a.element }); w.used.add(a.id); }
      w.fragments.push(frag);
      w.charge = op.world_charge; w.unpaired = op.world_unpaired;
      w.f = null; w.epot = null; w.bonds = null; w.mass = null;
      return;
    }
    case 'remove': {
      const idx = indices(w, op.atoms), gone = new Set(idx), keep = w.atoms.map((_, i) => i).filter((i) => !gone.has(i));
      checkSpin(keep.map((i) => w.atoms[i].element), op.world_charge, op.world_unpaired, 'the world after remove');
      const pick = (a) => Float64Array.from({ length: 3 * keep.length }, (_, k) => a[3 * keep[(k / 3) | 0] + k % 3]);
      const ids = new Set(op.atoms);
      w.x = pick(w.x); w.v = pick(w.v);
      w.atoms = keep.map((i) => w.atoms[i]);
      for (const f of w.fragments) f.atoms = f.atoms.filter((id) => !ids.has(id));
      w.fragments = w.fragments.filter((f) => f.atoms.length);
      w.charge = op.world_charge; w.unpaired = op.world_unpaired;
      w.f = null; w.epot = null; w.bonds = null; w.mass = null;
      return;
    }
    case 'translate': {
      need(vec3(op.by_bohr), 'translate: by_bohr must be three numbers');
      for (const i of indices(w, op.atoms)) for (let k = 0; k < 3; k++) w.x[3 * i + k] += op.by_bohr[k];
      w.f = null; w.epot = null; w.bonds = null;
      return;
    }
    case 'rotate': {
      need(vec3(op.center_bohr) && vec3(op.axis) && num(op.angle_rad), 'rotate: center_bohr, axis (three numbers each) and angle_rad');
      const o = op.center_bohr, u = op.axis, a = op.angle_rad;
      for (const i of indices(w, op.atoms)) {
        const p = rotate(sub(atom(w.x, i), o), u, a), q = rotate(atom(w.v, i), u, a);
        for (let k = 0; k < 3; k++) { w.x[3 * i + k] = o[k] + p[k]; w.v[3 * i + k] = q[k]; }
      }
      w.f = null; w.epot = null; w.bonds = null;
      return;
    }
    case 'set_state': {
      const idx = indices(w, op.atoms);
      for (const key of ['position_bohr', 'velocity_au']) if (op[key] !== undefined) need(Array.isArray(op[key]) && op[key].length === idx.length && op[key].every(vec3), `set_state: ${key} needs three numbers for each atom`);
      idx.forEach((i, k) => {
        for (let c = 0; c < 3; c++) {
          if (op.position_bohr) w.x[3 * i + c] = op.position_bohr[k][c];
          if (op.velocity_au) w.v[3 * i + c] = op.velocity_au[k][c];
        }
      });
      if (op.position_bohr) { w.f = null; w.epot = null; w.bonds = null; }
      return;
    }
    case 'set': return applySet(w, op);
    default: throw new ActionError(`unknown resolved action "${op.op}"`);
  }
}

const SET_KEYS = ['engine', 'dynamics', 'thermostat', 'wall', 'world_charge', 'world_unpaired'];

function applySet(w, op) {
  const extra = Object.keys(op).filter((k) => k !== 'op' && !SET_KEYS.includes(k));
  need(!extra.length, `set: unknown fields ${extra.join(', ')}; known: ${SET_KEYS.join(', ')}`);
  const m = structuredClone(w.model);
  const thermostat = (t) => {
    if (t === null) { m.dynamics.thermostat = null; return; }
    const base = { ...(m.dynamics.thermostat ?? {}) };
    if ('seed' in t) delete base.rng_state;
    if ('rng_state' in t) delete base.seed;
    m.dynamics.thermostat = { ...base, ...t };
  };
  if (op.engine) Object.assign(m.engine, op.engine);
  if (op.dynamics) {
    const { thermostat: t, ...rest } = op.dynamics;
    Object.assign(m.dynamics, rest);
    if ('thermostat' in op.dynamics) thermostat(t);
  }
  if ('thermostat' in op) thermostat(op.thermostat);
  if ('wall' in op) m.wall = op.wall === null ? null : { ...(m.wall ?? {}), ...op.wall };
  let model;
  try { model = checkModel(m); } catch (e) { throw new ActionError(`set: ${e.message}`); }
  const charge = op.world_charge ?? w.charge, unpaired = op.world_unpaired ?? w.unpaired;
  checkSpin(w.atoms.map((a) => a.element), charge, unpaired, 'the world after set');
  w.model = model; w.charge = charge; w.unpaired = unpaired;
  if (op.engine || 'wall' in op || 'world_charge' in op || 'world_unpaired' in op) { w.f = null; w.epot = null; }
}

// ---- interpretations: op -> resolved form, applied as it goes through emit()

function moleculeOf(env, molecule) {
  const m = typeof molecule === 'string' ? env.molecules?.[molecule] : molecule;
  need(m, typeof molecule === 'string' ? `no molecule "${molecule}" in the scenario` : 'add: molecule is a name from the scenario\'s molecules or an object');
  need(Array.isArray(m.atoms) && m.atoms.length && m.atoms.every((a) => a.element in NUMBERS && vec3(a.position_A)), 'a molecule has atoms with element and position_A');
  return m;
}

// atoms of `what`, at least one
const pick = (c, what) => { const idx = resolve(c, what); need(idx.length, `${JSON.stringify(what)} matches no atom`); return idx; };

const ACTIONS = {
  async add(w, a, emit, env) {
    const m = moleculeOf(env, a.molecule);
    need(typeof a.as === 'string', 'add: "as" names the fragment');
    need(Array.isArray(a.ids) && a.ids.length === m.atoms.length, `add: "ids" gives one id per atom: ${m.atoms.length}`);
    need(vec3(a.center_A), 'add: center_A, three numbers: where the centre of the molecule goes');
    need(Number.isInteger(a.world_charge) && Number.isInteger(a.world_unpaired), 'add: world_charge and world_unpaired: the charge and unpaired electrons of the world after it');
    const c = [0, 1, 2].map((k) => m.atoms.reduce((s, p) => s + p.position_A[k], 0) / m.atoms.length);
    const atoms = m.atoms.map((p, i) => ({ id: a.ids[i], element: p.element, position_bohr: [0, 1, 2].map((k) => (p.position_A[k] - c[k] + a.center_A[k]) / A) }));
    emit({ op: 'add', as: a.as, atoms, world_charge: a.world_charge, world_unpaired: a.world_unpaired });
    const frag = w.fragments[w.fragments.length - 1];
    if (Number.isInteger(m.charge)) frag.charge = m.charge;
    if (Number.isInteger(m.unpaired)) frag.unpaired = m.unpaired;
    return env.report ? { fragment: a.as, atoms: frag.atoms, ...(await placement(w, frag.atoms.map((_, k) => w.atoms.length - frag.atoms.length + k), env)) } : null;
  },

  async remove(w, a, emit) {
    const idx = pick(ctxOf(w), a.what);
    need(Number.isInteger(a.world_charge) && Number.isInteger(a.world_unpaired), 'remove: world_charge and world_unpaired: the charge and unpaired electrons of the world after it (the query "part" gives a hint)');
    const ids = idsOf(w, idx);
    emit({ op: 'remove', atoms: ids, world_charge: a.world_charge, world_unpaired: a.world_unpaired });
    return { removed: ids };
  },

  // moves the atoms `what` so that `anchor` (default: their centroid) lands at `at`:
  // { position_A }, or { from, distance_A, along? } with `along` an axis or a point to head
  // for (default: keep the direction from `from` to the anchor)
  async place(w, a, emit, env) {
    const c = ctxOf(w), idx = pick(c, a.what);
    const p0 = a.anchor !== undefined ? point(c, a.anchor) : centroid(w.x, idx), at = a.at;
    need(at && typeof at === 'object', 'place: "at" is { position_A } or { from, distance_A, along? }');
    let target;
    if ('position_A' in at) target = point(c, at);
    else {
      need(num(at.distance_A), 'place: at.distance_A');
      need(!resolve(c, at.from).some((i) => idx.includes(i)), `place: "${at.from}" is among the atoms being moved`);
      const o = point(c, at.from);
      let dir;
      if (at.along === undefined) dir = unit(sub(p0, o));
      else if (typeof at.along === 'object' && 'from' in at.along || typeof at.along === 'string' && /\.(lp|normal)$/.test(at.along)) {
        const ax = axis(c, at.along);
        dir = ax.twoSided && dot(ax.dir, sub(p0, o)) < 0 ? scale(ax.dir, -1) : ax.dir;
      } else dir = unit(sub(point(c, at.along), o));
      need(norm(dir) > 0, 'place: no direction to place along');
      target = add(o, scale(dir, at.distance_A / A));
    }
    emit({ op: 'translate', atoms: idsOf(w, idx), by_bohr: sub(target, p0) });
    return env.report ? await placement(w, idx, env) : null;
  },

  // turns the atoms `what` about the axis origin so that the axis points at `toward`; `roll`
  // then turns them about that line until `roll.atom` faces `roll.toward` as well as it can
  async orient(w, a, emit, env) {
    const c = ctxOf(w), idx = pick(c, a.what), ax = axis(c, a.axis);
    const t = unit(sub(point(c, a.toward), ax.origin));
    need(norm(t) > 0, 'orient: the target is at the origin of the axis');
    const dir = ax.twoSided && dot(ax.dir, t) < 0 ? scale(ax.dir, -1) : ax.dir;
    const { axis: u, angle } = rotationBetween(dir, t), ids = idsOf(w, idx);
    emit({ op: 'rotate', atoms: ids, center_bohr: ax.origin, axis: u, angle_rad: angle });
    let rolled = 0;
    if (a.roll) {
      const c2 = ctxOf(w), p = sub(atom(w.x, one(c2, a.roll.atom)), ax.origin), q = sub(point(c2, a.roll.toward), ax.origin);
      const pa = sub(p, scale(t, dot(p, t))), pb = sub(q, scale(t, dot(q, t)));
      if (norm(pa) > 1e-6 && norm(pb) > 1e-6) {
        rolled = Math.atan2(dot(cross(pa, pb), t), dot(pa, pb));
        emit({ op: 'rotate', atoms: ids, center_bohr: ax.origin, axis: t, angle_rad: rolled });
      }
    }
    if (!env.report) return null;
    const c3 = ctxOf(w), after = axis(c3, a.axis);
    const ang = angleOf(after.twoSided && dot(after.dir, t) < 0 ? scale(after.dir, -1) : after.dir, sub(point(c3, a.toward), after.origin));
    return { turned_deg: angle * DEG, rolled_deg: rolled * DEG, axis_to_target_deg: ang * DEG, ...(await placement(w, idx, env)) };
  },

  // sets the relative motion of the centres of mass of two sets: kinetic energy of the
  // relative motion, aimed to pass impact_A from the other's centre (offset towards `side`).
  // Momentum is kept, and the motion inside each set too.
  async push(w, a, emit) {
    const c = ctxOf(w), Ai = pick(c, a.what), Bi = pick(c, a.toward), m = massesOf(w), impact = a.impact_A ?? 0;
    need(!Ai.some((i) => Bi.includes(i)), 'push: the two sets overlap');
    need(num(a.energy_kcal_mol) && a.energy_kcal_mol >= 0, 'push: energy_kcal_mol >= 0');
    const p = centreOfMass(w, Ai, m), q = centreOfMass(w, Bi, m), M = p.M + q.M, mu = p.M * q.M / M, d = sub(q.r, p.r), dist = norm(d), dir = unit(d);
    let aim = dir;
    if (impact) {
      const bb = impact / A;
      need(bb < dist, `push: impact ${impact} A is not less than the distance ${dist * A} A`);
      let ref = a.side !== undefined ? sub(point(c, a.side), p.r) : [0, 0, 1];
      if (norm(cross(ref, dir)) < 1e-6 * norm(ref)) ref = a.side !== undefined ? (() => { throw new ActionError('push: "side" lies on the line of the centres'); })() : [1, 0, 0];
      const pr = unit(sub(ref, scale(dir, dot(ref, dir)))), th = Math.asin(bb / dist);
      aim = add(scale(dir, Math.cos(th)), scale(pr, Math.sin(th)));
    }
    const urel = Math.sqrt(2 * (a.energy_kcal_mol / KCAL) / mu), vcm = scale(add(scale(p.v, p.M), scale(q.v, q.M)), 1 / M);
    const da = sub(add(vcm, scale(aim, urel * q.M / M)), p.v), db = sub(sub(vcm, scale(aim, urel * p.M / M)), q.v);
    const all = [...Ai, ...Bi].sort((x, y) => x - y), inA = new Set(Ai);
    emit({ op: 'set_state', atoms: idsOf(w, all), velocity_au: all.map((i) => add(atom(w.v, i), inA.has(i) ? da : db)) });
    return { collision: collision(w, Ai, Bi) };
  },

  // Maxwell–Boltzmann velocities at exactly that temperature, without drift, from a stream
  // of its own: the same seed gives the same velocities
  async thermalize(w, a, emit) {
    need(num(a.temperature_K) && a.temperature_K >= 0, 'thermalize: temperature_K >= 0');
    need(Number.isInteger(a.seed), 'thermalize: seed, a whole number');
    const idx = pick(ctxOf(w), a.what ?? 'all'), m = massesOf(w), v = w.v.slice();
    maxwell(v, m, idx, a.temperature_K, stream(a.seed));
    emit({ op: 'set_state', atoms: idsOf(w, idx), velocity_au: idx.map((i) => atom(v, i)) });
    return { temperature_K: temperature(w.v, m, idx) };
  },

  // every molecule of `what` (a fragment name or a list of them, each one molecule) is shaken
  // on its own for `fs` at the temperature, then laid back onto its place by the best
  // mass-weighted overlay, its velocities turned the same way: thermal inner geometry and
  // motion, the same arrangement
  async shake(w, a, emit) {
    need(num(a.fs) && a.fs >= 0, 'shake: fs >= 0');
    need(num(a.temperature_K) && a.temperature_K >= 0, 'shake: temperature_K >= 0');
    need(Number.isInteger(a.seed), 'shake: seed, a whole number');
    if (a.fs === 0) return { shaken: [], note: 'fs is 0: nothing to do' };
    const tau = a.tau_fs ?? w.model.dynamics.thermostat?.tau_fs;
    need(num(tau) && tau > 0, 'shake: tau_fs, or a thermostat in the model to take it from');
    const c = ctxOf(w), groups = (Array.isArray(a.what) ? a.what : [a.what]).map((s) => ({ name: s, idx: pick(c, s) }));
    const seen = new Set();
    for (const g of groups) for (const i of g.idx) { need(!seen.has(i), `shake: ${w.atoms[i].id} is in two of the molecules`); seen.add(i); }
    const r = stream(a.seed), m = massesOf(w), notes = [], out = [];
    const xs = [], vs = [], all = [];
    for (const g of groups) {
      const frag = w.fragments.find((f) => f.name === g.name);
      let charge = 0, unpaired;
      if (g.idx.length === w.atoms.length) { charge = w.charge; unpaired = w.unpaired; }
      else if (frag && Number.isInteger(frag.charge)) { charge = frag.charge; unpaired = frag.unpaired; }
      else notes.push(`${g.name}: its charge is not known, shaken as neutral`);
      const gm = g.idx.map((i) => m[i]);
      if (g.idx.length > 1) {
        const model = { ...w.model, wall: null, dynamics: { ...w.model.dynamics, thermostat: { type: 'langevin', temperature_K: a.temperature_K, tau_fs: tau, remove_drift: true, rng_state: 0 } } };
        const s = emptyWorld(model);
        s.atoms = g.idx.map((i) => w.atoms[i]);
        s.x = Float64Array.from({ length: 3 * g.idx.length }, (_, k) => w.x[3 * g.idx[(k / 3) | 0] + k % 3]);
        s.v = new Float64Array(3 * g.idx.length);
        s.charge = charge; s.unpaired = unpaired ?? electronsOf(s.atoms.map((x) => x.element), charge) % 2;
        const sm = Float64Array.from(gm), local = g.idx.map((_, k) => k);
        const e0 = await evaluate(s, w.calc.side, true);
        need(e0.ok, `shake: ${g.name} on its own: the calculator failed: ${e0.error}`);
        maxwell(s.v, sm, local, a.temperature_K, r);
        model.dynamics.thermostat.rng_state = r.state;
        const n = Math.round(a.fs / w.model.dynamics.dt_fs);
        for (let k = 0; k < n; k++) { const q = await step(s, w.calc.side, sm); need(q.ok, `shake: ${g.name} failed at step ${k}: ${q.error}`); }
        r.state = model.dynamics.thermostat.rng_state;
        const M = gm.reduce((t, x) => t + x, 0);
        const comOf = (x, idx) => idx.reduce((t, i, k) => add(t, scale(atom(x, i), gm[k] / M)), [0, 0, 0]);
        const c0 = comOf(w.x, g.idx), c1 = comOf(s.x, local);
        const R = bestRotation(local.map((k) => sub(atom(s.x, k), c1)), g.idx.map((i) => sub(atom(w.x, i), c0)), gm);
        g.idx.forEach((i, k) => { all.push(i); xs.push(add(c0, applyMatrix(R, sub(atom(s.x, k), c1)))); vs.push(applyMatrix(R, atom(s.v, k))); });
        out.push(g.name);
      }
    }
    if (all.length) emit({ op: 'set_state', atoms: idsOf(w, all), position_bohr: xs, velocity_au: vs });
    return { shaken: out, ...(notes.length ? { notes } : {}) };
  },

  async set(w, a, emit) {
    const { op, ...rest } = a;
    emit({ op: 'set', ...structuredClone(rest) });
    return null;
  },

};

export const ACTION_NAMES = Object.keys(ACTIONS);

// what a placing action left behind: bonds it made or broke, contacts and the interaction
// of the moved atoms with the rest
async function placement(w, moved, env) {
  const after = bondsOf(w), before = env.bondsBefore;
  const out = before ? { bonds_changed: bondEvents(w.atoms, remap(before, env.idsBefore, w), after) } : {};
  const set = new Set(moved), rest = w.atoms.map((_, i) => i).filter((i) => !set.has(i));
  if (!rest.length) return out;
  out.contacts = contacts(ctxOf(w), moved, rest, 3);
  try { out.interaction = (await interaction(w, moved, rest)).answer; } catch (e) { out.interaction = { error: e.message }; }
  return out;
}

// a bond graph over the atom ids of an earlier world, in the indices of w
function remap(bonds, ids, w) {
  const at = new Map(w.atoms.map((a, i) => [a.id, i])), out = new Set();
  for (const b of bonds) {
    const [i, j] = b.split('-').map((k) => at.get(ids[+k]));
    if (i !== undefined && j !== undefined) out.add(i < j ? `${i}-${j}` : `${j}-${i}`);
  }
  return out;
}

// the world's state that an action may change, to put back when it fails halfway
function keep(w) {
  return { x: w.x, v: w.v, atoms: [...w.atoms], fragments: structuredClone(w.fragments), model: w.model, charge: w.charge, unpaired: w.unpaired, f: w.f, epot: w.epot, bonds: w.bonds, mass: w.mass, used: new Set(w.used) };
}

// Applies one intervention at the current boundary. Returns { resolved, report }. On an
// error the world is as it was and nothing is resolved.
// env: { molecules (the scenario's), report (bool: compute what placing left behind) }
export async function act(w, a, env = {}) {
  need(a && typeof a === 'object', `an action is an object with "op", not ${JSON.stringify(a)}`);
  const resolvedOnly = ['translate', 'rotate', 'set_state'].includes(a.op) || (['add', 'remove'].includes(a.op) && Array.isArray(a.atoms));
  const fn = resolvedOnly ? null : ACTIONS[a.op];
  need(resolvedOnly || fn, `unknown action "${a.op}"; known: ${ACTION_NAMES.join(', ')}, and the resolved ${RESOLVED.join(', ')}`);
  const saved = keep(w), resolved = [];
  const emit = (op) => { applyResolved(w, op); resolved.push(op); };
  const e = { ...env };
  if (env.report) { e.bondsBefore = bondsOf(w); e.idsBefore = w.atoms.map((x) => x.id); }
  // the arrays are replaced by fresh copies so that a failure can put the old ones back
  w.x = w.x.slice(); w.v = w.v.slice();
  try {
    if (resolvedOnly) { emit(structuredClone(a)); return { resolved, report: null }; }
    return { resolved, report: await fn(w, a, emit, e) };
  } catch (err) {
    Object.assign(w, saved);
    if (err instanceof ActionError) throw err;
    if (err instanceof ScenarioError || err instanceof SelectorError) {
      const e2 = new ActionError(err.message, { cause: err });
      if (err.candidates) e2.candidates = err.candidates;
      throw e2;
    }
    throw err;
  }
}
