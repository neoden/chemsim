// The engine: the host of one world. Functions over two states (ideas/02-format/05-engine-api.md):
//   world_state  the model, the world and the engine's own data (forces, bond memory, calculators)
//   run_state    the program of the scenario, how far it has got, the events and the journal
//
//   const engine = createEngine({ calculator: () => createXtbEngine(wasm) });
//   const { world_state, run_state } = await engine.start(scenario, { distance: 3.0 });
//   for await (const b of engine.iterate(world_state, run_state)) { ...; if (b.done) break; }
//
// Everything happens at the boundary between steps; a step is indivisible. The state is
// linear, not immutable: the calculator keeps its SCF guess from step to step, so each state
// is used once, and a fork goes through save_world -> load_world with fresh calculators.
//
// The pace (pause, speed, the queue of live interventions) is the loop outside, not here.
import { FORMAT, checkModel, emptyWorld, worldFrom, worldSection, at, numbersOf, massesOf } from './world.js';
import { ScenarioError, parameterValues, substitute } from './params.js';
import { evaluate, request, step as integrate } from './integrate.js';
import { bondGraph, bondsOf, bondEvents, piecesOf, composition } from './bonds.js';
import { act, ActionError } from './actions.js';
import { query } from './queries.js';

export { ScenarioError, ActionError };

const EPS = 1e-6; // fs: times in the program are met at the first boundary not earlier than them
const num = (v) => typeof v === 'number' && Number.isFinite(v);

// ---- the program: checked once, at the start

function checkCondition(c, where) {
  const bad = (m) => { throw new ScenarioError(`${where}: ${m}`); };
  if (!c || typeof c !== 'object') bad('a condition is an object');
  if ('all' in c || 'any' in c) {
    const list = c.all ?? c.any;
    if (!Array.isArray(list) || !list.length) bad('"all" and "any" take a list of conditions');
    list.forEach((x, k) => checkCondition(x, `${where}.${'all' in c ? 'all' : 'any'}[${k}]`));
    return;
  }
  if ('not' in c) return checkCondition(c.not, `${where}.not`);
  if (!Array.isArray(c.ask) || typeof c.ask[0] !== 'string') bad('a condition asks a query: { ask: [kind, ...], is | below | above }');
  if (['is', 'below', 'above'].filter((k) => k in c).length !== 1) bad('a condition has exactly one of is, below, above');
  if (('below' in c && !num(c.below)) || ('above' in c && !num(c.above))) bad('below and above take a number');
  if ('hold_fs' in c && !(num(c.hold_fs) && c.hold_fs >= 0)) bad('hold_fs is a number >= 0');
}

function hasTimeLimit(e) {
  return 'fs' in e || (Array.isArray(e.any) && e.any.some(hasTimeLimit));
}

function checkEnd(e, where = 'program.end') {
  const bad = (m) => { throw new ScenarioError(`${where}: ${m}`); };
  if ('any' in e) { if (!Array.isArray(e.any) || !e.any.length) bad('"any" takes a list'); e.any.forEach((x, k) => checkEnd(x, `${where}.any[${k}]`)); return; }
  if ('fs' in e) { if (!num(e.fs)) bad('fs is a number'); return; }
  if ('after_mark' in e) { if (typeof e.after_mark !== 'string' || !num(e.plus_fs)) bad('after_mark takes a mark name and plus_fs'); return; }
  bad('the end is { fs }, { after_mark, plus_fs } or { any: [...] }');
}

function checkProgram(p) {
  if (p === undefined) return { steps: [] };
  if (!p || typeof p !== 'object' || !Array.isArray(p.steps ?? [])) throw new ScenarioError('program is { steps: [...], end? }');
  const steps = p.steps ?? [];
  steps.forEach((s, k) => {
    const where = `program.steps[${k}]`, bad = (m) => { throw new ScenarioError(`${where}: ${m}`); };
    const kinds = ['at_fs', 'after_mark', 'when'].filter((x) => x in s);
    if (kinds.length !== 1) bad('a step has exactly one of at_fs, after_mark, when');
    if (!s.do) bad('a step has "do": an action or a list of them');
    if ('at_fs' in s && !num(s.at_fs)) bad('at_fs is a number');
    if ('after_mark' in s && (typeof s.after_mark !== 'string' || !num(s.plus_fs))) bad('after_mark takes a mark name and plus_fs');
    if ('when' in s) checkCondition(s.when, `${where}.when`);
    if ('else' in s && !('within_fs' in s)) bad('"else" needs within_fs');
    if ('within_fs' in s && !('when' in s)) bad('within_fs belongs to a step with "when"');
    if ('once' in s && typeof s.once !== 'boolean') bad('once is true or false');
  });
  if (p.end !== undefined) {
    checkEnd(p.end);
    if (!hasTimeLimit(p.end)) throw new ScenarioError('program.end must include a limit in time: { fs } on its own or within "any"');
  }
  return { steps, ...(p.end !== undefined ? { end: p.end } : {}) };
}

