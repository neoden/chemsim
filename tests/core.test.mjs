// Checks of the scene core (app/src/core), in node:  node tests/core.test.mjs
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createXtbEngine } from '../app/src/engine/xtb.js';
import { Dynamics } from '../app/src/md.js';
import { emptyWorld, addAtoms, pairUp } from '../app/src/core/world.js';
import { evaluate, step, thermalize } from '../app/src/core/integrate.js';
import { BOHR_ANGSTROM, NUMBERS } from '../app/src/units.js';
import { openScene } from '../tools/scene.mjs';

const root = new URL('../', import.meta.url);
const wasm = readFileSync(new URL('app/engine/xtb_wasm.wasm', root));
const library = JSON.parse(readFileSync(new URL('app/src/library.json', root))).molecules;
let checks = 0;
const ok = (cond, msg) => { assert.ok(cond, msg); checks++; console.log('  ok  ' + msg); };
const sameBits = (a, b) => a.length === b.length && a.every((v, k) => Object.is(v, b[k]));
const throws = async (f, re) => { try { await f(); } catch (e) { return re.test(e.message); } return false; };

console.log('the integrator is md.js to the bit');
{
  const m = library.find((x) => x.key === 'bh3nh3'), numbers = m.elements.map((e) => NUMBERS[e]);
  const e1 = await createXtbEngine(wasm), e2 = await createXtbEngine(wasm);
  const md = new Dynamics({ numbers, positions: Float64Array.from(m.xyz, (v) => v / BOHR_ANGSTROM), seed: 7, wallRadius: 6,
    force: (x, o) => e1.compute({ numbers, positions: x, charge: 0, etemp: 300, unpaired: 0, forces: true, orbitals: o, accuracy: 0.1 }) });
  md.init(false); md.thermalize(300);
  const w = emptyWorld(7);
  addAtoms(w, m);
  w.params.wall.radius = 6;
  await evaluate(w, e2, 0.1); thermalize(w, 300);
  for (let s = 0; s < 300; s++) { md.step(false); await step(w, e2, 0.1); }
  ok(sameBits(w.x, md.x) && sameBits(w.v, md.v), 'BH3NH3, wall and thermostat, 300 steps: positions and velocities equal to the bit');
}

console.log('unpaired electrons of several fragments');
ok(pairUp([1, 1]) === 0 && pairUp([2, 1]) === 1 && pairUp([2]) === 2 && pairUp([1, 1, 1]) === 1 && pairUp([]) === 0, 'opposite spins wherever that lowers the count');

// BH3 + NH3: the lone pair at boron, 3 A apart
const setup = [
  { op: 'add', mol: 'nh3' }, { op: 'add', mol: 'bh3' },
  { op: 'orient', axis: 'nh3.lp', toward: 'B1' },
  { op: 'place', what: 'bh3', anchor: 'B1', at: { from: 'N1', along: 'nh3.lp', distance: 3.0 } },
  { op: 'thermalize' },
];

console.log('names, selectors, placing');
const scene = await openScene();
for (const c of setup) await scene.apply(c);
{
  const ids = scene.world.atoms.map((a) => a.id).join(' ');
  ok(ids === 'N1 H1 H2 H3 B1 H4 H5 H6', `atom ids are element + running number: ${ids}`);
  const [d, lp] = (await scene.observe([['distance', 'B1', 'N1'], ['axis', 'nh3.lp', 'B1']])).map((r) => r.a);
  ok(Math.abs(d - 3) < 1e-3 && lp.angle_deg < 0.1, `place and orient do what they say: B-N ${d} A, lone pair ${lp.angle_deg} deg off boron`);
  const c = scene.ctx();
  const { resolve } = await import('../app/src/core/select.js');
  const q = (s) => scene.ids(resolve(c, s)).join(' ');
  ok(q('H bonded to N1') === 'H1 H2 H3', 'H bonded to N1');
  ok(q('nearest H to B1') === 'H4', `nearest H to B1: ${q('nearest H to B1')} (its own hydrogens count)`);
  ok(q('nearest H to bh3') === 'H1', `nearest H to the borane, outside it: ${q('nearest H to bh3')}`);
  ok(q('N from nh3') === 'N1' && q('from bh3') === 'B1 H4 H5 H6', 'atoms by origin');
  ok(await throws(() => scene.apply({ op: 'orient', axis: { from: 'N1', to: 'H bonded to N1' }, toward: 'B1', roll: { atom: 'H bonded to N1', toward: 'B1' } }), /ambiguous: H1, H2, H3/), 'a command that needs one atom says which ones matched');
  const t = await scene.apply({ op: 'orient', axis: { from: 'N1', to: 'H1' }, toward: 'B1' });
  const [hAng, hn] = (await scene.observe([['angle', 'H1', 'N1', 'B1'], ['distance', 'N1', 'H1']])).map((r) => r.a);
  ok(hAng < 0.1 && Math.abs(hn - 1.016) < 0.01 && t.contacts[0].atoms === 'H1…B1', `orient by { from, to } turns the whole molecule: H1 now points at boron (${hAng} deg), N-H intact; the report shows the contact ${t.contacts[0].atoms} ${t.contacts[0].distance} A and the interaction ${t.interaction.energy_kcal} kcal/mol`);
  ok(await throws(() => scene.observe([['axis', 'bh3.lp', 'N1']]).then((r) => { if (r[0].error) throw new Error(r[0].error); }), /planar/), 'no lone pair direction for planar BH3');
}

