// Runs a scenario (format chemsim-scenario/1) in node and prints what happened: events,
// triggered conditions, the actions applied, and answers to queries at the end.
//
//   node tools/scene.mjs scenario.json [name=value ...] [--ask '["distance","B1","N1"]' ...]
//                        [--study name] [--save-world out.json] [--journal out.json] [--quiet]
//
// name=value sets a parameter; --study runs a study of the scenario instead of one run.
// An example: tools/scenes/bh3-nh3.json
import { readFileSync, writeFileSync } from 'node:fs';
import { createXtbEngine } from '../app/src/engine/xtb.js';
import { createEngine } from '../app/src/core/engine.js';

const root = new URL('../', import.meta.url);
const wasm = readFileSync(new URL('app/engine/xtb_wasm.wasm', root));

export const openEngine = () => createEngine({ calculator: () => createXtbEngine(wasm) });

// numbers rounded for reading; ids and keys as they are
export function readable(v, digits = 4) {
  if (typeof v === 'number') return Number.isInteger(v) ? v : +v.toPrecision(digits);
  if (Array.isArray(v) || ArrayBuffer.isView(v)) return Array.from(v, (x) => readable(x, digits));
  if (v && typeof v === 'object') return Object.fromEntries(Object.entries(v).filter(([, x]) => x !== undefined).map(([k, x]) => [k, readable(x, digits)]));
  return v;
}

// JSON with whatever fits on a line kept on one line
export function compact(v, pad = '') {
  const flat = JSON.stringify(v);
  if (flat === undefined || flat.length + pad.length <= 110 || v === null || typeof v !== 'object') return flat;
  const inner = pad + '  ';
  if (Array.isArray(v)) return '[\n' + v.map((x) => inner + compact(x, inner)).join(',\n') + '\n' + pad + ']';
  return '{\n' + Object.entries(v).map(([k, x]) => `${inner}${JSON.stringify(k)}: ${compact(x, inner)}`).join(',\n') + '\n' + pad + '}';
}

const t = (a) => `${readable(a.time_fs, 6)} fs`;
const short = (op) => {
  const o = { ...op };
  for (const k of ['position_bohr', 'velocity_au']) if (o[k]) o[k] = `[${o[k].length} vectors]`;
  if (o.atoms && o.op === 'add') o.atoms = o.atoms.map((a) => a.id);
  return JSON.stringify(readable(o));
};
export const describe = (e) => e.type === 'composition' ? `composition ${e.from} -> ${e.to}`
  : e.type === 'engine-failed' ? `engine failed: ${e.error}` : `${e.type} ${e.atoms.join('-')}`;

// runs to the end of the program; prints as it goes unless quiet
export async function runScenario(engine, scenario, params = {}, { quiet = false, stop = null } = {}) {
  const { world_state: w, run_state: run, warnings } = await engine.start(scenario, params);
  for (const m of warnings) console.log(`! ${m}`);
  if (!run.program.end && !stop) throw new Error('the program has no end: give one in the scenario');
  for await (const b of engine.iterate(w, run)) {
    if (!quiet) {
      for (const e of b.events) console.log(`${t(b.at)}  ${describe(e)}`);
      for (const g of b.triggered) console.log(`${t(b.at)}  condition ${g.condition} ${g.else ? 'did not happen in time: else' : `triggered${g.began_at ? `, holding since ${t(g.began_at)}` : ''}`}`);
      for (const e of b.applied) console.log(`${t(b.at)}  ${e.mark !== undefined ? `mark ${e.mark}` : short(e.do)}`);
      for (const m of b.errors ?? []) console.log(`${t(b.at)}  ! ${m}`);
    }
    if (b.done || stop?.(b)) break;
  }
  return { w, run };
}

// 95 % interval of a share k/n (Wilson score)
export function wilson(k, n, z = 1.96) {
  if (!n) return [0, 1];
  const p = k / n, d = 1 + z * z / n, c = (p + z * z / (2 * n)) / d, h = z * Math.sqrt(p * (1 - p) / n + z * z / (4 * n * n)) / d;
  return [Math.max(0, c - h), Math.min(1, c + h)];
}

// the points of a study: a list of parameter sets
export function studyPoints(scenario, study) {
  const decl = scenario.parameters ?? {}, dims = [], together = [];
  for (const [name, how] of Object.entries(study.vary ?? {})) {
    const p = decl[name];
    if (!p) throw new Error(`study "${study.name}": no parameter "${name}"`);
    if (how.replicas === 'together') { together.push(name); continue; }
    if (p.kind === 'seed') {
      if (!Number.isInteger(how.replicas) || how.replicas < 1) throw new Error(`study "${study.name}": seed ${name} is varied by replicas`);
      dims.push({ name, values: Array.from({ length: how.replicas }, (_, k) => k + 1), seed: true });
    } else if (how.grid !== undefined) {
      if (!p.range) throw new Error(`study "${study.name}": ${name} has no range for a grid`);
      const [lo, hi] = p.range, n = how.grid;
      dims.push({ name, values: Array.from({ length: n }, (_, k) => (n === 1 ? (lo + hi) / 2 : lo + (hi - lo) * k / (n - 1))) });
    } else if (Array.isArray(how.values)) dims.push({ name, values: how.values });
    else throw new Error(`study "${study.name}": ${name}: grid, values or replicas`);
  }
  const reps = dims.filter((d) => d.seed);
  if (together.length && reps.length !== 1) throw new Error(`study "${study.name}": replicas "together" pairs with exactly one other seed varied by replicas`);
  let points = [{}];
  for (const d of dims) points = points.flatMap((p) => d.values.map((v) => ({ ...p, [d.name]: v })));
  for (const name of together) for (const p of points) p[name] = p[reps[0].name];
  return { points, dims, together };
}

