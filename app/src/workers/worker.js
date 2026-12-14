// Runs the quantum engine (GFN2-xTB), the world of the dynamics and geometry optimization
// off the main thread.
//
// Engine interface. Request: { numbers, positions (bohr, flat 3n),
// charge, etemp (K), forces, unpaired (number of unpaired electrons) }. Result: { ok, converged, error?, energy (Eh), forces (Eh/bohr)
// or null, charges, dipoles (3 per atom), quadrupoles (6 per atom: xx, xy, yy, xz, yz, zz, traceless; the
// Mulliken multipoles of the atoms), eps (Eh), occ, coeff (nmo x nao, orbital by orbital), nao, nmo, shells, iterations }.
// A shell is { atom, l, alpha[], coeff[] }: the radial part is sum_k coeff_k exp(-alpha_k r^2),
// multiplied by 1 for l = 0, by x, y, z (in this AO order) for l = 1, and by the five
// quadratic polynomials listed in orbitals.js for l = 2.
//
// The dynamics is a world of the engine core (engine/src/engine.js): this worker is the loop
// around its iterate(), which keeps the pace (speed, pause, single steps) and applies what the
// page asks for at the boundary between two steps. Coordinates are those of the world, which
// never moves under the page: the page keeps its own point to look at.
//
// Messages in:
//   { type: 'compute', id, ...request }   one calculation; if several pile up, only the newest runs
//   { type: 'md', cmd: 'init', session, numbers, positions, charge, unpaired, fragments, names, params, etemp, speed, wall, seed }
//        fragments: for every atom the number of the molecule it came from, names: their names;
//        params: { dt, thermostat, temperature, tau }; wall: { center, radius } (bohr) or null
//   { type: 'md', cmd: 'run' | 'pause' | 'step', seq, stop?, n? }   seq: the number of the command, echoed in the frames;
//        stop (run): { for_fs?, events? } stops the run after this much simulated time or on the first
//        event that matches one of `events` ({ type, atoms? }); the frame that answers carries `stopped`;
//        n (step): how many steps
//   { type: 'md', cmd: 'stop' }
//   { type: 'md', cmd: 'set', params?, etemp?, speed?, unpaired?, wall? }
//   { type: 'md', cmd: 'shift', atoms, by }                     a molecule moved by hand: the atoms (indices), by a vector (bohr)
//   { type: 'md', cmd: 'turn', atoms, turns }                   and turned about its centroid: [[unit axis, angle], ...]
//   { type: 'md', cmd: 'drop', keep, charge, unpaired }          the run goes on with the atoms `keep` alone; the frame that answers carries `kept`
//   { type: 'relax', cmd: 'start', session, numbers, positions, charge, etemp, unpaired }   geometry optimization
//   { type: 'relax', cmd: 'stop' }
//   { type: 'port', port }                one end of a channel to the picture's worker (view-worker.js)
//   { type: 'api', id, session, do, ... }  a request of an agent through window.chemsim (main.js):
//        observe { queries }, intervene { actions }, status, events { since }, journal, save_world;
//        answered with { type: 'api', id, ... }. What an agent does is journalled as 'ai'.
// Messages out: compute results (with the request's id) and { type: 'relax-frame', session,
// done, converged, error?, positions, energy, gmax, steps, result }. The frames of the dynamics
// go to the picture's worker, which adds the orbitals and hands them to the page as
// { type: 'md-frame', session, running, time, steps, epot, ekin, etot, temperature, positions, rate, result, kept?, error? }.
import { createXtbEngine } from '../../engine/src/xtb.js';
import { minimize, modelGuess } from '../relax.js';
import { createEngine } from '../../engine/src/engine.js';
import { request } from '../../engine/src/integrate.js';
import { SYMBOLS, NUMBERS, VALENCE, BOHR_ANGSTROM } from '../../engine/src/units.js';
import { rotate } from '../../engine/src/geometry.js';
import { resolve, ctxOf, point, axis } from '../../engine/src/select.js';
import { ID } from '../../engine/src/world.js';

