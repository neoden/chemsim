// `node wasm-step.mjs <wasm> <molecule> <reps>`: the wasm side of run.mjs, the same
// measurement as the native md-step (energy + gradient, accuracy 0.1, no orbitals).
import { readFileSync } from 'node:fs';
import { loadXtb } from '../../../app/src/engine/xtb-binding.js';

const [wasmPath, molPath, repsArg] = process.argv.slice(2), reps = +repsArg;
const xtb = await loadXtb(readFileSync(wasmPath));
const lines = readFileSync(molPath, 'utf8').trim().split('\n').map((l) => l.trim().split(/\s+/).map(Number));
const numbers = lines.map((v) => v[0]), pos = Float64Array.from(lines.flatMap((v) => v.slice(1)));
const engine = xtb.create(numbers, pos);
engine.setAccuracy(0.1);
engine.singlepoint(pos, true, false);
const times = [];
for (let step = 1; step <= reps; step++) {
  const p = pos.map((v, i) => v + 0.01 * Math.sin(1.7 * step + 2.3 * Math.floor(i / 3) + 0.9 * (i % 3)));
  const t = performance.now();
  if (engine.singlepoint(p, true, false).status !== 0) throw new Error('SCF failed');
  times.push(performance.now() - t);
}
times.sort((a, b) => a - b);
console.log(times[reps >> 1].toFixed(3));