export async function runStudy(engine, scenario, study, { log = console.log } = {}) {
  const { points, dims, together } = studyPoints(scenario, study);
  const m = study.measure ?? {};
  if (!m.reached_mark || typeof m.within_fs !== 'number') throw new Error(`study "${study.name}": measure is { reached_mark, within_fs }`);
  const groups = new Map(), key = (p) => JSON.stringify(Object.fromEntries(dims.filter((d) => !d.seed).map((d) => [d.name, p[d.name]])));
  for (const p of points) {
    // no need to go on once the answer is known
    const stop = (b) => b.run_state.marks[m.reached_mark] || b.at.time_fs - b.run_state.start.time_fs > m.within_fs;
    const { run } = await runScenario(engine, scenario, p, { quiet: true, stop });
    const mk = run.marks[m.reached_mark], hit = !!mk && mk.time_fs - run.start.time_fs <= m.within_fs + 1e-6;
    const g = groups.get(key(p)) ?? { at: JSON.parse(key(p)), runs: [] };
    g.runs.push({ seeds: Object.fromEntries(Object.entries(p).filter(([k]) => scenario.parameters[k].kind === 'seed')), reached_fs: hit ? mk.time_fs : null, ...(run.failed ? { failed: run.failed } : {}) });
    groups.set(key(p), g);
    log(`  ${JSON.stringify(readable(p))}: ${hit ? `reached at ${readable(mk.time_fs)} fs` : 'not reached'}${run.failed ? ` (failed: ${run.failed})` : ''}`);
  }
  return {
    study: study.name,
    varied: Object.fromEntries([...dims.map((d) => [d.name, d.seed ? `replicas ${d.values[0]}..${d.values[d.values.length - 1]}` : d.values]), ...together.map((n) => [n, 'together with the other seed'])]),
    criterion: `mark "${m.reached_mark}" within ${m.within_fs} fs of the start`,
    results: [...groups.values()].map((g) => {
      const hit = g.runs.filter((r) => r.reached_fs !== null), [lo, hi] = wilson(hit.length, g.runs.length);
      return { at: g.at, reached: `${hit.length}/${g.runs.length}`, share: hit.length / g.runs.length, ci95: [lo, hi], times_fs: hit.map((r) => r.reached_fs) };
    }),
  };
}

if (process.argv[1]?.endsWith('scene.mjs')) {
  const args = process.argv.slice(2), take = (k) => { const out = []; let i; while ((i = args.indexOf(k)) >= 0) out.push(args.splice(i, 2)[1]); return out; };
  const asks = take('--ask').map((s) => JSON.parse(s)), [study] = take('--study'), [saveTo] = take('--save-world'), [journalTo] = take('--journal');
  const quiet = args.includes('--quiet') && args.splice(args.indexOf('--quiet'), 1);
  const file = args.find((a) => !a.includes('='));
  if (!file) { console.error('usage: node tools/scene.mjs scenario.json [name=value ...] [--ask query] [--study name] [--save-world f] [--journal f] [--quiet]'); process.exit(2); }
  const params = Object.fromEntries(args.filter((a) => a.includes('=')).map((a) => { const [k, v] = a.split('='); return [k, Number(v)]; }));
  const scenario = JSON.parse(readFileSync(file, 'utf8')), engine = openEngine(), t0 = performance.now();
  if (study) {
    const s = scenario.studies?.find((x) => x.name === study);
    if (!s) { console.error(`no study "${study}"; the scenario has: ${(scenario.studies ?? []).map((x) => x.name).join(', ')}`); process.exit(2); }
    console.log(compact(readable(await runStudy(engine, { ...scenario, parameters: Object.fromEntries(Object.entries(scenario.parameters).map(([k, p]) => [k, k in params ? { ...p, value: params[k] } : p])) }, s), 3)));
  } else {
    const { w, run } = await runScenario(engine, scenario, params, { quiet });
    console.log(`end at ${t(w)}${run.failed ? `, failed: ${run.failed}` : ''}; marks: ${JSON.stringify(readable(run.marks))}`);
    for (const q of [['composition'], ['temperature'], ...asks]) console.log(`${JSON.stringify(q)} -> ${compact(readable((({ at, ...r }) => r)(await engine.observe(w, q))))}`);
    if (saveTo) { writeFileSync(saveTo, JSON.stringify(engine.save_world(w, { about: `saved at ${w.time_fs} fs` }))); console.log(`world saved to ${saveTo}`); }
    if (journalTo) { writeFileSync(journalTo, JSON.stringify(engine.journal(run, w))); console.log(`journal saved to ${journalTo}`); }
  }
  console.log(`(${((performance.now() - t0) / 1000).toFixed(1)} s)`);
}