// the module is compiled once; every calculator is an instance of it
let module = null;
const compiled = () => (module ??= fetch(new URL('../../engine/xtb_wasm.wasm', import.meta.url))
  .then((r) => { if (!r.ok) throw new Error(`xtb_wasm.wasm: HTTP ${r.status}`); return r.arrayBuffer(); })
  .then((b) => WebAssembly.compile(b)));
const newCalculator = async () => createXtbEngine(await compiled());
let xtb = null;
const engine = async () => (xtb ??= newCalculator());
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
// ---- single calculations
let pending = null, running = false;
async function drain() {
  if (running) return;
  running = true;
  while (pending) {
    const req = pending;
    pending = null;
    let res;
    const t0 = performance.now();
    try {
      res = (await engine()).compute(req);
    } catch (e) {
      res = { ok: false, converged: true, error: String(e?.message ?? e) };
    }
    res.id = req.id;
    res.ms = performance.now() - t0;
    postMessage(res);
    await sleep(0); // let queued messages replace `pending`
  }
  running = false;
}

// ---- molecular dynamics: a world of the engine core and the loop around it
// SCF accuracy during dynamics: 10 times tighter than axtb's default. Measured: the energy
// drift without thermostat falls from ~4e-6 to ~2e-7 Eh/atom/ps for ~15 % more time per step.
const MD_ACCURACY = 0.1;
const TICK = 16; // ms between frames sent to the page
const WALL_K = 0.1; // hartree / bohr^2: how hard the soft wall pushes back
const core = createEngine({ calculator: newCalculator });
// { session, w, run, it (the iterator of the run), speed (fs of simulation per second, 0 = as
// fast as possible), running, rate, noise (the thermostat's stream while it is off) }
let md = null;
let looping = false;
const BY = 'user'; // who the journal says acted: everything here comes from the page

const wallOf = (wall) => (wall ? { center_bohr: [...wall.center], radius_bohr: wall.radius, k_Eh_per_bohr2: WALL_K } : null);
const thermostatOf = (p, state) => ({ type: 'langevin', temperature_K: p.temperature, tau_fs: p.tau, remove_drift: true, rng_state: state });

// the world the page starts a run with: its nuclei at rest, named element + running number,
// with the molecules they came from as fragments
function scenarioOf(msg, noiseSeed) {
  const count = {}, elements = msg.numbers.map((z) => SYMBOLS[z]);
  const ids = elements.map((el) => el + (count[el] = (count[el] ?? 0) + 1));
  const names = [];
  for (const name of msg.names) { let n = name, k = 2; while (names.includes(n) || ids.includes(n)) n = `${name}#${k++}`; names.push(n); }
  return {
    format: 'chemsim-scenario/1',
    parameters: {},
    model: {
      engine: { method: 'GFN2-xTB', scf_accuracy: MD_ACCURACY, electronic_temperature_K: msg.etemp, solvent: null },
      dynamics: { integrator: 'BAOAB', dt_fs: msg.params.dt, thermostat: msg.params.thermostat ? thermostatOf(msg.params, noiseSeed) : null },
      wall: wallOf(msg.wall),
      rng: { algorithm: 'mulberry32' },
    },
    world: {
      time_fs: 0, charge: msg.charge, unpaired: msg.unpaired,
      atoms: ids.map((id, i) => ({ id, element: elements[i], position_bohr: [0, 1, 2].map((k) => msg.positions[3 * i + k]), velocity_au: [0, 0, 0] })),
      fragments: names.map((name, f) => ({ name, atoms: ids.filter((_, i) => msg.fragments[i] === f) })).filter((f) => f.atoms.length),
    },
    program: { steps: [] },
  };
}

// the frames of the dynamics, through the picture's worker (in order: it adds the orbitals)
let view = null;
const toView = (meta, req = null) => view?.postMessage({ meta, request: req });

