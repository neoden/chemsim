// Checks of the engine core (app/src/core), in node:  node tests/core.test.mjs
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createXtbEngine } from '../app/src/engine/xtb.js';
import { Dynamics } from '../app/src/md.js';
import { maxwell } from '../app/src/core/integrate.js';
import { massesOf } from '../app/src/core/world.js';
import { stream } from '../app/src/core/rng.js';
import { BOHR_ANGSTROM, NUMBERS } from '../app/src/units.js';
import { openEngine } from '../tools/scene.mjs';

const root = new URL('../', import.meta.url);
const wasm = readFileSync(new URL('app/engine/xtb_wasm.wasm', root));
const library = JSON.parse(readFileSync(new URL('app/src/library.json', root))).molecules;
const example = JSON.parse(readFileSync(new URL('tools/scenes/bh3-nh3.json', root)));
let checks = 0;
const ok = (cond, msg) => { assert.ok(cond, msg); checks++; console.log('  ok  ' + msg); };
const sameBits = (a, b) => a.length === b.length && Array.prototype.every.call(a, (v, k) => Object.is(v, b[k]));
const rejects = async (f, re) => { try { await f(); } catch (e) { return re.test(e.message) ? e : false; } return false; };
const engine = openEngine();
const r3 = (v) => Math.round(v * 1000) / 1000;

const MODEL = {
  engine: { method: 'GFN2-xTB', scf_accuracy: 0.1, electronic_temperature_K: 300, solvent: null },
  dynamics: { integrator: 'BAOAB', dt_fs: 0.5, thermostat: { type: 'langevin', temperature_K: 300, tau_fs: 100, remove_drift: true, seed: 1 } },
  wall: null,
  rng: { algorithm: 'mulberry32' },
};
const scenario = (over) => ({ format: 'chemsim-scenario/1', parameters: {}, model: structuredClone(MODEL), program: { steps: [] }, ...over });
async function runTo(w, run, fs, live = () => []) {
  for await (const b of engine.iterate(w, run)) {
    for (const [a, by] of live(b)) await engine.intervene(w, a, by, { run, report: false });
    if (b.done || b.at.time_fs >= fs) break;
  }
}

console.log('the integrator is md.js to the bit');
{
  const m = library.find((x) => x.key === 'bh3nh3'), numbers = m.elements.map((e) => NUMBERS[e]);
  const calc = await createXtbEngine(wasm);
  const md = new Dynamics({ numbers, positions: Float64Array.from(m.xyz, (v) => v / BOHR_ANGSTROM), seed: 7, wallRadius: 6,
    force: (x, o) => calc.compute({ numbers, positions: x, charge: 0, etemp: 300, unpaired: 0, forces: true, orbitals: o, accuracy: 0.1 }) });
  md.init(false); md.thermalize(300);
  // md.js draws the velocities and then the thermostat's kicks from one stream: the world
  // starts with those velocities and the stream where md.js left it
  const atoms = m.elements.map((el, i) => ({ id: `${el}${i + 1}`, element: el }));
  const r = stream(7), v = new Float64Array(3 * atoms.length);
  maxwell(v, massesOf({ atoms }), atoms.map((_, i) => i), 300, r);
  const model = structuredClone(MODEL);
  model.dynamics.thermostat = { ...model.dynamics.thermostat, rng_state: r.state };
  delete model.dynamics.thermostat.seed;
  model.wall = { center_bohr: [0, 0, 0], radius_bohr: 6, k_Eh_per_bohr2: 0.1 };
  const w = await engine.make_world(scenario({ model, world: { time_fs: 0, charge: 0, unpaired: 0,
    atoms: atoms.map((a, i) => ({ ...a, position_bohr: [0, 1, 2].map((k) => m.xyz[3 * i + k] / BOHR_ANGSTROM), velocity_au: [0, 1, 2].map((k) => v[3 * i + k]) })) } }));
  ok(sameBits(w.v, md.v), 'thermalize: the same velocities as md.js from the same seed');
  for (let s = 0; s < 300; s++) { md.step(false); await engine.step(w); }
  ok(sameBits(w.x, md.x) && sameBits(w.v, md.v), 'BH3NH3, wall and thermostat, 300 steps: positions and velocities equal to the bit');
}

