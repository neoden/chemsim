// How long one dynamics step takes in the engine, wasm against native, as the molecule grows.
//   node engine/probe/md-step/run.mjs [--sizes=6,16,33,66,133] [--threads=1,4,8] [--parallel=8]
// A step is energy + gradient at the app's SCF accuracy (0.1) without orbitals; the median over
// 15 slightly displaced geometries (5 above 300 atoms) after a warm-up run. The molecules are
// zigzag alkanes C_n H_(2n+2) (alkane.mjs; n = 6 is engine/cases/hexane.xyz).
// Columns: wasm in node (the V8 of Chromium too), the same wasm built with SIMD, native axtb with
// AVX2 on 1, 4, 8 threads. --parallel=N then runs N single-thread copies of each side at once
// on the 200-atom molecule: the throughput of a batch of independent runs.
// Builds what it needs; everything goes to md-step/target/.
import { execFileSync, spawn } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { availableParallelism } from 'node:os';
import { alkane, toText } from './alkane.mjs';

const here = fileURLToPath(new URL('.', import.meta.url));
const crate = fileURLToPath(new URL('../../xtb-wasm/', import.meta.url));
const arg = (name, def) => (process.argv.find((a) => a.startsWith(`--${name}=`))?.split('=')[1] ?? def).split(',').map(Number);
const sizes = arg('sizes', '6,16,33,66,133'), threads = arg('threads', '1,4,8'), [parallel] = arg('parallel', '8');

const target = `${here}target`, cases = `${target}/cases`;
mkdirSync(cases, { recursive: true });
const build = (args, cwd, env = {}) => execFileSync('cargo', args, { cwd, stdio: ['ignore', 'ignore', 'inherit'], env: { ...process.env, ...env } });
console.error('building native md-step, wasm, wasm with SIMD ...');
build(['build', '--release'], here); // .cargo/config.toml here sets AVX2
build(['build', '--release', '--lib', '--target', 'wasm32-wasip1', '--target-dir', `${target}/wasm`], crate);
build(['build', '--release', '--lib', '--target', 'wasm32-wasip1', '--target-dir', `${target}/wasm-simd`], crate, { RUSTFLAGS: '-C target-feature=+simd128' });
const wasm = (dir) => `${target}/${dir}/wasm32-wasip1/release/xtb_wasm.wasm`;
const native = `${target}/release/md-step`;

const sides = [
  ['wasm', (mol, reps) => ['node', [`${here}wasm-step.mjs`, wasm('wasm'), mol, reps]]],
  ['wasm+SIMD', (mol, reps) => ['node', [`${here}wasm-step.mjs`, wasm('wasm-simd'), mol, reps]]],
  ...threads.map((t) => [`native ${t}t`, (mol, reps) => [native, [mol, t, reps]]]),
];
const run = ([cmd, args]) => new Promise((resolve, reject) => {
  const p = spawn(cmd, args.map(String));
  let out = '';
  p.stdout.on('data', (d) => (out += d));
  p.stderr.pipe(process.stderr);
  p.on('close', (code) => (code ? reject(new Error(`${cmd} exited with ${code}`)) : resolve(+out)));
});
const fmt = (v, w = 11) => (typeof v === 'number' ? v.toFixed(v < 100 ? 1 : 0) : v).toString().padStart(w);

console.log(`ms per step; ${availableParallelism()} logical CPUs`);
console.log(fmt('atoms', 6) + sides.map(([name]) => fmt(name)).join('') + fmt('best/wasm'));
for (const n of sizes) {
  const mol = alkane(n), file = `${cases}/c${n}.txt`, reps = mol.numbers.length > 300 ? 5 : 15;
  writeFileSync(file, toText(mol));
  const t = [];
  for (const [, cmd] of sides) t.push(await run(cmd(file, reps))); // one at a time: the machine otherwise idle
  const best = Math.min(...t.slice(2));
  console.log(fmt(String(mol.numbers.length), 6) + t.map((v) => fmt(v)).join('') + fmt(`x${(t[0] / best).toFixed(1)}`));
}

if (parallel > 1) {
  const file = `${cases}/c66.txt`;
  writeFileSync(file, toText(alkane(66)));
  console.log(`\n${parallel} single-thread runs at once, 200 atoms: ms per step of each, steps per second of all together`);
  for (const [name, cmd] of [sides[0], sides.find(([nm]) => nm === 'native 1t') ?? ['native 1t', (mol, reps) => [native, [mol, 1, reps]]]]) {
    const t = await Promise.all(Array.from({ length: parallel }, () => run(cmd(file, 15))));
    const mean = t.reduce((s, v) => s + v, 0) / t.length;
    console.log(`  ${name.padEnd(10)} ${mean.toFixed(0)} ms, ${(1000 * parallel / mean).toFixed(1)} steps/s`);
  }
}