async function frame(extra = {}) {
  const m = md;
  // a change in which atoms there are goes with the next frame, whichever sends it
  if (m.scene) { extra = { ...extra, scene: m.scene }; m.scene = null; }
  const f = await core.frame(m.w);
  const e = (await core.observe(m.w, ['energy'])).answer, t = (await core.observe(m.w, ['temperature'])).answer;
  if (md !== m) return;
  toView({
    type: 'md-frame', session: m.session, seq: m.seq, running: m.running, time: f.at.time_fs, steps: f.at.step,
    epot: e.potential_Eh, ekin: e.kinetic_Eh, etot: e.total_Eh, temperature: t,
    positions: f.positions_bohr, rate: m.rate, ...extra,
  }, { ...request(m.w, { x: f.positions_bohr, orbitals: true }), forces: false });
}

function fail(error, converged = true) {
  md.running = false;
  toView({ type: 'md-frame', session: md.session, running: false, error, converged });
}

async function mdInit(msg) {
  // the thermal velocities and the thermostat's kicks come from streams of their own
  const seed = msg.seed >>> 0, noiseSeed = (seed ^ 0x9e3779b9) >>> 0;
  const state = { session: msg.session, seq: 0, speed: msg.speed, running: false, rate: 0, noise: noiseSeed };
  const started = await core.start(scenarioOf(msg, noiseSeed));
  Object.assign(state, { w: started.world_state, run: started.run_state, it: null, lastStep: started.world_state.step });
  await core.intervene(state.w, { op: 'thermalize', temperature_K: msg.params.temperature, seed }, BY, { run: state.run, report: false });
  md = state;
  await frame();
}

// one step: the next boundary of the run that comes after a step; { error, converged } if the
// calculator failed
async function stepOnce() {
  for (;;) {
    md.it ??= core.iterate(md.w, md.run);
    const { value: b, done } = await md.it.next();
    if (done) { md.it = null; return { error: md.run.failed ?? 'the run has ended', converged: true }; }
    const failed = b.events.find((e) => e.type === 'engine-failed');
    if (failed) { md.it = null; return { error: failed.error, converged: failed.converged }; }
    // the first boundary of an iterator is the one the run stands at: no step yet
    if (b.at.step !== md.lastStep) { md.lastStep = b.at.step; return { at: b.at, events: b.events }; }
  }
}

// whether a run asked to stop (`stop` of 'run') has got there on this step: why, or null
const matches = (e, want) => e.type === want.type && (!want.atoms || want.atoms.every((a) => e.atoms?.includes(a)));
function reached(stop, r) {
  if (!stop) return null;
  const e = stop.events && r.events.find((x) => stop.events.some((want) => matches(x, want)));
  if (e) return { why: 'event', event: e };
  if (stop.time_fs !== undefined && r.at.time_fs >= stop.time_fs - 1e-9) return { why: 'for_fs' };
  return null;
}

async function mdLoop() {
  if (looping) return;
  looping = true;
  let carry = 0, last = performance.now(), count = 0, since = last;
  while (md?.running) {
    const m = md, start = performance.now();
    // how many steps this tick: the simulation advances `speed` fs per second of wall time
    carry = m.speed > 0 ? Math.min(carry + m.speed / m.w.model.dynamics.dt_fs * Math.min(0.1, (start - last) / 1000), 1e4) : Infinity;
    last = start;
    const want = Math.floor(carry);
    let done = 0, failed = null, stopped = null;
    while (done < want) {
      const r = await stepOnce();
      if (r.error) { failed = r; break; }
      done++;
      if ((stopped = reached(m.stop, r))) break;
      if (performance.now() - start > TICK - 4) break;
    }
    if (md !== m) break;
    carry = m.speed > 0 ? carry - done : 0;
    count += done;
    if (start - since > 500) { m.rate = count / (performance.now() - since) * 1000; count = 0; since = performance.now(); }
    if (failed) { fail(failed.error, failed.converged); break; }
    if (stopped) { m.running = false; m.stop = null; await frame({ stopped }); break; }
    if (done) await frame();
    await sleep(Math.max(0, TICK - (performance.now() - start)));
  }
  looping = false;
}