console.log('the example scenario: building, names, selectors');
{
  const { world_state: w, warnings } = await engine.start(example);
  ok(!warnings.length, `the initial world has the energy the scenario records (${example.meta.check.world_energy_Eh_at_defaults} Eh)`);
  ok(w.atoms.map((a) => a.id).join(' ') === 'N1 H1 H2 H3 B1 H4 H5 H6', 'atom ids as the scenario gives them');
  const ask = async (q) => (await engine.observe(w, q)).answer;
  const d = await ask(['distance', 'B1', 'N1']), lp = await ask(['axis', 'nh3.lp', 'B1']), n = await ask(['axis', 'bh3.normal', 'N1']);
  ok(Math.abs(d - 3.2) < 1e-9 && lp < 1e-6 && n < 1e-6, `place and orient do what they say: B-N ${d} A, lone pair ${r3(lp)} deg and BH3 normal ${r3(n)} deg off`);
  const col = await ask(['collision', 'nh3', 'bh3']);
  ok(col.kinetic_kcal_mol < 1e-12, `push with energy 0 sets the relative motion of the centres to zero (${r3(col.kinetic_kcal_mol)} kcal/mol): it sets the motion, it does not add to it`);
  ok(JSON.stringify(await ask(['bonds', 'N1'])) === '[["N1","H1"],["N1","H2"],["N1","H3"]]', 'bonds of N1');
  ok(await ask(['composition']) === 'H3N + BH3', 'composition');
  const amb = await engine.observe(w, ['bond', 'H bonded to N1', 'B1']);
  ok(/ambiguous/.test(amb.error) && amb.candidates.join() === 'H1,H2,H3', `a query that needs one atom lists the candidates: ${amb.error}`);
  ok(/no lone pair|planar/.test((await engine.observe(w, ['axis', 'bh3.lp', 'N1'])).error), 'no lone pair direction for planar BH3');
  const q = await ask(['charges', 'nh3']);
  ok(q.N1 < 0 && q.H1 > 0, `Mulliken charges: N1 ${r3(q.N1)}, H1 ${r3(q.H1)}`);
}

console.log('parameters');
{
  ok(await rejects(() => engine.start(example, { distance: 5 }), /outside its range/), 'a value outside the range is refused');
  ok(await rejects(() => engine.start(example, { seed_noise: 1.5 }), /seed/), 'a seed is a whole number');
  ok(await rejects(() => engine.start(example, { nope: 1 }), /no parameter "nope"/), 'an unknown parameter is refused');
  const { world_state: w } = await engine.start(example, { distance: 2.8, energy: 5, impact: 0.5 });
  const d = (await engine.observe(w, ['distance', 'B1', 'N1'])).answer, col = (await engine.observe(w, ['collision', 'nh3', 'bh3'])).answer;
  ok(Math.abs(d - 2.8) < 1e-9 && Math.abs(col.kinetic_kcal_mol - 5) < 1e-9 && Math.abs(col.impact_A - 0.5) < 1e-9 && col.closing_speed_A_ps > 0,
    `distance 2.8 A, push 5 kcal/mol with impact 0.5 A: ${r3(col.kinetic_kcal_mol)} kcal/mol, impact ${r3(col.impact_A)} A, approaching`);
}

console.log('a run: the same scenario twice, the journal, save and load');
// a short program with a live intervention by the AI in the middle
const prog = { ...structuredClone(example), program: {
  end: { fs: 120 },
  steps: [
    { at_fs: 40, do: { op: 'set', thermostat: { temperature_K: 500 } } },
    { when: { ask: ['distance', 'B1', 'N1'], below: 3.0, hold_fs: 5 }, once: true, do: { op: 'mark', name: 'close' } },
  ] } };
