// The picture's worker: everything that is computed to be drawn, and relaxation, in a
// thread of its own, so that the run never spends time on what is shown.
//
// It has its own copy of the page's module (engine/chemsim_page.wasm) and uses two of its
// three groups of functions: the electronic structure of a molecule, and relaxation. It has
// no world: the run's worker holds that.
//
// Three kinds of work come in:
//
// 1. Frames of the run, through a port from the run's worker: { meta, request }. meta is the
//    frame for the page (time, energies, positions, ...), request the molecule to compute
//    the orbitals of (null when there is nothing to draw: an error). The frame goes on to
//    the page with `result`: the orbitals, or null if they could not be computed. While this
//    worker computes, the frames that arrive pile up and only the newest is drawn: the
//    picture skips frames when the orbitals take longer than the steps, and the run does
//    not wait.
// 2. A molecule at rest, from the page: { type: 'compute', id, numbers, positions, charge,
//    etemp, solvent, unpaired }. Answered with { id, ok, ... } (see unpackElectrons in
//    engine/src/page-module.js) and `ms`, the time it took. If several pile up, only the
//    newest is computed.
// 3. Relaxation:
//    { type: 'relax', cmd: 'start', session, numbers, positions, charge, etemp, solvent, unpaired }
//        the editor's "Relax": the molecule goes downhill and is shown on its way, in
//        { type: 'relax-frame', session, done, converged, error?, positions, energy, gmax,
//        steps, result }.
//    { type: 'relax', cmd: 'stop' }
//    { type: 'relax-molecule', id, numbers, positions, charge, unpaired, etemp, solvent }
//        a molecule an agent builds, taken to its minimum without being shown; answered with
//        { type: 'relaxed-molecule', id, positions, energy, converged, steps } or { id, error }.
//
// Positions are in bohr, flat (three numbers for each atom); energies in hartree. etemp: the
// electronic temperature, K. solvent: the medium the molecule is in, as the engine names it,
// or null for vacuum.
//
// Every picture is computed from scratch: from the atoms, the charge, the spin and the
// calculator of its frame, and from nothing that was computed before. Starting a frame from
// the electrons of the frame before it is quicker (by 4 % for ethanol, 37 % for ibuprofen,
// 26 % for cholesterol, measured), but then one bad frame spoils all that follow. It
// happened: GFN2-xTB has, beside the right solution, an unphysical one of lower energy (a
// chlorine with four electrons too many in its d functions), the picture of a hot run fell
// into it, and every later frame started from it and stayed there, slow and wrong, while the
// run itself was right.
const FROM_SCRATCH = true;
import { newModule } from './load-module.js';
import { kelvin } from '../quantities.js';

// Milliseconds between two frames of a relaxation sent to the page.
const TICK = 16;
// The largest force left when a molecule counts as relaxed, hartree per bohr: a little
// looser than the build of the library (2e-5).
const RELAXED_FORCE = 5e-5;
const RELAXATION_STEPS = 600;

const sleep = (milliseconds) => new Promise((resolve) => setTimeout(resolve, milliseconds));

let module = null;

async function loadedModule() {
  if (!module) module = await newModule();
  return module;
}

// The calculator of a molecule at rest, as a frame of the engine would have it: axtb's
// default accuracy, and the electronic temperature and the solvent the page has set.
function calculatorAtRest(request) {
  return {
    name: 'GFN2-xTB',
    settings: {
      scf_accuracy: 1,
      electronic_temperature: kelvin(request.etemp),
      solvent: request.solvent ?? null,
    },
  };
}

function moleculeOf(message) {
  return {
    numbers: message.numbers,
    positions: message.positions,
    charge: message.charge,
    unpaired: message.unpaired ?? null,
  };
}

// What went wrong, as a result the page reads. A trap of the module (a panic in Rust) stops
// that instance for good: the next piece of work loads a new one.
function failed(error) {
  if (error?.trapped) module = null;
  return { ok: false, converged: true, error: String(error?.message ?? error) };
}

// ---- 1. frames of the run

// The newest frame that has not been drawn yet.
let pendingFrame = null;

// What a frame carries that the page must not miss when a newer frame replaces it: the atoms
// left out of the run, and a new set of atoms. It is handed on to the newer frame, so that
// it arrives together with the orbitals of the atoms it speaks of.
function takeFrame(message) {
  if (!message.request) {
    // Nothing to compute, and older frames are stale now.
    pendingFrame = null;
    postMessage(message.meta);
    return;
  }
  const replaced = pendingFrame;
  if (replaced && replaced.meta.session === message.meta.session) {
    if (replaced.meta.stopped) {
      // The answer to a run that has come to stand: it goes to the page at once, without its
      // picture, which the newer frame brings.
      postMessage({ ...replaced.meta, result: null });
    } else {
      if (replaced.meta.kept && !message.meta.kept) {
        for (const key of ['kept', 'charge', 'unpaired']) message.meta[key] = replaced.meta[key];
      }
      if (replaced.meta.scene && !message.meta.scene) message.meta.scene = replaced.meta.scene;
      if (replaced.meta.restarted && !message.meta.restarted) message.meta.restarted = replaced.meta.restarted;
    }
  }
  pendingFrame = message;
  work();
}