// an action of the page at the current boundary, into the journal
const act = (a) => core.intervene(md.w, a, BY, { run: md.run, report: false });

async function set(msg) {
  const d = md.w.model.dynamics, change = {};
  if (msg.speed !== undefined) md.speed = msg.speed;
  if (msg.params) {
    const p = msg.params;
    if (p.dt !== undefined && p.dt !== d.dt_fs) change.dynamics = { dt_fs: p.dt };
    if (p.thermostat === false && d.thermostat) { md.noise = d.thermostat.rng_state; change.thermostat = null; }
    else if (p.thermostat !== false && p.temperature !== undefined) {
      // switched on again, the thermostat goes on with its stream where it stopped
      change.thermostat = d.thermostat ? { temperature_K: p.temperature, tau_fs: p.tau } : thermostatOf(p, md.noise);
    }
  }
  if (msg.etemp !== undefined) change.engine = { electronic_temperature_K: msg.etemp };
  if (msg.wall !== undefined) change.wall = wallOf(msg.wall);
  if (msg.unpaired !== undefined) change.world_unpaired = msg.unpaired;
  if (Object.keys(change).length) await act({ op: 'set', ...change });
  // what is drawn depends on these: a new frame unless the loop sends one anyway
  if (!md.running && (change.engine || change.world_unpaired !== undefined || change.wall !== undefined)) await frame();
}

// a molecule moved or turned by hand, from where its nuclei are now
async function shift(msg) {
  await act({ op: 'translate', atoms: msg.atoms.map((i) => md.w.atoms[i].id), by_bohr: msg.by });
  if (!md.running) await frame();
}
async function turn(msg) {
  const w = md.w, ids = msg.atoms.map((i) => w.atoms[i].id), c = [0, 1, 2].map((k) => msg.atoms.reduce((s, i) => s + w.x[3 * i + k], 0) / msg.atoms.length);
  for (const [axis, angle] of msg.turns) await act({ op: 'rotate', atoms: ids, center_bohr: c, axis, angle_rad: angle });
  if (!md.running) await frame();
}

// What has flown away is left out: the run goes on with the atoms `keep` alone. The rest is
// first tried on its own in a copy of the world: if it cannot be solved, the run is left as it was.
async function drop(msg) {
  const w = md.w, keep = new Set(msg.keep), gone = w.atoms.filter((_, i) => !keep.has(i)).map((a) => a.id);
  const remove = { op: 'remove', what: gone, world_charge: msg.charge, world_unpaired: msg.unpaired };
  try {
    const probe = await core.load_world(core.save_world(w));
    await core.intervene(probe, remove, BY, { report: false });
    const e = await core.observe(probe, ['energy']);
    if (e.error) throw new Error(e.error);
  } catch (err) {
    return fail(String(err?.message ?? err));
  }
  await act(remove);
  await frame({ kept: msg.keep, charge: msg.charge, unpaired: msg.unpaired });
}

// ---- requests of an agent (window.chemsim in main.js)
const AI = 'ai';
// which atoms there are, for the page to rebuild its picture of the scene from
const sceneOf = (w) => ({
  ids: w.atoms.map((a) => a.id), elements: w.atoms.map((a) => a.element),
  fragments: w.fragments.map((f) => ({ name: f.name, atoms: [...f.atoms] })), charge: w.charge, unpaired: w.unpaired,
});
const A = BOHR_ANGSTROM;
const electronsOf = (elements, charge) => elements.reduce((e, el) => e + VALENCE[NUMBERS[el]], 0) - charge;
// unpaired electrons near `want` that fit the parity of `electrons`
const fitting = (want, electrons) => { const u = Math.max(0, want); return (electrons - u) % 2 === 0 ? u : u > 0 ? u - 1 : 1; };