console.log('the same scenario twice gives the same run, to the bit');
{
  const run = async () => {
    const s = await openScene();
    for (const c of setup) await s.apply(c);
    const r = await s.apply({ op: 'run', fs: 150 });
    return { s, r };
  };
  const a = await run(), b = await run();
  ok(sameBits(a.s.world.x, b.s.world.x) && sameBits(a.s.world.v, b.s.world.v) && JSON.stringify(a.r) === JSON.stringify(b.r), `150 fs from fresh scenes: equal positions, velocities and events (${a.r.events.join('; ') || 'no events'})`);

  // save, load into a fresh scene, go on: the same as going on without the break?
  const snap = a.s.save(), c = await openScene();
  await c.load(JSON.parse(JSON.stringify(snap)));
  ok(JSON.stringify(c.save()) === JSON.stringify(snap), 'save -> JSON -> load gives back the same state');
  await a.s.apply({ op: 'run', fs: 50 }); await c.apply({ op: 'run', fs: 50 });
  let dmax = 0;
  for (let k = 0; k < c.world.x.length; k++) dmax = Math.max(dmax, Math.abs(c.world.x[k] - a.s.world.x[k]) * BOHR_ANGSTROM);
  // The engine starts each SCF from the electrons of the previous step: a fresh engine after
  // load starts from scratch, and the converged forces differ within the SCF tolerance.
  ok(dmax < 1e-4, `after load, 50 fs more: positions within ${dmax.toExponential(1)} A of the run without the break (${sameBits(c.world.x, a.s.world.x) ? 'to the bit' : 'not to the bit: the SCF starting guess is not part of the state'})`);
}

console.log('push and fork');
{
  const s = await openScene();
  for (const c of setup.slice(0, 2)) await s.apply(c);
  await s.apply({ op: 'thermalize' });
  const p = await s.apply({ op: 'push', what: 'nh3', toward: 'bh3', energy: 5, impact: 0.5 });
  const col = (await s.observe([['collision', 'nh3', 'bh3']]))[0].a;
  ok(Math.abs(p.collision.kinetic_kcal - 5) < 0.01 && Math.abs(col.impact_parameter_A - 0.5) < 0.01 && col.closing_speed_A_per_ps > 0, `push: ${col.kinetic_kcal} kcal/mol of relative motion, impact parameter ${col.impact_parameter_A} A, approaching`);
  const before = JSON.stringify(s.save());
  const f1 = await s.apply({ op: 'fork', seeds: 3, steps: [{ op: 'run', fs: 400, until: { bond: ['B1', 'N1'] } }] });
  const f2 = await s.apply({ op: 'fork', seeds: 3, steps: [{ op: 'run', fs: 400, until: { bond: ['B1', 'N1'] } }] });
  ok(JSON.stringify(f1) === JSON.stringify(f2), `fork is repeatable: ${f1.reached} reached the bond, at ${f1.times_fs.join(', ') || '-'} fs`);
  ok(JSON.stringify(s.save()) === before, 'fork leaves the shared scene as it was');
}

console.log('fork: what varies, the interval, the criterion');
{
  const s = await openScene();
  for (const c of setup.slice(0, 4)) await s.apply(c);
  await s.apply({ op: 'place', what: 'bh3', anchor: 'B1', at: { from: 'N1', along: 'nh3.lp', distance: 3.2 } });
  await s.apply({ op: 'thermalize' });
  const run = { op: 'run', fs: 600, until: { bond: ['B1', 'N1'] }, hold: 50 };
  const v = await s.apply({ op: 'fork', seeds: 8, steps: [run] });
  const n = await s.apply({ op: 'fork', seeds: 8, vary: 'noise', steps: [run] });
  ok(v.ci95[0] <= v.share && v.share <= v.ci95[1] && /thermal velocities/.test(v.varied) && /holding 50 fs/.test(v.criterion),
    `vary velocities: ${v.reached}, 95 % interval ${v.ci95.join('–')}; varied: ${v.varied}; criterion: ${v.criterion}`);
  ok(/same velocities/.test(n.notes.join(' ')), `vary noise warns: "${n.notes[0]}" (${n.reached})`);

  // shaking the molecules keeps where they are and how they face, changes their inner state
  const c = await openScene();
  await c.load(s.save());
  const before = await c.observe([['collision', 'nh3', 'bh3'], ['axis', 'nh3.lp', 'B1'], ['distance', 'N1', 'H1']]);
  await c.shakeMolecules(300);
  const after = await c.observe([['collision', 'nh3', 'bh3'], ['axis', 'nh3.lp', 'B1'], ['distance', 'N1', 'H1']]);
  ok(after[0].a.distance_A === before[0].a.distance_A && after[1].a.angle_deg < 15 && after[2].a !== before[2].a,
    `after shaking: centres of mass still ${after[0].a.distance_A} A apart, lone pair ${after[1].a.angle_deg} deg off boron, N-H ${before[2].a} -> ${after[2].a} A`);
  const f = await s.apply({ op: 'fork', seeds: 4, vary: 'configuration', equilibrate: 200, steps: [run] });
  ok(/inner geometry/.test(f.varied), `vary configuration: ${f.reached}, ${f.varied}`);
}

console.log(`\n${checks} checks passed`);