const live = (b) => (b.at.time_fs === 60 ? [[{ op: 'push', what: 'nh3', toward: 'bh3', energy_kcal_mol: 3 }, 'AI']] : []);
const go = async () => { const { world_state: w, run_state: run } = await engine.start(prog); await runTo(w, run, Infinity, live); return { w, run }; };
{
  const a = await go(), b = await go();
  ok(sameBits(a.w.x, b.w.x) && sameBits(a.w.v, b.w.v) && JSON.stringify(a.run.journal) === JSON.stringify(b.run.journal) && JSON.stringify(a.run.events) === JSON.stringify(b.run.events),
    `two runs: equal positions, velocities, events and journal (marks ${JSON.stringify(a.run.marks)})`);
  const entries = a.run.journal.map((e) => `${e.at.time_fs}:${e.by}:${e.mark ?? e.do.op}`);
  ok(entries.includes('40:scenario:set') && entries.includes('60:AI:set_state'), `the journal has the program and the live action: ${entries.slice(-3).join(', ')}`);
  ok(a.run.journal.every((e) => !e.do || ['add', 'remove', 'translate', 'rotate', 'set_state', 'set'].includes(e.do.op)), 'the journal keeps only resolved actions');

  // frames with orbitals for drawing, taken between the steps, leave the run as it was
  {
    const { world_state: w, run_state: run } = await engine.start(prog);
    let frames = 0;
    for await (const b of engine.iterate(w, run)) {
      for (const [act, by] of live(b)) await engine.intervene(w, act, by, { run, report: false });
      if (b.at.step % 7 === 0) { const f = await engine.frame(w, { orbitals: true }); if (f.result?.coeff) frames++; }
      if (b.done) break;
    }
    ok(frames > 20 && sameBits(w.x, a.w.x) && sameBits(w.v, a.w.v), `${frames} frames with orbitals between the steps: the run is the same to the bit`);
  }

  // the journal replays the run to the bit, without asking the engine anything
  const j = JSON.parse(JSON.stringify(engine.journal(a.run, a.w)));
  const { world_state: w2, run_state: run2 } = await engine.start(j);
  await runTo(w2, run2, Infinity);
  ok(w2.time_fs === a.w.time_fs && sameBits(w2.x, a.w.x) && sameBits(w2.v, a.w.v), `the journal replays the run to the bit (${j.setup.length} building actions, ${j.program.steps.length} later ones)`);

  // save -> JSON -> load: the same world; going on matches within the SCF accuracy
  const snap = JSON.parse(JSON.stringify(engine.save_world(a.w)));
  const w3 = await engine.load_world(snap);
  ok(sameBits(w3.x, a.w.x) && sameBits(w3.v, a.w.v) && w3.model.dynamics.thermostat.rng_state === a.w.model.dynamics.thermostat.rng_state, 'save_world -> JSON -> load_world gives back positions, velocities and the thermostat stream');
  for (let s = 0; s < 100; s++) { await engine.step(a.w); await engine.step(w3); }
  let dmax = 0;
  for (let k = 0; k < w3.x.length; k++) dmax = Math.max(dmax, Math.abs(w3.x[k] - a.w.x[k]) * BOHR_ANGSTROM);
  ok(dmax < 1e-4, `after load, 50 fs more: within ${dmax.toExponential(1)} A of the run without the break (the SCF guess is not part of the world)`);
}