// A fragment's name from the molecule's: as it is if the engine takes it ('h2o', 'Ethanol'),
// with spaces as '_' ('acetic_acid'), else the formula ('O=C=O' -> 'co2')
function nameFor(name, elements) {
  const tidy = String(name ?? '').trim().toLowerCase().replace(/\s+/g, '_');
  if (ID.test(tidy)) return tidy;
  const n = {};
  for (const el of elements) n[el] = (n[el] ?? 0) + 1;
  const order = Object.keys(n).sort((a, b) => (a === 'C' ? -2 : a === 'H' && n.C ? -1 : 0) - (b === 'C' ? -2 : b === 'H' && n.C ? -1 : 0) || a.localeCompare(b));
  return order.map((el) => el.toLowerCase() + (n[el] > 1 ? n[el] : '')).join('') || 'molecule';
}

// What the agent may leave out of add and remove, filled in from the world: the atom ids
// (element and the next number never used), the fragment's name, where the molecule goes
// (beside what is there, along +x), and the charge and unpaired electrons of the world after it.
async function completed(a) {
  const w = md.w;
  if (a?.op === 'add' && a.molecule && typeof a.molecule === 'object' && Array.isArray(a.molecule.atoms)) {
    const m = a.molecule, els = m.atoms.map((p) => p.element), out = { ...a };
    if (!out.ids) {
      const next = {};
      for (const id of w.used) { const k = /^([A-Z][a-z]?)(\d+)$/.exec(id); if (k) next[k[1]] = Math.max(next[k[1]] ?? 0, +k[2]); }
      out.ids = els.map((el) => el + (next[el] = (next[el] ?? 0) + 1));
    }
    if (!out.as) {
      const base = nameFor(m.name, els), taken = new Set([...w.fragments.map((f) => f.name), ...w.used]);
      let n = base, k = 2;
      while (taken.has(n)) n = `${base}#${k++}`;
      out.as = n;
    }
    if (!out.center_A) {
      const n = w.atoms.length, c = [0, 1, 2].map((k) => (n ? w.atoms.reduce((s, _, i) => s + w.x[3 * i + k], 0) / n : 0));
      let R = 0;
      for (let i = 0; i < n; i++) R = Math.max(R, Math.hypot(w.x[3 * i] - c[0], w.x[3 * i + 1] - c[1], w.x[3 * i + 2] - c[2]));
      const mc = [0, 1, 2].map((k) => m.atoms.reduce((s, p) => s + p.position_A[k], 0) / m.atoms.length);
      const r = Math.max(...m.atoms.map((p) => Math.hypot(...p.position_A.map((v, k) => v - mc[k]))));
      out.center_A = [c[0] * A + (n ? R * A + r + 3 : 0), c[1] * A, c[2] * A];
    }
    const charge = m.charge ?? 0, own = m.unpaired ?? electronsOf(els, charge) % 2;
    out.world_charge ??= w.charge + charge;
    out.world_unpaired ??= fitting(w.unpaired && own ? Math.abs(w.unpaired - own) : w.unpaired + own, electronsOf([...w.atoms.map((x) => x.element), ...els], out.world_charge));
    return out;
  }
  if (a?.op === 'remove' && a.what !== undefined && (a.world_charge === undefined || a.world_unpaired === undefined)) {
    const part = await core.observe(w, ['part', a.what]);
    if (part.error) return a; // the action says what is wrong with `what`
    const out = { ...a }, gone = new Set(resolve(ctxOf(w), a.what));
    const left = w.atoms.filter((_, i) => !gone.has(i)).map((x) => x.element);
    out.world_charge ??= w.charge - part.answer.charge;
    out.world_unpaired ??= fitting(Math.abs(w.unpaired - part.answer.unpaired), electronsOf(left, out.world_charge));
    return out;
  }
  return a;
}