const listOf = (d) => (Array.isArray(d) ? d : [d]);

export function createEngine({ calculator, build = null }) {
  if (typeof calculator !== 'function') throw new Error('createEngine needs calculator: () => a calculator with compute(request)');

  async function attach(w) {
    w.calc = { run: await calculator(), side: await calculator() };
    return w;
  }

  // the forces at the current positions, from the run's calculator
  async function ensureForces(w) {
    if (w.f || !w.atoms.length) return { ok: true };
    return evaluate(w, w.calc.run);
  }

  // the world of a scenario, with what building it resolved to
  async function prepare(scenario, params, { report = false } = {}) {
    if (!scenario || scenario.format !== FORMAT) throw new ScenarioError(`format must be "${FORMAT}", not ${JSON.stringify(scenario?.format)}`);
    const values = parameterValues(scenario, params);
    const model = checkModel(substitute(scenario.model, values));
    const program = checkProgram(substitute(scenario.program, values));
    const fromWorld = scenario.world !== undefined;
    if (fromWorld && (scenario.setup?.length || scenario.molecules)) throw new ScenarioError('a scenario starts from "world" or from "molecules" + "setup", not both');
    const w = await attach(fromWorld ? worldFrom(scenario.world, structuredClone(model)) : emptyWorld(structuredClone(model)));
    w.molecules = scenario.molecules ?? {};
    const setup = [], reports = [];
    for (const [k, a0] of (scenario.setup ?? []).entries()) {
      const a = substitute(a0, values);
      if (a.op === 'mark') throw new ScenarioError(`setup[${k}]: marks belong to the program`);
      try {
        const r = await act(w, a, { molecules: w.molecules, report });
        setup.push(...r.resolved);
        if (report) reports.push({ op: a.op, report: r.report });
      } catch (e) {
        if (e instanceof ActionError) throw new ScenarioError(`setup[${k}] (${a.op}): ${e.message}`);
        throw e;
      }
    }
    const warnings = [];
    const r = await ensureForces(w);
    if (!r.ok) throw new ScenarioError(`the calculator failed on the initial world: ${r.error}`);
    const check = scenario.meta?.check;
    if (check) {
      const atDefaults = Object.keys(params).every((k) => params[k] === scenario.parameters?.[k]?.value);
      const ref = fromWorld ? check.world_energy_Eh : atDefaults ? check.world_energy_Eh_at_defaults : undefined;
      if (num(ref) && w.epot !== null && Math.abs(ref - w.epot) > 1e-6)
        warnings.push(`the initial world has energy ${w.epot} Eh, the scenario says ${ref} Eh: another build of the engine or another accuracy`);
      if (check.engine_build && build && check.engine_build !== build) warnings.push(`the scenario was made with ${check.engine_build}, this is ${build}`);
    }
    return { w, model, program, setup, reports, warnings, values, initialWorld: fromWorld ? structuredClone(scenario.world) : null };
  }

  async function start(scenario, params = {}, opts = {}) {
    const p = await prepare(scenario, params, opts);
    const a0 = at(p.w);
    const run = {
      initial: { model: p.model, world: p.initialWorld, setup: p.setup, parameters: p.values },
      start: a0,
      program: p.program,
      progress: p.program.steps.map(() => ({ done: false, was: false, since: {} })),
      marks: {},
      events: [],
      journal: p.setup.map((op) => ({ at: a0, by: 'scenario', do: op })),
      processed: -1,
      done: false,
    };
    return { world_state: p.w, run_state: run, warnings: p.warnings, ...(opts.report ? { setup_reports: p.reports } : {}) };
  }

  async function make_world(scenario, params = {}) {
    return (await prepare(scenario, params)).w;
  }

  function save_world(w, meta = {}) {
    return {
      format: FORMAT,
      parameters: {},
      model: structuredClone(w.model),
      world: worldSection(w),
      program: { steps: [] },
      meta: { ...meta, check: { ...(build ? { engine_build: build } : {}), ...(w.epot !== null && w.f ? { world_energy_Eh: w.epot } : {}) } },
    };
  }

  const load_world = (scenario) => make_world(scenario, {});

  // one step of physics with its events; on a failure the world stays at the last boundary
  async function advance(w) {
    const r0 = await ensureForces(w);
    const fail = (r) => ({ error: r.error, events: [{ at: at(w), type: 'engine-failed', error: r.error, converged: r.converged !== false }] });
    if (!r0.ok) return fail(r0);
    const before = bondsOf(w);
    w.mass ??= massesOf(w); // dropped by add and remove
    const r = await integrate(w, w.calc.run, w.mass);
    if (!r.ok) return fail(r);
    const after = bondGraph(w.atoms, w.x, before), a = at(w), events = [];
    w.bonds = after;
    if (after.size !== before.size || [...after].some((b) => !before.has(b))) {
      for (const e of bondEvents(w.atoms, before, after)) events.push({ at: a, ...e });
      const compBefore = composition(w.atoms, piecesOf(before, w.atoms.length)), comp = composition(w.atoms, piecesOf(after, w.atoms.length));
      if (comp !== compBefore) events.push({ at: a, type: 'composition', from: compBefore, to: comp });
    }
    return { events };
  }

  async function step(w) {
    const r = await advance(w);
    return { world_state: w, ...r };
  }

  async function observe(w, q) {
    return { at: at(w), ...(await query(w, q)) };
  }

  // applies an action of the program, or a live one, at the current boundary; with `run`,
  // what it resolved to goes into the journal
  async function apply(w, run, a, by, report = false) {
    const a0 = at(w);
    if (a.op === 'mark') {
      if (typeof a.name !== 'string') throw new ActionError('mark: name');
      if (!run) throw new ActionError('mark: a mark belongs to a run; pass { run }');
      run.marks[a.name] ??= a0;
      const e = { at: a0, by, mark: a.name };
      run.journal.push(e);
      return { resolved: [], report: null, entries: [e] };
    }
    const r = await act(w, a, { molecules: w.molecules, report });
    const entries = r.resolved.map((op) => ({ at: a0, by, do: op }));
    if (run) run.journal.push(...entries);
    return { ...r, entries };
  }

  async function intervene(w, a, by = 'user', { run = null, report = true } = {}) {
    const r = await apply(w, run, a, by, report);
    return { at: at(w), world_state: w, resolved: r.resolved, report: r.report };
  }

  // a condition at this boundary; each leaf with hold_fs keeps since when it holds in `since`
  async function holds(c, w, since, path, errors) {
    if (c.all) { const r = []; for (const [k, x] of c.all.entries()) r.push(await holds(x, w, since, `${path}a${k}`, errors)); return r.every(Boolean); }
    if (c.any) { const r = []; for (const [k, x] of c.any.entries()) r.push(await holds(x, w, since, `${path}o${k}`, errors)); return r.some(Boolean); }
    if (c.not) return !(await holds(c.not, w, since, `${path}n`, errors));
    const q = await query(w, c.ask);
    let ok = false;
    if (q.error) errors.push(`${JSON.stringify(c.ask)}: ${q.error}`);
    else {
      let v = q.answer;
      if (c.field !== undefined) v = v?.[c.field];
      ok = 'is' in c ? JSON.stringify(v) === JSON.stringify(c.is) : 'below' in c ? v < c.below : v > c.above;
    }
    if (!c.hold_fs) return ok;
    if (!ok) { delete since[path]; return false; }
    since[path] ??= at(w);
    return w.time_fs - since[path].time_fs >= c.hold_fs - EPS;
  }

  // the earliest time a held condition began, for `triggered`
  const began = (since, a) => Object.values(since).reduce((m, s) => (s.time_fs < m.time_fs ? s : m), a);

  function ended(e, run, t) {
    if (e.any) return e.any.some((x) => ended(x, run, t));
    if ('fs' in e) return t >= e.fs - EPS;
    const m = run.marks[e.after_mark];
    return !!m && t >= m.time_fs + e.plus_fs - EPS;
  }

  // the program at this boundary
  async function boundary(w, run, events) {
    const a0 = at(w), t = w.time_fs, triggered = [], applied = [], errors = [];
    run.events.push(...events);
    const doAll = async (d) => { for (const a of listOf(d)) applied.push(...(await apply(w, run, a, 'scenario')).entries); };
    try {
      for (const [k, s] of run.program.steps.entries()) {
        const st = run.progress[k];
        if (st.done) continue;
        if ('at_fs' in s) {
          if (t >= s.at_fs - EPS) { st.done = true; await doAll(s.do); }
        } else if ('after_mark' in s) {
          const m = run.marks[s.after_mark];
          if (m && t >= m.time_fs + s.plus_fs - EPS) { st.done = true; await doAll(s.do); }
        } else {
          const ok = await holds(s.when, w, st.since, '', errors);
          const fire = ok && (s.once || !st.was);
          st.was = ok;
          if (fire) {
            triggered.push({ condition: k, began_at: began(st.since, a0) });
            if (s.once) st.done = true;
            await doAll(s.do);
          } else if ('within_fs' in s && t >= run.start.time_fs + s.within_fs - EPS) {
            st.done = true;
            triggered.push({ condition: k, else: true });
            await doAll(s.else);
          }
        }
      }
    } catch (e) {
      if (!(e instanceof ActionError)) throw e;
      errors.push(e.message);
      run.done = true;
      run.failed = e.message;
    }
    if (run.program.end && ended(run.program.end, run, t)) run.done = true;
    run.processed = w.step;
    return { at: a0, world_state: w, run_state: run, events, triggered, applied, ...(errors.length ? { errors } : {}), done: run.done };
  }

  // The steps of physics with the program on every boundary; the current boundary first, if
  // the program has not seen it yet. After the calculator failed, iterate again tries the
  // same step again (with whatever has been changed meanwhile).
  async function* iterate(w, run) {
    if (run.stalled) { run.stalled = false; run.done = false; delete run.failed; }
    if (run.done) return;
    if (run.processed < w.step) { const b = await boundary(w, run, []); yield b; if (b.done) return; }
    while (true) {
      const r = await advance(w);
      if (r.error) {
        run.events.push(...r.events);
        run.done = true;
        run.stalled = true;
        run.failed = r.error;
        yield { at: at(w), world_state: w, run_state: run, events: r.events, triggered: [], applied: [], done: true };
        return;
      }
      const b = await boundary(w, run, r.events);
      yield b;
      if (b.done) return;
    }
  }

  // the history as a scenario: the world it began with (or the building, resolved) and every
  // action applied since, resolved, at its time
  function journal(run, w = null) {
    const nSetup = run.initial.setup.length, rest = run.journal.slice(nSetup);
    const last = w ? w.time_fs : rest.length ? rest[rest.length - 1].at.time_fs : run.start.time_fs;
    return {
      format: FORMAT,
      parameters: {},
      model: structuredClone(run.initial.model),
      ...(run.initial.world ? { world: structuredClone(run.initial.world) } : { setup: structuredClone(run.initial.setup) }),
      program: {
        end: { fs: last },
        steps: rest.map((e) => ({ at_fs: e.at.time_fs, do: e.mark !== undefined ? { op: 'mark', name: e.mark } : structuredClone(e.do), by: e.by })),
      },
      meta: { about: 'a journal: the actions applied, resolved, at their times', parameters: run.initial.parameters, ...(build ? { check: { engine_build: build } } : {}) },
    };
  }

  // A frame for viewers: positions (a copy), the energy, and with orbitals: true the
  // calculator's result with the orbitals at these positions (failed: { ok: false, error }).
  // The run never asks for orbitals: with them axtb diagonalizes in full rather than for the
  // occupied orbitals alone, which changes the last bits and doubles the cost. They come from
  // a calculator of their own, which starts from the previous frame's electrons: what is
  // drawn may depend on what was drawn before, the run does not.
  async function frame(w, { orbitals = false } = {}) {
    let result = null;
    if (orbitals && w.atoms.length) {
      w.calc.view ??= await calculator();
      result = await w.calc.view.compute(request(w, { orbitals: true }));
    }
    return { at: at(w), numbers: numbersOf(w), ids: w.atoms.map((a) => a.id), positions_bohr: w.x.slice(), epot_Eh: w.epot, result };
  }

  return { start, make_world, save_world, load_world, step, iterate, observe, intervene, journal, frame };
}