async function drawFrame() {
  const { meta, request } = pendingFrame;
  pendingFrame = null;
  let result = null;
  try {
    const { calculator, ...molecule } = request;
    const computed = (await loadedModule()).electronicStructure(molecule, calculator, FROM_SCRATCH);
    if (computed.ok) result = computed;
  } catch (error) {
    failed(error);
  }
  postMessage({ ...meta, result });
}

// ---- 2. a molecule at rest

// The newest request that has not been computed yet.
let pendingCompute = null;

async function computeAtRest() {
  const request = pendingCompute;
  pendingCompute = null;
  const startedAt = performance.now();
  let result;
  try {
    result = (await loadedModule()).electronicStructure(moleculeOf(request), calculatorAtRest(request), FROM_SCRATCH);
  } catch (error) {
    result = failed(error);
  }
  result.id = request.id;
  result.ms = performance.now() - startedAt;
  postMessage(result);
}

// ---- 3. relaxation

// The relaxations asked for, the one that is going first. The module relaxes one molecule
// at a time; the others wait.
const relaxations = [];
// Whether the first of them has been started in the module.
let relaxationStarted = false;
let relaxationShownAt = 0;

// What the page is told about the editor's relaxation.
function relaxFrame(job, state, error) {
  const reached = module.readRelaxation();
  if (!reached) {
    // It could not even be started: there is no geometry to show.
    postMessage({ type: 'relax-frame', session: job.session, done: true, converged: false, error });
    return;
  }
  const done = state !== 'going';
  const result = module.relaxationElectrons();
  postMessage({
    type: 'relax-frame',
    session: job.session,
    done,
    converged: state === 'converged',
    error: state === 'failed' ? error : undefined,
    positions: reached.positions,
    energy: reached.energy,
    gmax: reached.largestForce,
    steps: reached.steps,
    result: result ? { ok: true, converged: true, ...result } : undefined,
  });
}

// What an agent is told when its molecule has been relaxed.
function relaxedMolecule(job, state, error) {
  if (state === 'failed') {
    postMessage({ type: 'relaxed-molecule', id: job.id, error: `the molecule could not be relaxed: ${error}` });
    return;
  }
  const reached = module.readRelaxation();
  postMessage({
    type: 'relaxed-molecule',
    id: job.id,
    positions: reached.positions,
    energy: reached.energy,
    converged: state === 'converged',
    steps: reached.steps,
  });
}

function tell(job, state, error) {
  if (job.shown) relaxFrame(job, state, error);
  else relaxedMolecule(job, state, error);
}

// The relaxation that is going is over: the next one waiting takes its place.
function endRelaxation() {
  relaxations.shift();
  relaxationStarted = false;
  module?.stopRelaxation();
}

// One step of the relaxation that is going, or its start.
async function relaxOnce() {
  const job = relaxations[0];
  try {
    await loadedModule();
    let answer;
    if (!relaxationStarted) {
      const limits = { largestForce: RELAXED_FORCE, maxSteps: RELAXATION_STEPS, keepOrbitals: job.shown };
      answer = module.startRelaxation(job.molecule, job.calculator, limits);
      relaxationStarted = true;
      relaxationShownAt = 0;
    } else {
      answer = module.stepRelaxation();
    }
    const over = answer.state !== 'going';
    const timeToShow = performance.now() - relaxationShownAt > TICK;
    if (over || (job.shown && timeToShow)) {
      tell(job, answer.state, answer.error);
      relaxationShownAt = performance.now();
    }
    if (over) endRelaxation();
  } catch (error) {
    const failure = failed(error);
    relaxations.shift();
    relaxationStarted = false;
    if (job.shown) {
      postMessage({ type: 'relax-frame', session: job.session, done: true, converged: false, error: failure.error });
    } else {
      postMessage({ type: 'relaxed-molecule', id: job.id, error: failure.error });
    }
  }
}

function startRelaxing(message) {
  // The editor has one relaxation: a new one takes the place of the one before.
  stopRelaxing();
  relaxations.push({ shown: true, session: message.session, molecule: moleculeOf(message), calculator: calculatorAtRest(message) });
  work();
}

function stopRelaxing() {
  const place = relaxations.findIndex((job) => job.shown);
  if (place < 0) return;
  if (place === 0) endRelaxation();
  else relaxations.splice(place, 1);
}

// ---- the one loop that does the work
// One piece at a time, the person's own request first, then the picture of the run, then a
// step of a relaxation; between two pieces the messages that came meanwhile are let in.
let working = false;

async function work() {
  if (working) return;
  working = true;
  for (;;) {
    if (pendingCompute) await computeAtRest();
    else if (pendingFrame) await drawFrame();
    else if (relaxations.length) await relaxOnce();
    else break;
    await sleep(0);
  }
  working = false;
}

onmessage = ({ data: message }) => {
  switch (message.type) {
    case 'port':
      message.port.onmessage = (event) => takeFrame(event.data);
      break;
    case 'compute':
      pendingCompute = message;
      work();
      break;
    case 'relax':
      if (message.cmd === 'start') startRelaxing(message);
      else stopRelaxing();
      break;
    case 'relax-molecule':
      relaxations.push({ shown: false, id: message.id, molecule: moleculeOf(message), calculator: calculatorAtRest(message) });
      work();
      break;
    default:
      break;
  }
};