// a molecule added beyond the wall would be thrown in by it: the wall grows to hold it, as it
// does when a molecule is carried past it by hand; journalled as the host's own action
async function holdInWall(ids) {
  const w = md.w, wall = w.model.wall;
  if (!wall) return null;
  const at = new Map(w.atoms.map((a, i) => [a.id, i])), c = wall.center_bohr;
  let far = 0;
  for (const id of ids) { const i = at.get(id); far = Math.max(far, Math.hypot(w.x[3 * i] - c[0], w.x[3 * i + 1] - c[1], w.x[3 * i + 2] - c[2])); }
  if (far + 1 <= wall.radius_bohr) return null;
  const grow = { op: 'set', wall: { radius_bohr: far + 2.5 } };
  await core.intervene(w, grow, 'auto', { run: md.run, report: false });
  return grow;
}
// JSON for the answer: typed arrays as plain ones
const plain = (v) => JSON.parse(JSON.stringify(v, (k, x) => (ArrayBuffer.isView(x) ? Array.from(x) : x)));
const message = (err) => String(err?.message ?? err);
// what the page must take over after an agent changed the model or the spin
const worldOf = (w) => ({ model: w.model, charge: w.charge, unpaired: w.unpaired });

async function status() {
  const w = md.w, c = await core.observe(w, ['composition']);
  return {
    at: c.at, running: md.running, speed_fs_per_s: md.speed, composition: c.answer,
    charge: w.charge, unpaired: w.unpaired,
    atoms: w.atoms.map((a) => a.id), fragments: w.fragments.map((f) => ({ name: f.name, atoms: f.atoms })),
    model: w.model, events: md.run.events.length,
  };
}

async function observeAll(queries) {
  const one = async (q) => { try { return await core.observe(md.w, q); } catch (err) { return { error: message(err) }; } };
  const out = [];
  for (const q of queries) out.push(await one(q));
  return { answers: out };
}

// What an action did, shown as a movement: frames for the picture alone, from where the nuclei
// were (x0) to where they are, one resolved operation after another, each over `ms`. The world
// has changed already; these frames only let a person see how. Velocities do not move anything.
async function glide(x0, ops, ms) {
  const m = md, w = m.w, at = new Map(w.atoms.map((a, i) => [a.id, i]));
  const moves = ops.filter((op) => op.op === 'translate' || op.op === 'rotate' || (op.op === 'set_state' && op.position_bohr));
  if (!moves.length || !ms) return;
  const e = (await core.observe(w, ['energy'])).answer, t = (await core.observe(w, ['temperature'])).answer;
  const x = Float64Array.from(x0);
  for (const op of moves) {
    const base = x.slice(), idx = op.atoms.map((id) => at.get(id)), t0 = performance.now();
    for (;;) {
      const f = Math.min(1, (performance.now() - t0) / ms), k = 0.5 - 0.5 * Math.cos(Math.PI * f); // eased
      x.set(base);
      idx.forEach((i, n) => {
        const p = [x[3 * i], x[3 * i + 1], x[3 * i + 2]];
        const q = op.op === 'translate' ? p.map((v, c) => v + k * op.by_bohr[c])
          : op.op === 'rotate' ? rotate(p.map((v, c) => v - op.center_bohr[c]), op.axis, k * op.angle_rad).map((v, c) => v + op.center_bohr[c])
          : p.map((v, c) => v + k * (op.position_bohr[n][c] - v));
        for (let c = 0; c < 3; c++) x[3 * i + c] = q[c];
      });
      if (md !== m) return;
      toView({
        type: 'md-frame', session: m.session, seq: m.seq, running: false, time: w.time_fs, steps: w.step ?? 0,
        epot: e.potential_Eh, ekin: e.kinetic_Eh, etot: e.total_Eh, temperature: t, positions: x.slice(), rate: m.rate, glide: true,
      }, { ...request(w, { x: x.slice(), orbitals: true }), forces: false });
      if (f >= 1) break;
      await sleep(TICK);
    }
  }
}

