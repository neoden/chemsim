// The scenario schema (docs/scenario.schema.json) against the documents the engine reads and
// writes: the example scenario, a saved world, a journal with live actions in it, and
// documents that must be refused. node tests/schema.test.mjs
//
// The validation is done by Python's jsonschema (draft 2020-12), the one tool for it at hand
// without a node dependency; without it the check is skipped.
import { readFileSync, writeFileSync, mkdirSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { openEngine } from '../tools/scene.mjs';

const root = new URL('../', import.meta.url);
const schemaPath = new URL('docs/scenario.schema.json', root).pathname;
const example = JSON.parse(readFileSync(new URL('tools/scenes/bh3-nh3.json', root)));
const engine = openEngine();

// documents the engine makes
const docs = [{ name: 'the example scenario (tools/scenes/bh3-nh3.json)', doc: example, valid: true }];
{
  const { world_state: w, run_state: run } = await engine.start(example);
  for await (const b of engine.iterate(w, run)) {
    if (b.at.time_fs === 20) await engine.intervene(w, { op: 'push', what: 'nh3', toward: 'bh3', energy_kcal_mol: 2 }, 'AI', { run });
    if (b.at.time_fs === 30) await engine.intervene(w, { op: 'orient', what: 'nh3', axis: 'nh3.lp', toward: 'B1', roll: { atom: 'H1', toward: 'H4' } }, 'user', { run });
    if (b.at.time_fs === 40) await engine.intervene(w, { op: 'set', thermostat: null, wall: { center_bohr: [0, 0, 0], radius_bohr: 12, k_Eh_per_bohr2: 0.1 } }, 'user', { run });
    if (b.at.time_fs === 45) await engine.intervene(w, { op: 'mark', name: 'looked' }, 'AI', { run });
    if (b.at.time_fs >= 50) break;
  }
  const saved = engine.save_world(w, { about: 'after 50 fs' });
  docs.push({ name: 'a saved world (save_world)', doc: saved, valid: true });
  docs.push({ name: 'the journal of a run with live actions (journal)', doc: engine.journal(run, w), valid: true });
  // a world-start scenario with a program, as a person or an AI writes one after a snapshot
  docs.push({ name: 'a saved world with a new program', valid: true, doc: { ...saved, program: {
    end: { any: [{ after_mark: 'bonded', plus_fs: 100 }, { fs: 1000 }] },
    steps: [
      { when: { all: [{ ask: ['bond', 'N1', 'B1'], is: true, hold_fs: 50 }, { not: { ask: ['temperature'], above: 900 } }] }, once: true, within_fs: 500, do: { op: 'mark', name: 'bonded' }, else: [{ op: 'mark', name: 'no bond' }, { op: 'set', thermostat: { temperature_K: 200 } }] },
      { when: { ask: ['interaction', 'nh3', 'bh3'], field: 'energy_kcal_mol', below: -5 }, do: { op: 'mark', name: 'deep' } },
    ] } } });
}

// documents that must be refused, each with one thing wrong
const broken = (name, change) => { const d = structuredClone(example); change(d); docs.push({ name, doc: d, valid: false }); };
broken('no format', (d) => { delete d.format; });
broken('a model field left out (no defaults)', (d) => { delete d.model.engine.electronic_temperature_K; });
broken('a thermostat with both seed and rng_state', (d) => { d.model.dynamics.thermostat.rng_state = 5; });
broken('an add without the charge of the world after it', (d) => { delete d.setup[0].world_charge; });
broken('an unknown action', (d) => { d.setup.push({ op: 'grab', atom: 'H1', toward: 'O1', rest_A: 1 }); });
broken('a mark in the setup', (d) => { d.setup.push({ op: 'mark', name: 'built' }); });
broken('a condition with both below and above', (d) => { d.program.steps[0].when = { ask: ['distance', 'B1', 'N1'], below: 2, above: 1 }; });
broken('an else without within_fs', (d) => { d.program.steps[0].else = { op: 'mark', name: 'no' }; });
broken('an unknown query', (d) => { d.program.steps[0].when.ask = ['vibes', 'N1']; });
broken('a world and a setup at once', (d) => { d.world = { time_fs: 0, charge: 0, unpaired: 0, atoms: [] }; });
broken('a seed parameter that is not a whole number', (d) => { d.parameters.seed_noise.value = 1.5; });
broken('a world atom in angstrom', (d) => { delete d.molecules; delete d.setup; d.world = { time_fs: 0, charge: 0, unpaired: 0, atoms: [{ id: 'H1', element: 'H', position_A: [0, 0, 0], velocity_au: [0, 0, 0] }] }; });

const out = new URL('tests/out/', root);
mkdirSync(out, { recursive: true });
const file = new URL('schema-docs.json', out).pathname;
writeFileSync(file, JSON.stringify(docs));
const py = `
import json, sys
from jsonschema import Draft202012Validator
schema = json.load(open(sys.argv[1]))
Draft202012Validator.check_schema(schema)
v = Draft202012Validator(schema)
for d in json.load(open(sys.argv[2])):
    errors = sorted(v.iter_errors(d["doc"]), key=lambda e: len(list(e.path)))
    ok = (not errors) == d["valid"]
    why = "" if not errors else " (" + errors[0].message[:100].replace("\\n", " ") + " at /" + "/".join(map(str, errors[0].path)) + ")"
    print(("  ok  " if ok else "WRONG ") + ("accepted: " if not errors else "refused: ") + d["name"] + (why if not d["valid"] or not ok else ""))
`;
const r = spawnSync('python3', ['-I', '-c', py, schemaPath, file], { encoding: 'utf8' });
if (r.error || /No module named 'jsonschema'/.test(r.stderr)) {
  console.log('skipped: needs python3 with jsonschema (pip install jsonschema)');
  process.exit(0);
}
if (r.status) { console.error(r.stderr); process.exit(1); }
process.stdout.write(r.stdout);
const wrong = r.stdout.split('\n').filter((l) => l.startsWith('WRONG')).length;
console.log(wrong ? `\n${wrong} of ${docs.length} wrong` : `\n${docs.length} checks passed`);
process.exitCode = wrong ? 1 : 0;
