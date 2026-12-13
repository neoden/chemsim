// Runs a scene scenario in node and prints what each step answered.
//
//   node tools/scene.mjs scenario.json [--load snap.json] [--save snap.json]
//   (an example: tools/scenes/bh3-nh3.json)
//
// A scenario is a JSON array of steps (or { "steps": [...] }). A step is a command of the
// scene core ({ "op": "add", ... }, see app/src/core/scene.js) or { "observe": [queries] }.
import { readFileSync, writeFileSync } from 'node:fs';
import { createXtbEngine } from '../app/src/engine/xtb.js';
import { Scene } from '../app/src/core/scene.js';

const root = new URL('../', import.meta.url);
const wasm = readFileSync(new URL('app/engine/xtb_wasm.wasm', root));
const library = JSON.parse(readFileSync(new URL('app/src/library.json', root))).molecules;

// JSON with whatever fits on a line kept on one line
export function compact(v, pad = '') {
  const flat = JSON.stringify(v);
  if (flat === undefined || flat.length + pad.length <= 100 || v === null || typeof v !== 'object') return flat;
  const inner = pad + '  ';
  if (Array.isArray(v)) return '[\n' + v.map((x) => inner + compact(x, inner)).join(',\n') + '\n' + pad + ']';
  return '{\n' + Object.entries(v).map(([k, x]) => `${inner}${JSON.stringify(k)}: ${compact(x, inner)}`).join(',\n') + '\n' + pad + '}';
}

export async function openScene(opts = {}) {
  return Scene.create({ library, createEngine: () => createXtbEngine(wasm), ...opts });
}

// one step: a command or an observation; returns what it answered
export async function runStep(scene, s) {
  if (s.observe) return scene.observe(s.observe);
  return scene.apply(s, s.by ?? 'script');
}

if (process.argv[1]?.endsWith('scene.mjs')) {
  const args = process.argv.slice(2), opt = (k) => { const i = args.indexOf(k); return i >= 0 ? args.splice(i, 2)[1] : null; };
  const load = opt('--load'), save = opt('--save'), file = args[0];
  if (!file && !load) { console.error('usage: node tools/scene.mjs scenario.json [--load snap.json] [--save snap.json]'); process.exit(2); }
  const scene = await openScene();
  if (load) await scene.load(JSON.parse(readFileSync(load, 'utf8')));
  const doc = file ? JSON.parse(readFileSync(file, 'utf8')) : [];
  const steps = Array.isArray(doc) ? doc : doc.steps;
  for (const s of steps) {
    console.log('> ' + JSON.stringify(s));
    try {
      const t0 = performance.now(), r = await runStep(scene, s);
      console.log(compact(r));
      if (performance.now() - t0 > 1000) console.log(`  (${((performance.now() - t0) / 1000).toFixed(1)} s)`);
    } catch (e) {
      console.log('! ' + e.message);
    }
  }
  if (save) { writeFileSync(save, JSON.stringify(scene.save())); console.log(`saved to ${save}`); }
}