// the actions one after another, each at the current boundary; the first that fails stops the
// rest. glide_ms: show each one as a movement first (only while the run stands)
async function interveneAll(actions, glide_ms = 0) {
  const results = [];
  let failed = false, scene = false;
  for (const a0 of actions) {
    try {
      const a = await completed(a0), x0 = md.w.x.slice(), before = md.w.atoms.map((x) => x.id).join(' ');
      const r = await core.intervene(md.w, a, AI, { run: md.run, report: true });
      const res = { at: r.at, resolved: r.resolved, report: r.report };
      if (md.w.atoms.map((x) => x.id).join(' ') !== before) {
        const added = r.resolved.filter((op) => op.op === 'add').flatMap((op) => op.atoms.map((x) => x.id));
        const grown = added.length ? await holdInWall(added) : null;
        if (grown) res.wall_grown_A = grown.wall.radius_bohr * A;
        md.scene = sceneOf(md.w);
        scene = true;
        if (!md.running) await frame();
      } else if (glide_ms && !md.running) await glide(x0, r.resolved, glide_ms);
      results.push(res);
    } catch (err) {
      results.push({ error: message(err), ...(err.candidates ? { candidates: err.candidates } : {}) });
      failed = true;
      break;
    }
  }
  const applied = results.filter((r) => !r.error).length;
  if (applied && !md.running) await frame();
  return { results, ...(failed ? { error: results[results.length - 1].error } : {}), applied, world: { ...worldOf(md.w), scene_changed: scene } };
}

// A molecule an agent builds (from SMILES, from PubChem) relaxed to the nearest minimum before
// it goes into the world, with a calculator of its own: the run is not touched.
async function relaxMolecule({ numbers, positions, charge, unpaired }) {
  const xtb = await newCalculator();
  let error = null, v = null;
  const walk = minimize((x) => {
    const r = xtb.compute({ numbers, positions: x, charge, etemp: 300, unpaired, forces: true });
    if (!r.ok) { error = r.error; return { e: Infinity }; }
    return { e: r.energy, g: r.forces.map((f) => -f) };
  }, Float64Array.from(positions), { gtol: RELAX_GTOL, maxIter: RELAX_STEPS, guess: (x) => modelGuess(numbers, x) });
  let since = performance.now();
  for (;;) {
    const step = walk.next();
    v = step.value;
    if (step.done) break;
    if (performance.now() - since > 50) { await sleep(0); since = performance.now(); } // lets the run and the page through
  }
  if (v.failed) return { error: `the molecule could not be relaxed: ${error}` };
  return { positions: Array.from(v.x), energy_Eh: v.e, converged: !!v.converged, steps: v.it };
}

// Where things the agent names for the camera are in the world (bohr): `at`, a point, with the
// groups of atoms whose centroids make it (to follow it while the run goes; none for a fixed
// position); `along` and `side`, directions; `from`, a point; `fit`, atoms. The camera itself
// is the page's: this only reads the world.
function locate({ at, along, side, from, fit }) {
  const c = ctxOf(md.w), out = {};
  if (at !== undefined) {
    const mid = typeof at === 'string' && at.match(/^mid (\S+) (\S+)$/);
    out.at = { point: point(c, at), groups: at?.position_A ? null : mid ? [resolve(c, mid[1]), resolve(c, mid[2])] : [resolve(c, at)] };
  }
  const dir = (a) => {
    if (Array.isArray(a) && a.length === 2) { const p = point(c, a[0]), q = point(c, a[1]); const d = q.map((v, k) => v - p[k]), n = Math.hypot(...d); if (n < 1e-9) throw new Error('the two points are the same'); return { dir: d.map((v) => v / n), twoSided: true }; }
    const x = axis(c, a);
    return { dir: x.dir, twoSided: !!x.twoSided };
  };
  if (along !== undefined) out.along = dir(along);
  if (side !== undefined) out.side = dir(side);
  if (from !== undefined) out.from = point(c, from);
  if (fit !== undefined) out.fit = resolve(c, fit);
  return out;
}