console.log('actions');
{
  const { world_state: w, run_state: run } = await engine.start(example);
  const x0 = w.x.slice();
  const e = await rejects(() => engine.intervene(w, { op: 'orient', what: 'nh3', axis: { from: 'N1', to: 'H1' }, toward: 'B1', roll: { atom: 'H bonded to N1', toward: 'B1' } }, 'AI', { run }), /ambiguous/);
  ok(e && e.candidates?.join() === 'H1,H2,H3' && sameBits(w.x, x0) && run.journal.length === example.setup.length - 1,
    'a failed action halfway (orient turned, then roll found three atoms) leaves the world and the journal as they were');
  const r = await engine.intervene(w, { op: 'orient', what: 'nh3', axis: { from: 'N1', to: 'H1' }, toward: 'B1' }, 'AI', { run });
  const hAng = (await engine.observe(w, ['angle', 'H1', 'N1', 'B1'])).answer, nh = (await engine.observe(w, ['distance', 'N1', 'H1'])).answer;
  ok(hAng < 1e-6 && Math.abs(nh - 1.016) < 0.01 && r.report.contacts[0].atoms.join() === 'H1,B1' && r.resolved[0].op === 'rotate',
    `orient by { from, to }: H1 points at boron, N-H intact; resolved to a rotation; report: contact H1-B1 ${r3(r.report.contacts[0].distance_A)} A, interaction ${r3(r.report.interaction.energy_kcal_mol)} kcal/mol`);
  const t1 = await engine.intervene(w, { op: 'thermalize', temperature_K: 300, seed: 3 }, 'user'), v1 = w.v.slice();
  await engine.intervene(w, { op: 'thermalize', temperature_K: 300, seed: 3 }, 'user');
  ok(sameBits(v1, w.v) && Math.abs(t1.report.temperature_K - 300) < 1e-9, 'thermalize: the same seed gives the same velocities, exactly at the temperature');
  ok(await rejects(() => engine.intervene(w, { op: 'add', molecule: 'nh3', as: 'more', ids: ['N1', 'H7', 'H8', 'H9'], center_A: [0, 6, 0], world_charge: 0, world_unpaired: 0 }), /in use/), 'an id in use is refused');
  ok(await rejects(() => engine.intervene(w, { op: 'add', molecule: 'nh3', as: 'more', ids: ['N2', 'H7', 'H8', 'H9'], center_A: [0, 6, 0], world_charge: 0, world_unpaired: 1 }), /cannot have 1 unpaired/), 'the world\'s spin must fit its electrons');
  await engine.intervene(w, { op: 'add', molecule: 'nh3', as: 'more', ids: ['N2', 'H7', 'H8', 'H9'], center_A: [0, 6, 0], world_charge: 0, world_unpaired: 0 });
  const part = (await engine.observe(w, ['part', 'more'])).answer;
  await engine.intervene(w, { op: 'remove', what: 'more', world_charge: 0, world_unpaired: 0 });
  ok(part.charge === 0 && w.atoms.length === 8, 'add and remove, the world\'s charge and spin given explicitly; the query "part" hints at them');
  ok(await rejects(() => engine.intervene(w, { op: 'add', molecule: 'nh3', as: 'again', ids: ['N2', 'H7', 'H8', 'H9'], center_A: [0, 6, 0], world_charge: 0, world_unpaired: 0 }), /not reused/), 'removed ids are not reused');
  ok((await engine.observe(w, ['distance', 'N2', 'N1'])).error === 'atom N2 has been removed', 'a removed atom is named as removed');
}

console.log('shake: thermal inner geometry, the same arrangement');
{
  const { world_state: w } = await engine.start(example, { shake: 200 });
  const { world_state: w0 } = await engine.start(example);
  const ask = async (s, q) => (await engine.observe(s, q)).answer;
  const lp = await ask(w, ['axis', 'nh3.lp', 'B1']), d = await ask(w, ['distance', 'B1', 'N1']), nh = [await ask(w0, ['distance', 'N1', 'H1']), await ask(w, ['distance', 'N1', 'H1'])];
  ok(Math.abs(d - 3.2) < 1e-9 && lp < 1e-6 && nh[0] !== nh[1], `after 200 fs of shaking: B-N still ${r3(d)} A along the lone pair, N-H ${r3(nh[0])} -> ${r3(nh[1])} A`);
  const { world_state: w1 } = await engine.start(example, { shake: 200 });
  ok(sameBits(w.x, w1.x), 'shaking twice with the same seed gives the same geometry');
}

console.log('the program');
{
  const s = { ...structuredClone(example), program: {
    end: { any: [{ after_mark: 'late', plus_fs: 10 }, { fs: 500 }] },
    steps: [
      { when: { ask: ['distance', 'B1', 'N1'], below: 1.0 }, once: true, within_fs: 20, do: { op: 'mark', name: 'impossible' }, else: { op: 'mark', name: 'late' } },
      { after_mark: 'late', plus_fs: 5, do: { op: 'set', thermostat: null } },
    ] } };
  const { world_state: w, run_state: run } = await engine.start(s);
  const seen = [];
  for await (const b of engine.iterate(w, run)) { if (b.triggered.length || b.applied.length) seen.push(`${b.at.time_fs}: ${b.applied.map((e) => e.mark ?? e.do.op).join()}`); if (b.done) break; }
  ok(seen.join('; ') === '20: late; 25: set' && w.time_fs === 30 && w.model.dynamics.thermostat === null,
    `within_fs + else, after_mark + plus_fs, the end after a mark: ${seen.join('; ')}; ended at ${w.time_fs} fs`);
  ok(await rejects(() => engine.start({ ...s, program: { steps: [], end: { after_mark: 'x', plus_fs: 1 } } }), /limit in time/), 'an end without a limit in time is refused');
}

console.log(`\n${checks} checks passed`);