async function onApi(msg) {
  if (msg.do === 'relax_molecule') return relaxMolecule(msg);
  await initializing;
  if (!md || msg.session !== md.session) return { error: 'no run: the scene was changed or reset meanwhile' };
  switch (msg.do) {
    case 'status': return status();
    case 'observe': return observeAll(msg.queries);
    case 'intervene': return interveneAll(msg.actions, msg.glide_ms);
    case 'events': return { events: md.run.events.slice(msg.since ?? 0), next: md.run.events.length };
    case 'journal': return core.journal(md.run, md.w);
    case 'save_world': return core.save_world(md.w);
    case 'locate': try { return locate(msg); } catch (err) { return { error: message(err) }; }
    default: return { error: `unknown request "${msg.do}"` };
  }
}

let initializing = Promise.resolve();
async function onMd(msg) {
  if (msg.cmd === 'init') { md = null; initializing = mdInit(msg); return initializing; }
  await initializing; // commands sent right after 'init' wait for it
  if (!md || msg.session !== md.session) return;
  if (msg.seq !== undefined) md.seq = msg.seq; // the run, pause or step the next frames answer
  if (msg.cmd === 'run') {
    const s = msg.stop;
    md.stop = s ? { time_fs: s.for_fs !== undefined ? md.w.time_fs + s.for_fs : undefined, events: s.events } : null;
    md.running = true;
    mdLoop();
  } else if (msg.cmd === 'pause') { md.running = false; md.stop = null; await frame(); }
  else if (msg.cmd === 'step') {
    md.running = false; md.stop = null;
    let r = {};
    for (let k = 0; k < (msg.n ?? 1) && !r.error; k++) r = await stepOnce();
    if (r.error) fail(r.error, r.converged); else await frame();
  } else if (msg.cmd === 'stop') { md.running = false; md = null; }
  else if (msg.cmd === 'set') await set(msg);
  else if (msg.cmd === 'shift') await shift(msg);
  else if (msg.cmd === 'turn') await turn(msg);
  else if (msg.cmd === 'drop') await drop(msg);
}

// ---- geometry optimization: the nuclei go downhill to the nearest minimum
// The largest force left, Eh/bohr: a little looser than the library build (2e-5).
const RELAX_GTOL = 5e-5, RELAX_STEPS = 600;
let relaxing = null;
async function onRelax(msg) {
  if (msg.cmd !== 'start') { relaxing = null; return; }
  const job = relaxing = { session: msg.session };
  const xtb = await engine();
  let error = null;
  const walk = minimize((x) => {
    const r = xtb.compute({ numbers: msg.numbers, positions: x, charge: msg.charge, etemp: msg.etemp, unpaired: msg.unpaired, forces: true });
    if (!r.ok) { error = r.error; return { e: Infinity }; }
    return { e: r.energy, g: r.forces.map((f) => -f), r };
  }, msg.positions, { gtol: RELAX_GTOL, maxIter: RELAX_STEPS, guess: (x) => modelGuess(msg.numbers, x) });
  let sent = performance.now();
  for (;;) {
    const step = walk.next(), v = step.value, now = performance.now();
    if (step.done || now - sent > TICK) {
      postMessage({ type: 'relax-frame', session: job.session, done: step.done, converged: !!v.converged, error: v.failed ? error : undefined,
        positions: v.x, energy: v.e, gmax: v.gmax, steps: v.it, result: v.point.r });
      if (step.done) break;
      await sleep(0); // lets a 'stop' through
      if (relaxing !== job) return;
      sent = performance.now();
    }
  }
  if (relaxing === job) relaxing = null;
}

onmessage = (e) => {
  if (e.data.type === 'relax') onRelax(e.data).catch((err) => postMessage({ type: 'relax-frame', session: e.data.session, done: true, converged: false, error: String(err?.message ?? err) }));
  else if (e.data.type === 'md') onMd(e.data).catch((err) => toView({ type: 'md-frame', session: e.data.session, running: false, error: String(err?.message ?? err), converged: true }));
  else if (e.data.type === 'port') view = e.data.port;
  else if (e.data.type === 'api') {
    const { id } = e.data;
    onApi(e.data).then((r) => postMessage({ type: 'api', id, ...plain(r) }), (err) => postMessage({ type: 'api', id, error: message(err) }));
  }
  else { pending = e.data; drain(); }
};
