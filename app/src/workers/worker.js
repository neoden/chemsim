// The run's worker: it holds the world and lets time pass in it at the page's pace.
//
// The world is the engine's (engine/core, inside engine/chemsim_page.wasm). This worker does
// nothing to it that an agent over MCP could not do: every change is a method of the engine
// called by name (`start`, `act`, `run`, `query`, `frame`), as engine/core/API.md has them.
// What is the worker's own is the pace: how many steps are taken before the next frame is
// shown, pausing, single steps.
//
// It holds the page's one copy of the module. What is computed to be drawn, and the
// relaxation of molecules, the module does on two threads of its own, so that the run never
// spends time on either: this worker hands them orders, and what they compute goes from
// them straight to the page (thread-worker.js, client.js).
//
// The page counts atoms by their place in the scene (0, 1, 2, ...), the engine names them
// (N1, H3) and keeps the ones that left listed as gone. The place of an atom in the page's
// scene is its place among the atoms that are in the world now.
//
// Messages in:
//   { type: 'md', cmd: 'init', session, numbers, positions, charge, unpaired,
//     params, method, etemp, solvent, speed, wall, seed }
//        starts a world from the page's scene. positions: bohr, flat. method: what the world
//        is computed with, as the engine names it (methods.js); it stays for as long as the
//        world lives. etemp: the electronic temperature, K. solvent: the medium, as the
//        engine names it, or null for vacuum; a method that has no solvent is given none.
//        params: { dt (fs), thermostat (true or false), temperature (K), tau (fs) }.
//        wall: { center, radius } in bohr, or null. speed: fs of the world per second, 0 for
//        as fast as it goes.
//   { type: 'md', cmd: 'run' | 'pause' | 'step', session, seq, stop?, n?, byAgent? }
//        seq numbers the command and comes back in the frames that answer it.
//        stop (run): { for_fs }: the run stops after this much time of the world.
//        n (step): how many steps. byAgent: an agent asked, through the page (see below).
//   { type: 'md', cmd: 'stop', session }                   the world is let go of
//   { type: 'md', cmd: 'init', ..., pictures? }  pictures: false, the first frame goes out
//        without its picture: the page has just computed the scene the world starts with.
//   { type: 'md', cmd: 'set', session, params?, etemp?, solvent?, speed?, unpaired?, wall?, pictures?, also?, frame?, byPage? }
//        byPage: true, the page changes the world by a rule of its own, nobody asked for it:
//        the action goes into the journal as the page's.
//        also: what the pictures of the frames have beside the orbitals, { bondOrders,
//        sharesOn, levelInFull } (engine/src/page-module.js, writtenForModule): the
//        page asks for what it shows (engine/src/page-module.js, electronicStructure).
//        pictures: false while the page looks at a past moment of its film and does not draw
//        the world as it is now: the frames then go out without orbitals. frame: true asks
//        for a frame of the world as it stands (with pictures: true, when the page comes back).
//   { type: 'md', cmd: 'shift', session, atoms, by }       a molecule moved by hand: by a vector, bohr
//   { type: 'md', cmd: 'turn', session, atoms, axis, angle }   and turned about its centroid: about a unit axis, by an angle in rad
//   { type: 'md', cmd: 'drop', session, keep }             the atoms that are not in `keep` leave the world
//   { type: 'api', id, session, method, arguments, glideMs?, by? }
//        a method of the engine called from the page: by an agent (window.chemsim,
//        agent.js), or with by: 'person' by the person through the page's controls;
//        answered with { type: 'api', id, reply, page? }. Two methods are the page's own:
//        'again', the world from time zero, as it was set up; and 'whole_journal', the
//        journal of the world with what it still has to replay.
//   { type: 'compute', id, numbers, positions, charge, method, etemp, solvent, unpaired, calculator?, also? }
//        the picture of a molecule at rest: ordered from the thread of pictures, which
//        answers the page itself. If several pile up, only the newest is computed.
//        calculator: the one to compute it with, as a frame of the engine names it (a moment
//        of the film is computed with the calculator of its frame); without it, the
//        calculator of a molecule at rest, from method, etemp and solvent. also: as in 'set'.
//   { type: 'relax', cmd: 'start', number, session, numbers, positions, charge, method, etemp, solvent, unpaired }
//        the editor's "Relax": ordered from the thread of relaxations as one that is shown.
//        The editor has one: a new one takes the place of the one before.
//   { type: 'relax', cmd: 'stop' }
//   { type: 'relax-molecule', id, numbers, positions, charge, unpaired, method, etemp, solvent }
//        a molecule an agent builds, taken to its minimum without being shown.
//
// Frames out, to the page, numbered in their order:
//   { type: 'frame', number, meta, pictured, also? }
// meta is the frame as the page reads it:
//   { type: 'md-frame', session, seq, running, time (fs), steps, epot, ekin, etot (hartree),
//     temperature (K), positions (bohr, flat), fragmentOf, bonds, rate (steps per second),
//     stopped?, reply?, kept?, charge?, unpaired?, scene?, glide?, restarted?, error?, converged?,
//     replayAhead, replayEndsAt?, world? }
// pictured: its orbitals were ordered from the thread of pictures under the frame's number,
// and the page waits for them. While that thread computes, only the newest frame waits for
// it: the picture skips frames when the orbitals take longer than the steps, and the run
// does not wait. A frame that was skipped is told of with
//   { type: 'frame-not-pictured', number, shown }
// fragmentOf: for every atom the number of the fragment the engine reads it in now.
// bonds: the pairs of atoms the engine reads as bonded now, each as two places of the scene.
// restarted: the engine's event `electrons-restarted`, when it happened since the last frame.
//
// The film out, to the page: the moments of the run, whether or not a frame was drawn of
// them. Every frame that goes to the page is a moment; the steps between two frames are
// moments too while the run keeps its pace with time to spare (see "the film" below).
//   { type: 'film', session, anew, again, frames, events, done }
// frames: the moments since the last message, in their order:
//   { step, time (fs), epot, ekin, etot (hartree), temperature (K), positions (bohr, flat, of
//     every atom the world has had), head?, fragmentOf?, bonds? }
// head: { ids, numbers, present, charge, unpaired, calculator } as the engine's `frame` has
// them; fragmentOf and bonds: as in a frame, for the atoms that are present. They are sent
// with the first moment and with a moment at which they have changed, and hold until the next.
// A moment with the step of the one before takes its place: the world was changed while
// time stood. anew: the world is another one, and what the page has of the film is void.
// again (with anew): it is the same world started again from time zero, as it was set up:
// what the page lists of time zero in its journal holds.
// events: what the engine reported since the last message, as it reports them: what its
// `run` noticed on the steps, and the bonds an action made or broke.
// done: what was done to the world since the last message, [{ at, by, do }]: the boundary
// (as the engine writes a moment), the author as the journal has it, and the action as it
// was asked for; a replayed journal that does not say what was asked for is told by the
// resolved actions it has.
// stopped: why a run that was going came to stand; reply: what the engine's `run` answered
// for the whole of it. kept: the page's places of the atoms that stayed after a `drop`.
// scene: the atoms of the world, when an agent added or removed some. another: they are the
// atoms of another world, which a scenario described.
// replayAhead: how many actions of a journal that the world replays are still to be done;
// replayEndsAt: the time, fs, at which the run that journal tells of ends, while the world
// has not got there. world: what the page takes over (see pageState), when the journal did
// something on the way.
import { newModule } from './load-module.js';
import { SYMBOLS } from '../../engine/src/units.js';
import { namesOf } from '../atom-names.js';
import { methodNamed } from '../methods.js';
import { inBohr, inFemtoseconds, inKelvin, inHartree, inRadians, bohr, femtoseconds, kelvin, radians } from '../quantities.js';

// The accuracy of the electrons during dynamics: 10 times tighter than axtb's default.
// Measured: the energy drift without a thermostat falls from about 4e-6 to about 2e-7
// hartree per atom per picosecond, for about 15 % more time per step.
const DYNAMICS_SCF_ACCURACY = 0.1;
// How hard the soft wall pushes back, hartree per bohr squared.
const WALL_STIFFNESS = { unit: 'Eh_bohr2', amount: 0.1 };
// Milliseconds between two frames sent to the page.
const TICK = 16;
// The engine counts a time as passed this much early, in femtoseconds, to absorb the
// rounding of the world's clock (TIME_SLACK_FS in engine/core/src/events.rs). A run that
// the worker paces step by step stops by the same rule as one the engine runs in one go.
const TIME_SLACK_FS = 1e-6;

// The event a journal of the engine ends with: where the run it tells of stood
// (END_OF_THE_JOURNAL in engine/core/src/session.rs).
const END_OF_THE_JOURNAL = 'the end of the journal';

// Who the journal says acted.
const PERSON = 'user';
const AGENT = 'ai';
const PAGE = 'auto';

const sleep = (milliseconds) => new Promise((resolve) => setTimeout(resolve, milliseconds));

// The largest force left when a molecule counts as relaxed, hartree per bohr: a little
// looser than the build of the library (2e-5).
const RELAXED_FORCE = 5e-5;
const RELAXATION_STEPS = 600;

// Every picture is computed from scratch: from the atoms, the charge, the spin and the
// calculator of its frame, and from nothing that was computed before. Starting a frame from
// the electrons of the frame before it is quicker (by 4 % for ethanol, 37 % for ibuprofen,
// 26 % for cholesterol, measured), but then one bad frame spoils all that follow. It
// happened: GFN2-xTB has, beside the right solution, an unphysical one of lower energy (a
// chlorine with four electrons too many in its d functions), the picture of a hot run fell
// into it, and every later frame started from it and stayed there, slow and wrong, while the
// run itself was right.
const FROM_SCRATCH = true;

// ---- the module
// The page's copy of the module: the world is in it, and its threads compute the pictures
// and the relaxations. It is loaded when it is first needed and lives as long as the page.
// A world the page starts takes the place of the one before in it; nothing of a world is
// left for the next, and a run does not depend on what the module computed before it
// (engine/tests/page-module.test.mjs holds it to that).
let engine = null;
let loadingEngine = null;

async function loadedEngine() {
  if (!loadingEngine) {
    loadingEngine = newModule(startThread).then((module) => {
      engine = module;
    });
  }
  await loadingEngine;
  return engine;
}

// The workers that are the threads of the module, by what each is for.
const threads = { pictures: null, relaxations: null };

// The module asks for a thread: a worker becomes it. What the thread computes goes to the
// page through a port of its own.
function startThread(thread) {
  const worker = new Worker(new URL('./thread-worker.js', import.meta.url), { type: 'module' });
  const toPage = new MessageChannel();
  worker.onmessage = ({ data: message }) => {
    if (message.type === 'thread-failed') threadFailed(thread.of, worker, message.error);
  };
  // The worker itself could not run: another would not either.
  worker.onerror = (event) => threadCannotRun(thread.of, worker, event.message || 'its worker could not be started');
  worker.postMessage({ thread, toPage: toPage.port2 }, [toPage.port2]);
  postMessage({ type: 'thread-port', port: toPage.port1 }, [toPage.port1]);
  threads[thread.of] = worker;
}

// Tells the module that a thread is gone, and the page what went with it. Answers whether
// that was the thread the module has now.
function letGoOfThread(of, worker, error) {
  if (threads[of] !== worker || !engine) return false;
  worker.terminate();
  threads[of] = null;
  if (of === 'pictures') {
    const picture = engine.pictureInHand();
    engine.pictureThreadIsGone();
    postMessage({ type: 'picture-failed', picture, error });
  } else {
    const number = engine.relaxationInHand();
    engine.relaxationThreadIsGone();
    postMessage({ type: 'relaxation-failed', number, error });
  }
  return true;
}

// A thread failed (a panic in Rust stops a thread for good). What it had in hand is lost;
// a new thread goes on with what waits.
function threadFailed(of, worker, error) {
  if (!letGoOfThread(of, worker, error)) return;
  if (of === 'pictures') engine.startPictureThread();
  else engine.startRelaxationThread();
}

// The worker of a thread could not run at all. No other is started in its place: the page
// is told that what it waits for from the threads will not come, and the next order tries
// again.
function threadCannotRun(of, worker, error) {
  if (!letGoOfThread(of, worker, error)) return;
  postMessage({ type: 'threads-cannot-run', error: `a calculation thread could not run: ${error}` });
}

// The module has stopped for good (a panic on this thread): it is let go of with its
// threads, and the page is told that nothing it waits for will come. The next thing the
// page asks for loads a new one.
function letGoOfModule(error) {
  for (const of of Object.keys(threads)) {
    threads[of]?.terminate();
    threads[of] = null;
  }
  engine = null;
  loadingEngine = null;
  orderedFrame = null;
  shownRelaxation = null;
  postMessage({ type: 'module-stopped', error });
}

// A refusal of the engine, thrown where the worker cannot go on without the answer.
class Refused extends Error {
  constructor(reply) {
    super(reply.error);
    this.reply = reply;
  }
}

const isRefusal = (reply) => typeof reply?.error === 'string';

// Calls a method of the engine; a refusal is thrown.
function must(caller, method, methodArguments = {}) {
  const reply = engine.call(caller, method, methodArguments);
  if (isRefusal(reply)) throw new Refused(reply);
  return reply;
}

// The answer to a query. Asking changes nothing and is not journalled.
function ask(query) {
  return must(PERSON, 'query', { ask: query }).answer;
}

// An action of the page at the current boundary, into the journal. The page does not read
// reports: none is worked out.
function act(caller, action) {
  const reply = must(caller, 'act', { do: action, report: false });
  noteDone(caller, action, reply);
  return reply;
}

// ---- what was done to the world
// Everything that is done to the world of the page is done here, by this worker: by the
// person's hands and settings, by an agent, by the page itself. Each thing done is kept as
// it was asked for, with its author and the boundary it was done at, and goes to the page
// with the film: the page lists it in its journal. The engine's own journal keeps both: the
// action as it was asked for, and what it came to (the velocity of every atom).
// reply: what the engine answered to the action. The bonds the action made or broke are
// in it, and nowhere else: a step that follows reports only what the step did.
function noteDone(by, action, reply) {
  run.film.done.push({ at: reply.at, by, do: action });
  noteEvents(reply.events);
}

// What an entry of the engine's journal tells the page was done: the action as it was
// asked for; if the entry does not say so, the resolved actions it came to.
function toldBy(entry) {
  return entry.asked ? [entry.asked] : entry.do;
}

// Entries of a journal that the world replays were done: the page lists them.
function noteDoneByJournal(entries) {
  for (const entry of entries) {
    for (const action of toldBy(entry)) {
      run.film.done.push({ at: entry.at, by: entry.by, do: action });
    }
  }
}

// ---- the run
// What the worker keeps about the world of the page:
//   session, seq        which run of the page this is, and the last clock command
//   speed               fs of the world per second of the person's time; 0: as fast as it goes
//   running             the pace loop is letting time pass
//   rate                steps per second, measured
//   stop                { forFs } of the run that is going, or null
//   byAgent             the run that is going was asked for by an agent
//   whole               what the engine answered for the run that is going, put together
//   timeStepFs          the time step of the world
//   seed                the seed of the run's random streams
//   thermostatsStarted  how many times a thermostat was switched on
//   sceneChanged        the atoms of the world are not the ones the page has
//   replayLeft          the entries of the journal the world replays that are still to be
//                       done, as the scenario has them; replayEnd: the event that journal
//                       ends with, while the run has not come to it, or null
//   replayed            the journal did something since the last frame
let run = null;
let looping = false;

// ---- frames out

let lastFrameNumber = 0;
// The frame whose picture was ordered last: { number, meta }.
let orderedFrame = null;

// The frame ordered last, if the thread of pictures has not begun its picture: it is taken
// back, a newer frame is on its way.
function frameTakenBack() {
  if (!engine || !orderedFrame) return null;
  const taken = engine.takeBackPicture('of_the_run');
  if (taken === null || taken !== orderedFrame.number) return null;
  return orderedFrame;
}

// A frame goes to the page. molecule: what its orbitals are computed from, ordered from
// the thread of pictures; without one the frame has nothing to draw (an error).
function toPage(meta, molecule = null) {
  const number = ++lastFrameNumber;
  const replaced = frameTakenBack();

  if (!molecule) {
    // Nothing to compute, and the frame before is stale now.
    if (replaced) postMessage({ type: 'frame-not-pictured', number: replaced.number, shown: false });
    orderedFrame = null;
    postMessage({ type: 'frame', number, meta, pictured: false });
    return;
  }

  if (replaced) {
    const ofTheSameRun = replaced.meta.session === meta.session;
    // The answer to a run that has come to stand: it goes to the page at once, without its
    // picture, which the newer frame brings.
    const shown = ofTheSameRun && Boolean(replaced.meta.stopped);
    // What a frame carries that the page must not miss when a newer frame replaces it: the
    // atoms left out of the run, and a new set of atoms. It is handed on to the newer
    // frame, so that it arrives together with the orbitals of the atoms it speaks of.
    if (ofTheSameRun && !shown) {
      if (replaced.meta.kept && !meta.kept) {
        for (const key of ['kept', 'charge', 'unpaired']) meta[key] = replaced.meta[key];
      }
      if (replaced.meta.scene && !meta.scene) meta.scene = replaced.meta.scene;
      if (replaced.meta.restarted && !meta.restarted) meta.restarted = replaced.meta.restarted;
    }
    postMessage({ type: 'frame-not-pictured', number: replaced.number, shown });
  }

  // What a picture has beside the orbitals names atoms by their places and a level by its
  // number: those of the atoms the page had when it asked. A frame that brings other atoms
  // is pictured with what names nothing; the page asks for the rest when it has the atoms.
  if (run.also && (meta.scene || meta.kept)) {
    run.also = { ...run.also, sharesOn: null, levelInFull: null };
  }
  const also = run.also;
  postMessage({ type: 'frame', number, meta, pictured: true, also });
  orderedFrame = { number, meta };
  const { calculator, ...ofTheMolecule } = molecule;
  engine.orderPicture('of_the_run', number, ofTheMolecule, calculator, FROM_SCRATCH, also);
}

// ---- the film
// The page keeps the moments of the run to look back at (film.js there). A moment is what
// the engine's `frame` answers, so that the page can compute by itself what it draws of it,
// with the energies and the temperature the engine measures there. The moments are
// gathered here and go to the page with the next frame.
//
// Writing a moment must not slow the run. What a frame reads from the engine anyway is
// its moment at no cost, so every frame that goes to the page is on the film. Reading a
// moment after a step that no frame follows takes about as long as a small molecule's
// step itself: it is done only while the run is held back by its pace and not by the
// calculation, when the time is there and would be slept away (paceLoop). So a run that
// is watched has its steps on the film, all but a few after a tick that came late, and a
// run at full speed has the moments of its frames.

// A running mean of a time that is measured again and again, ms.
function meanWith(mean, measured) {
  return mean === 0 ? measured : 0.8 * mean + 0.2 * measured;
}

function newFilm() {
  return {
    // the moments, the events and what was done to the world, not yet sent
    frames: [],
    events: [],
    done: [],
    // the world is another one than the film sent so far was of
    anew: true,
    // that other world is the same one started again from time zero, as it was set up
    again: false,
    // the world has moved on since the last moment was put on the film
    owed: false,
    // how long a step takes, and reading the moment after it, ms: measured as the run goes
    msPerStep: 0,
    msPerMoment: 0,
    // the fragments have to be read again: a bond formed or broke
    fragmentsOwed: true,
    // what the page has of the head, of the fragments and of the bonds, as text, to tell a
    // change by
    headText: null,
    fragmentsText: null,
    bondsText: null,
  };
}

// Puts the world as it stands on the film. frame, numbers, bonded: the engine's frame, what
// was measured at it, and the fragments and the bonds of its atoms ({ fragmentOf, bonds }),
// when the caller has read them.
function putOnFilm(frame = must(PERSON, 'frame'), numbers = measured(frame), bonded = null) {
  const film = run.film;
  const moment = {
    step: numbers.steps,
    time: numbers.time,
    epot: numbers.epot,
    ekin: numbers.ekin,
    etot: numbers.etot,
    temperature: numbers.temperature,
    positions: Float64Array.from(inBohr(frame.positions).flat()),
  };

  const head = {
    ids: frame.ids,
    numbers: frame.numbers,
    present: frame.present,
    charge: frame.charge,
    unpaired: frame.unpaired,
    calculator: frame.calculator,
  };
  const headText = JSON.stringify(head);
  if (headText !== film.headText) {
    film.headText = headText;
    film.fragmentsOwed = true;
    moment.head = head;
  }

  if (bonded || film.fragmentsOwed) {
    const ids = bonded ? null : presentAtoms(frame).ids;
    const fragments = bonded ? bonded.fragmentOf : fragmentOfEach(ids);
    const bonds = bonded ? bonded.bonds : bondsOfEach(ids);
    const fragmentsText = fragments.join(' ');
    if (fragmentsText !== film.fragmentsText) {
      film.fragmentsText = fragmentsText;
      moment.fragmentOf = fragments;
    }
    const bondsText = bonds.join(' ');
    if (bondsText !== film.bondsText) {
      film.bondsText = bondsText;
      moment.bonds = bonds;
    }
    film.fragmentsOwed = false;
  }

  film.frames.push(moment);
  film.owed = false;
}

// What the engine reported, of a run or of an action: kept for the page, which marks the
// film with it.
function noteEvents(events) {
  const film = run.film;
  for (const event of events) {
    film.events.push(event);
    if (event.type === 'bond-formed' || event.type === 'bond-broken') film.fragmentsOwed = true;
  }
}

// Sends the page what was gathered of the film.
function sendFilm() {
  const film = run.film;
  if (film.owed) putOnFilm();
  if (!film.frames.length && !film.events.length && !film.done.length) return;
  postMessage({ type: 'film', session: run.session, anew: film.anew, again: film.anew && film.again, frames: film.frames, events: film.events, done: film.done });
  film.frames = [];
  film.events = [];
  film.done = [];
  film.anew = false;
}

// ---- from the page's scene to a scenario of the engine

function wallOf(wall) {
  if (!wall) return null;
  return { center: bohr(wall.center), radius: bohr(wall.radius), k: WALL_STIFFNESS };
}

function thermostatOf(params, seed) {
  return {
    type: 'langevin',
    temperature: kelvin(params.temperature),
    tau: femtoseconds(params.tau),
    remove_drift: true,
    seed,
  };
}

// The thermostat's stream of random kicks begins from a seed of its own, apart from the one
// the thermal velocities come from. Each time a thermostat is switched on again it gets the
// next seed, so that it does not repeat the kicks it gave before.
function thermostatSeed(seed, timesStarted) {
  return ((seed ^ 0x9e3779b9) + timesStarted) >>> 0;
}

// The world the page starts a run with: its nuclei at rest, each named by its element and a
// running number. The world keeps no record of which molecule an atom came with.
function scenarioOf(message, noiseSeed) {
  const elements = message.numbers.map((number) => SYMBOLS[number]);
  const ids = namesOf(elements);

  const positions = [];
  for (let atom = 0; atom < ids.length; atom++) {
    positions.push([message.positions[3 * atom], message.positions[3 * atom + 1], message.positions[3 * atom + 2]]);
  }

  const params = message.params;
  return {
    format: 'chemsim-scenario/1',
    model: {
      calculator: calculatorOf(message.method, DYNAMICS_SCF_ACCURACY, message.etemp, message.solvent),
      dynamics: {
        integrator: 'BAOAB',
        dt: femtoseconds(params.dt),
        thermostat: params.thermostat ? thermostatOf(params, noiseSeed) : null,
      },
      wall: wallOf(message.wall),
      rng: { algorithm: 'mulberry32' },
    },
    world: {
      time: femtoseconds(0),
      step: 0,
      charge: message.charge,
      unpaired: message.unpaired,
      atoms: ids.map((id, atom) => ({ id, element: elements[atom] })),
      positions: bohr(positions),
      velocities: { unit: 'au', amount: ids.map(() => [0, 0, 0]) },
    },
  };
}

// ---- frames

// The atoms of a frame that are in the world now: their ids, atomic numbers and positions
// (bohr, flat). Their order is the order of the page's scene.
function presentAtoms(frame) {
  const allPositions = inBohr(frame.positions);
  const ids = [];
  const numbers = [];
  const positions = [];
  frame.present.forEach((isPresent, atom) => {
    if (!isPresent) return;
    ids.push(frame.ids[atom]);
    numbers.push(frame.numbers[atom]);
    positions.push(...allPositions[atom]);
  });
  return { ids, numbers, positions: Float64Array.from(positions) };
}

// For every atom of the page's scene, the number of the fragment the engine reads it in
// now. The engine remembers which pairs were bonded a step ago, so a bond that stretches
// near the limit does not come and go from frame to frame.
function fragmentOfEach(ids) {
  const placeOf = new Map();
  ids.forEach((id, place) => placeOf.set(id, place));
  const fragmentOf = new Int32Array(ids.length);
  const fragments = ask({ query: 'fragments' });
  fragments.forEach((fragment, number) => {
    for (const id of fragment.atoms) {
      fragmentOf[placeOf.get(id)] = number;
    }
  });
  return fragmentOf;
}

// The pairs of atoms the engine reads as bonded now, each as the two places of its atoms in
// the page's scene, the lower first.
function bondsOfEach(ids) {
  const placeOf = new Map();
  ids.forEach((id, place) => placeOf.set(id, place));
  const bonds = [];
  for (const [first, second] of ask({ query: 'bonds' })) {
    const places = [placeOf.get(first), placeOf.get(second)];
    bonds.push(places[0] < places[1] ? places : [places[1], places[0]]);
  }
  return bonds;
}

// Which atoms there are, for the page to rebuild its picture of the scene from.
function sceneNow() {
  const world = ask({ query: 'world' });
  return {
    ids: world.atoms.map((atom) => atom.id),
    elements: world.atoms.map((atom) => atom.element),
    charge: world.charge,
    unpaired: world.unpaired,
  };
}

// The numbers every frame carries beside the positions.
function measured(frame) {
  const energy = ask({ query: 'energy' });
  const temperature = ask({ query: 'temperature' });
  return {
    time: inFemtoseconds(frame.at.time),
    steps: frame.at.step,
    epot: inHartree(energy.potential),
    ekin: inHartree(energy.kinetic),
    etot: inHartree(energy.total),
    temperature: inKelvin(temperature),
  };
}

// What the thread of pictures computes the orbitals of a frame from: the frame alone.
function moleculeOf(frame, atoms, positions = atoms.positions) {
  return {
    numbers: atoms.numbers,
    positions,
    charge: frame.charge,
    unpaired: frame.unpaired,
    calculator: frame.calculator,
  };
}

// Sends the world as it stands to the page.
function sendFrame(extra = {}) {
  const frame = must(PERSON, 'frame');
  const atoms = presentAtoms(frame);
  const numbers = measured(frame);
  const fragmentOf = fragmentOfEach(atoms.ids);
  const bonds = bondsOfEach(atoms.ids);
  // The moment of this frame is the last of the film: what was read for the frame serves both.
  putOnFilm(frame, numbers, { fragmentOf, bonds });
  sendFilm();
  const meta = {
    type: 'md-frame',
    session: run.session,
    seq: run.seq,
    running: run.running,
    ...numbers,
    positions: atoms.positions,
    fragmentOf,
    bonds,
    rate: run.rate,
    ...extra,
  };
  if (run.restarted) {
    meta.restarted = run.restarted;
    run.restarted = null;
  }
  meta.replayAhead = run.replayLeft.length;
  if (run.replayEnd) meta.replayEndsAt = inFemtoseconds(run.replayEnd.when.elapsed);
  // What the journal did on the way may have changed what the page's settings show.
  if (run.replayed) {
    meta.world = pageState(run.sceneChanged);
    run.replayed = false;
  }
  // A change in which atoms there are goes with the next frame, whichever sends it.
  if (run.sceneChanged) {
    meta.scene = sceneNow();
    run.sceneChanged = false;
  }
  // Without pictures (the page looks at a past moment) the frame goes out as it is; and so
  // does the frame of a world with no atoms in it, which has no electrons to picture.
  const hasAPicture = run.pictures && atoms.ids.length > 0;
  toPage(meta, hasAPicture ? moleculeOf(frame, atoms) : null);
}

// The run cannot go on: the page is told why. `converged` false: it was the electrons that
// did not converge, which the page explains to the person.
function sendFailure(error, converged = true, extra = {}) {
  run.running = false;
  sendFilm();
  toPage({ type: 'md-frame', session: run.session, seq: run.seq, running: false, error, converged, ...extra });
}

// ---- starting a world

function readTimeStep() {
  const model = ask({ query: 'model' });
  run.timeStepFs = inFemtoseconds(model.dynamics.dt);
  return model;
}

async function startWorld(message) {
  await loadedEngine();
  const seed = message.seed >>> 0;
  const started = {
    session: message.session,
    seq: 0,
    speed: message.speed,
    running: false,
    rate: 0,
    stop: null,
    byAgent: false,
    whole: null,
    timeStepFs: message.params.dt,
    seed,
    thermostatsStarted: 1,
    sceneChanged: false,
    replayLeft: [],
    replayEnd: null,
    replayed: false,
    restarted: null,
    film: newFilm(),
    // false: the page has the picture of the scene the world starts with, and switches the
    // pictures on once the first frame has gone out
    pictures: message.pictures ?? true,
    // the temperature the velocities were last drawn for, K
    thermalizedAt: message.params.temperature,
    // what the pictures of the frames have beside the orbitals: what the page shows
    also: message.also ?? null,
  };
  must(PERSON, 'start', { scenario: scenarioOf(message, thermostatSeed(seed, 0)) });
  run = started;
  // The thermal velocities come from a stream of their own. Nobody asked for them: a world
  // of the page starts with them.
  act(PAGE, { action: 'thermalize', temperature: kelvin(message.params.temperature), seed });
  sendFrame();
}

// ---- letting time pass

// What the engine answered for several runs one after another, as it would have answered
// for one run over all of them.
function joined(whole, reply) {
  if (!whole) return { ...reply };
  const together = { ...reply, from: whole.from, steps: whole.steps + reply.steps, events: [...whole.events, ...reply.events] };
  for (const list of ['applied', 'errors']) {
    const both = [...(whole[list] ?? []), ...(reply[list] ?? [])];
    if (both.length) together[list] = both;
  }
  return together;
}

// One step of the world. Answers null while the run goes on, or why it has come to stand:
//   { why: 'time' }                       the time the run was asked for is up
//   { why: 'paused', on }                 events that pause the run happened
//   { why: 'stalled', error, converged }  the calculator failed on the step
//   { why: 'failed', error }              the run cannot go on
//   { why: 'refused', error }             the engine does not let this run go on as it is
function takeOneStep() {
  const reply = engine.call(PERSON, 'run', { for: femtoseconds(run.timeStepFs) });
  if (isRefusal(reply)) {
    // Nothing was run: the refusal is the whole answer.
    if (!run.whole) run.whole = reply;
    return { why: 'refused', error: reply.error };
  }
  run.whole = joined(run.whole, reply);
  run.film.owed = true;
  noteEvents(reply.events);
  // What a journal that is replayed did on this step, under its authors.
  const applied = reply.applied ?? [];
  if (applied.length) {
    noteDoneByJournal(applied);
    noteReplayed(applied);
  }
  if (run.replayEnd && reply.on?.includes(run.replayEnd.name)) run.replayEnd = null;
  // The engine found the electrons on another solution and started them again: the person
  // is told with the next frame.
  const restarted = reply.events.find((event) => event.type === 'electrons-restarted');
  if (restarted) run.restarted = restarted;

  if (reply.state === 'stalled') {
    const failure = reply.events.find((event) => event.type === 'engine-failed');
    return { why: 'stalled', error: reply.failure, converged: failure ? failure.converged : true };
  }
  if (reply.state === 'failed') return { why: 'failed', error: reply.failure };
  if (reply.state === 'paused') return { why: 'paused', on: reply.on };

  if (run.stop) {
    const elapsedFs = inFemtoseconds(run.whole.at.time) - inFemtoseconds(run.whole.from.time);
    if (elapsedFs >= run.stop.forFs - TIME_SLACK_FS) return { why: 'time' };
  }
  return null;
}

// The journal the world replays has done these entries: they are no longer ahead. What they
// changed in the model the page follows with the next frame, and the atoms of the scene if
// some came or left.
function noteReplayed(applied) {
  run.replayLeft = run.replayLeft.slice(applied.length);
  run.replayed = true;
  // (as the engine names the resolved actions that bring atoms and take them away)
  const changesAtoms = (action) => action.action === 'add_atoms' || action.action === 'remove_atoms';
  const changesTheAtoms = applied.some((entry) => entry.do.some(changesAtoms));
  if (changesTheAtoms) run.sceneChanged = true;
  readTimeStep();
}

// The run has come to stand: the page is told why, with what the engine answered for the
// whole of it.
function sendEnd(ended) {
  const reply = run.whole;
  run.running = false;
  run.stop = null;
  run.whole = null;
  const cannotGoOn = ended.why === 'stalled' || ended.why === 'failed';
  // A person who presses Start on a run the engine refuses has to be told; an agent reads
  // the refusal in its reply.
  const refusedToPerson = ended.why === 'refused' && !run.byAgent;
  if (cannotGoOn || refusedToPerson) {
    sendFailure(ended.error, ended.converged ?? true, { stopped: ended, reply });
    return;
  }
  sendFrame({ stopped: ended, reply });
}

// A person pressed Start or Step. If the run stands paused on an event or stalled on the
// calculator, pressing it is the decision to go on: an agent has to say so itself.
function letItGoOn() {
  const status = ask({ query: 'status' });
  if (status.state === 'paused') must(PERSON, 'resume');
  if (status.state === 'stalled') must(PERSON, 'retry');
}

// The loop that keeps the pace: so many steps, then a frame, then a rest until the next tick.
async function paceLoop() {
  if (looping) return;
  looping = true;
  // Steps owed to the pace and not yet taken.
  let owed = 0;
  let lastTick = performance.now();
  let counted = 0;
  let countedSince = lastTick;

  while (run?.running) {
    const current = run;
    const tickStart = performance.now();
    if (current.speed > 0) {
      // The world advances `speed` fs for every second of the person's time. After a long
      // gap (the tab was hidden) it does not try to catch up.
      const secondsPassed = Math.min(0.1, (tickStart - lastTick) / 1000);
      owed = Math.min(owed + (current.speed / current.timeStepFs) * secondsPassed, 1e4);
    } else {
      owed = Infinity;
    }
    lastTick = tickStart;

    const wanted = Math.floor(owed);
    const film = current.film;
    const timeOfTheTick = TICK - 4;
    // A step goes on the film when reading its moment takes nothing from the run: the run
    // is held back by its pace, and the steps this tick still owes fit into it all the same.
    const hasTimeForAMoment = () => {
      if (current.speed <= 0) return false;
      const spent = performance.now() - tickStart;
      const stepsLeft = wanted - taken;
      return spent + film.msPerMoment + stepsLeft * film.msPerStep < timeOfTheTick;
    };
    let taken = 0;
    let ended = null;
    while (taken < wanted && !ended) {
      // The moment the step before has left, before the world moves on.
      if (film.owed && hasTimeForAMoment()) {
        const readFrom = performance.now();
        putOnFilm();
        film.msPerMoment = meanWith(film.msPerMoment, performance.now() - readFrom);
      }
      const stepFrom = performance.now();
      ended = takeOneStep();
      film.msPerStep = meanWith(film.msPerStep, performance.now() - stepFrom);
      if (!ended || ended.why !== 'refused') taken++;
      const outOfTime = performance.now() - tickStart > timeOfTheTick;
      if (outOfTime) break;
    }
    if (run !== current) break;

    owed = current.speed > 0 ? owed - taken : 0;
    counted += taken;
    if (tickStart - countedSince > 500) {
      current.rate = (counted / (performance.now() - countedSince)) * 1000;
      counted = 0;
      countedSince = performance.now();
    }

    if (ended) {
      sendEnd(ended);
      break;
    }
    if (taken) sendFrame();
    await sleep(Math.max(0, TICK - (performance.now() - tickStart)));
  }
  looping = false;
}

function startRunning(message) {
  run.byAgent = !!message.byAgent;
  run.whole = null;
  run.stop = message.stop ? { forFs: message.stop.for_fs } : null;
  if (!run.byAgent) letItGoOn();
  run.running = true;
  paceLoop();
}

function pause() {
  // A run that was going for an agent ends here, with what was run of it.
  const reply = run.whole;
  const wasGoing = run.running;
  run.running = false;
  run.stop = null;
  run.whole = null;
  sendFrame(wasGoing ? { stopped: { why: 'person' }, reply } : {});
}

function takeSteps(count) {
  run.running = false;
  run.stop = null;
  run.whole = null;
  run.byAgent = false;
  letItGoOn();
  let ended = null;
  for (let taken = 0; taken < count && !ended; taken++) ended = takeOneStep();
  sendEnd(ended ?? { why: 'steps' });
}

// ---- what the page changes in the world

// The world has its thermal velocities from the moment it starts, which is when the scene
// is loaded. A temperature set after that but before time first goes is the temperature
// the run is to start at: the velocities are drawn again for it, from the same seed, and
// the moment at zero on the film is written again with them.
function thermalizeAgainAtZero(params) {
  if (params.temperature === undefined || params.temperature === run.thermalizedAt) return;
  const frame = must(PERSON, 'frame');
  if (frame.at.step !== 0) return;
  act(PAGE, { action: 'thermalize', temperature: kelvin(params.temperature), seed: run.seed });
  run.thermalizedAt = params.temperature;
  putOnFilm();
  sendFilm();
}

// The settings of the dynamics, as the panel has them. Only what differs from the world is
// written into the action.
function applySettings(message) {
  if (message.speed !== undefined) run.speed = message.speed;
  if (message.pictures !== undefined) run.pictures = message.pictures;
  if (message.also !== undefined) run.also = message.also;
  // The world as it stands, for a page that has come back to it; a run that is going sends
  // its frames anyway.
  if (message.frame && !run.running) sendFrame();

  const change = {};
  if (message.params) {
    const params = message.params;
    thermalizeAgainAtZero(params);
    const dynamics = ask({ query: 'model' }).dynamics;
    if (params.dt !== undefined && params.dt !== inFemtoseconds(dynamics.dt)) {
      change.dynamics = { dt: femtoseconds(params.dt) };
    }
    const hasThermostat = !!dynamics.thermostat;
    if (params.thermostat === false) {
      if (hasThermostat) change.thermostat = null;
    } else if (params.temperature !== undefined) {
      if (hasThermostat) {
        change.thermostat = { temperature: kelvin(params.temperature), tau: femtoseconds(params.tau) };
      } else {
        change.thermostat = thermostatOf(params, thermostatSeed(run.seed, run.thermostatsStarted));
        run.thermostatsStarted++;
      }
    }
  }
  const calculatorSettings = {};
  if (message.etemp !== undefined) calculatorSettings.electronic_temperature = kelvin(message.etemp);
  if (message.solvent !== undefined) calculatorSettings.solvent = message.solvent;
  const changesTheCalculator = Object.keys(calculatorSettings).length > 0;
  if (changesTheCalculator) change.calculator = { settings: calculatorSettings };
  if (message.wall !== undefined) change.wall = wallOf(message.wall);
  if (message.unpaired !== undefined) change.world_unpaired = message.unpaired;

  const changesTheWorld = Object.keys(change).length > 0;
  if (!changesTheWorld) return;
  // byPage: the page changes it by a rule of its own (the wall fitted around a molecule
  // that was carried), nobody asked for it.
  act(message.byPage ? PAGE : PERSON, { action: 'set', ...change });
  readTimeStep();
  // What is drawn depends on these: a new frame, unless the loop sends one anyway.
  const changesThePicture = change.calculator || change.world_unpaired !== undefined || change.wall !== undefined;
  if (run.running) return;
  if (changesThePicture) {
    sendFrame();
  } else {
    // What was done goes to the page's journal.
    sendFilm();
  }
}

// The ids of the atoms at these places of the page's scene.
function idsAt(places, atoms) {
  return places.map((place) => atoms.ids[place]);
}

// A molecule moved by hand, from where its nuclei are now.
function shift(message) {
  const atoms = presentAtoms(must(PERSON, 'frame'));
  act(PERSON, { action: 'translate', atoms: idsAt(message.atoms, atoms), by: bohr(message.by) });
  if (!run.running) sendFrame();
}

// A molecule turned by hand about the middle of its nuclei, where they are now.
function turn(message) {
  const atoms = presentAtoms(must(PERSON, 'frame'));
  const center = [0, 0, 0];
  for (const place of message.atoms) {
    for (let axis = 0; axis < 3; axis++) {
      center[axis] += atoms.positions[3 * place + axis] / message.atoms.length;
    }
  }
  const ids = idsAt(message.atoms, atoms);
  act(PERSON, { action: 'rotate', atoms: ids, center: bohr(center), axis: message.axis, angle: radians(message.angle) });
  if (!run.running) sendFrame();
}

// What has flown away leaves the world: the run goes on with the atoms `keep` alone. The
// query `part` says what the leaving atoms take with them: their charge and their unpaired
// electrons, read from where the electrons of the world sit. If what is left cannot be
// computed, the next step says so and the run stalls. It is a rule of the page, and the
// page's own action.
function drop(message) {
  const atoms = presentAtoms(must(PERSON, 'frame'));
  const kept = new Set(message.keep);
  const leaving = atoms.ids.filter((_, place) => !kept.has(place));
  const part = ask({ query: 'part', of: leaving });
  const removal = { action: 'remove', what: leaving, charge: part.charge, unpaired: part.unpaired };
  const done = must(PAGE, 'act', { do: removal });
  noteDone(PAGE, removal, done);
  sendFrame({ kept: message.keep, charge: done.report.world_charge, unpaired: done.report.world_unpaired });
}

// ---- the methods of the engine, called from the page: by an agent (window.chemsim,
// agent.js) or by the person (the actions of the "Selected" block, a molecule added)
// The methods of the engine pass through as they are. What the worker adds is the page's
// side of an action: the picture follows what was done, and the wall grows around a molecule
// that was added beyond it.

// What the page takes over after an agent changed the world: its settings follow the model.
// added: the ids of the atoms that came into the world with the action.
function pageState(sceneChanged, wallGrownTo = null, added = []) {
  const world = ask({ query: 'world' });
  const state = { model: ask({ query: 'model' }), charge: world.charge, unpaired: world.unpaired, scene_changed: sceneChanged };
  if (wallGrownTo !== null) state.wall_grown_to = bohr(wallGrownTo);
  if (added.length) state.added = added;
  return state;
}

// A molecule added beyond the wall would be thrown in by it: the wall grows to hold it, as
// it does when a molecule is carried past it by hand. Journalled as the page's own action.
// Answers the new radius in bohr, or null if the wall holds the atoms as it is.
function holdInWall(ids) {
  const wall = ask({ query: 'model' }).wall;
  if (!wall) return null;
  const center = inBohr(wall.center);
  const atoms = presentAtoms(must(PERSON, 'frame'));
  let farthest = 0;
  atoms.ids.forEach((id, place) => {
    if (!ids.includes(id)) return;
    const distance = Math.hypot(
      atoms.positions[3 * place] - center[0],
      atoms.positions[3 * place + 1] - center[1],
      atoms.positions[3 * place + 2] - center[2],
    );
    farthest = Math.max(farthest, distance);
  });
  if (farthest + 1 <= inBohr(wall.radius)) return null;
  const radius = farthest + 2.5;
  act(PAGE, { action: 'set', wall: { radius: bohr(radius) } });
  return radius;
}

// A point turned about an axis through the origin by an angle (Rodrigues' formula). For the
// picture of a movement only: the world is turned by the engine.
function turned(point, axis, angle) {
  const cosine = Math.cos(angle);
  const sine = Math.sin(angle);
  const along = axis[0] * point[0] + axis[1] * point[1] + axis[2] * point[2];
  const across = [
    axis[1] * point[2] - axis[2] * point[1],
    axis[2] * point[0] - axis[0] * point[2],
    axis[0] * point[1] - axis[1] * point[0],
  ];
  return point.map((part, k) => part * cosine + across[k] * sine + axis[k] * along * (1 - cosine));
}

// Where one resolved action has taken an atom when the fraction `done` of it is shown.
function partlyMoved(action, point, target, done) {
  if (action.action === 'translate') {
    const by = inBohr(action.by);
    return point.map((part, k) => part + done * by[k]);
  }
  if (action.action === 'rotate') {
    const center = inBohr(action.center);
    const fromCenter = point.map((part, k) => part - center[k]);
    const there = turned(fromCenter, action.axis, done * inRadians(action.angle));
    return there.map((part, k) => part + center[k]);
  }
  // set_state with positions: straight to where the atom was put
  return point.map((part, k) => part + done * (target[k] - part));
}

// What an action did, shown as a movement: frames for the picture alone, from where the
// nuclei were to where they are, one resolved action after another, each over `glideMs`.
// The world has changed already; these frames only let a person see how.
async function glide(before, resolved, glideMs) {
  const current = run;
  const moves = resolved.filter((action) => (
    action.action === 'translate' || action.action === 'rotate' || (action.action === 'set_state' && action.positions)
  ));
  if (!moves.length || !glideMs || !run.pictures) return;

  const frame = must(PERSON, 'frame');
  const numbers = measured(frame);
  const atoms = presentAtoms(frame);
  const placeOf = new Map(before.ids.map((id, place) => [id, place]));
  const shown = Float64Array.from(before.positions);

  for (const action of moves) {
    const start = shown.slice();
    const targets = action.action === 'set_state' ? inBohr(action.positions) : null;
    const startedAt = performance.now();
    for (;;) {
      const fraction = Math.min(1, (performance.now() - startedAt) / glideMs);
      const eased = 0.5 - 0.5 * Math.cos(Math.PI * fraction);
      shown.set(start);
      action.atoms.forEach((id, number) => {
        const place = placeOf.get(id);
        const point = [start[3 * place], start[3 * place + 1], start[3 * place + 2]];
        const there = partlyMoved(action, point, targets?.[number], eased);
        shown.set(there, 3 * place);
      });
      if (run !== current) return;
      const meta = {
        type: 'md-frame', session: current.session, seq: current.seq, running: false,
        ...numbers, positions: shown.slice(), rate: current.rate, glide: true,
      };
      toPage(meta, moleculeOf(frame, atoms, shown.slice()));
      if (fraction >= 1) break;
      await sleep(TICK);
    }
  }
}

// An action asked for from the page, by an agent or by the person. Answers what the engine
// answered, and what the page takes over.
async function actFor(caller, methodArguments, glideMs) {
  const before = presentAtoms(must(PERSON, 'frame'));
  const reply = engine.call(caller, 'act', methodArguments);
  if (isRefusal(reply)) return { reply };
  noteDone(caller, methodArguments.do, reply);

  const after = presentAtoms(must(PERSON, 'frame'));
  const sameAtoms = after.ids.join(' ') === before.ids.join(' ');
  let wallGrownTo = null;
  let added = [];
  if (!sameAtoms) {
    added = after.ids.filter((id) => !before.ids.includes(id));
    if (added.length) wallGrownTo = holdInWall(added);
    run.sceneChanged = true;
  } else if (glideMs && !run.running) {
    await glide(before, reply.resolved, glideMs);
  }
  readTimeStep();
  if (!run.running) sendFrame();
  return { reply, page: pageState(!sameAtoms, wallGrownTo, added) };
}

// Another world begins in the run of the page: its film is new. done: what the journal of
// the page lists at its first boundary, as it was asked for. isTheSameAgain: it is the
// world there was, from time zero again.
function beginAnotherWorld(reply, done, isTheSameAgain = false) {
  run.running = false;
  run.stop = null;
  run.whole = null;
  run.sceneChanged = true;
  run.film = newFilm();
  run.film.again = isTheSameAgain;
  for (const one of done) {
    run.film.done.push({ at: reply.at, by: one.by, do: one.do });
  }
  readTimeStep();
  // (another: the atoms of this frame are those of a world the page has not seen)
  sendFrame(isTheSameAgain ? {} : { another: true });
}

// Who a scenario's own building of its world is by, in the journal of the page: the engine
// writes it down so.
const SCENARIO = 'scenario';

// A scenario is loaded, by an agent or by the person (a saved experiment that is opened):
// the world of the page is the one it describes. A scenario that is refused leaves the
// world as it was.
function startScenario(caller, methodArguments) {
  const reply = engine.call(caller, 'start', methodArguments);
  if (isRefusal(reply)) return { reply };
  const scenario = methodArguments.scenario ?? {};
  // What the scenario builds its world with: an agent that loads one wrote it, as it writes
  // actions. And what a journal that the scenario replays did at its first boundary.
  const done = [];
  for (const action of scenario.setup ?? []) {
    done.push({ by: caller === AGENT ? AGENT : SCENARIO, do: action });
  }
  const replayedAtStart = must(caller, 'journal').scenario.replay ?? [];
  for (const entry of replayedAtStart) {
    for (const action of toldBy(entry)) {
      done.push({ by: entry.by, do: action });
    }
  }
  // The rest of that journal is ahead, and the event it ends with.
  const isAhead = (entry) => inFemtoseconds(entry.at) > TIME_SLACK_FS;
  run.replayLeft = (scenario.replay ?? []).filter(isAhead);
  const waitedFor = ask({ query: 'status' }).waiting_for ?? [];
  const end = (scenario.events ?? []).find((event) => event.name === END_OF_THE_JOURNAL);
  run.replayEnd = end && waitedFor.includes(END_OF_THE_JOURNAL) ? end : null;
  run.replayed = false;
  // The temperature the world was given its velocities for is the scenario's business:
  // only a temperature set from here on draws them again (thermalizeAgainAtZero).
  const thermostat = ask({ query: 'model' }).dynamics.thermostat;
  if (thermostat) run.thermalizedAt = inKelvin(thermostat.temperature);
  beginAnotherWorld(reply, done);
  return { reply, page: pageState(true) };
}

// The journal of the world as a scenario, with what the world still has to replay of the
// journal it was loaded with: run again, it does everything that was done and everything
// that was still to be done. It is what the page saves. The page's own method.
function wholeJournal(caller) {
  const reply = engine.call(caller, 'journal', {});
  if (isRefusal(reply)) return { reply };
  const scenario = reply.scenario;
  if (run.replayLeft.length) scenario.replay = [...(scenario.replay ?? []), ...run.replayLeft];
  // The run that the loaded journal tells of ends later than the world stands now.
  if (run.replayEnd) scenario.events = [run.replayEnd];
  return { reply: { scenario } };
}

// The world starts again from time zero as it was set up: with everything that was done to
// it before time first went. The engine's journal is a scenario that does a run again; cut
// off after its first boundary, it is the world at zero. It replays what the actions came
// to, so the world at zero is the same to the last digit, and a run from it goes the same
// way. The journal of the page keeps what it lists of time zero, in the words it was asked
// for with: nothing is told again.
function startAgain() {
  const journal = must(PERSON, 'journal').scenario;
  const atZero = (journal.replay ?? []).filter((entry) => inFemtoseconds(entry.at) === 0);
  const scenario = { ...journal, replay: atZero, events: [] };
  const reply = engine.call(PERSON, 'start', { scenario });
  if (isRefusal(reply)) return { reply };
  // What a journal the world was loaded with still had ahead is not part of how the world
  // was set up.
  run.replayLeft = [];
  run.replayEnd = null;
  beginAnotherWorld(reply, [], true);
  return { reply, page: pageState(true) };
}

async function onApi(message) {
  await initializing;
  // The help, the reference and the list of tools need no world.
  const needsNoWorld = ['help', 'describe', 'tools'].includes(message.method);
  if (needsNoWorld) {
    const door = await loadedEngine();
    // `tools` is not a tool itself: it is the list of them, as the engine's MCP server gives it.
    if (message.method === 'tools') return { reply: door.tools() };
    return { reply: door.call(AGENT, message.method, message.arguments) };
  }
  if (!run || message.session !== run.session) {
    return { reply: { error: 'no run: the scene was changed or reset meanwhile', consequence: 'not_now' } };
  }
  // by: 'person' for what the person does with the page's own controls; else an agent.
  const caller = message.by === 'person' ? PERSON : AGENT;
  switch (message.method) {
    case 'act':
      return actFor(caller, message.arguments, message.glideMs);
    case 'start':
      return startScenario(caller, message.arguments);
    // Not methods of the engine: the page's "Reset", and what the page saves.
    case 'again':
      return startAgain();
    case 'whole_journal':
      return wholeJournal(caller);
    case 'run':
      // Time passes at the page's pace, through its clock: agent.js sends a clock command.
      return { reply: { error: 'run: in the page a run goes through the page\'s clock', consequence: 'mistake' } };
    default:
      return { reply: engine.call(caller, message.method, message.arguments) };
  }
}

// ---- messages

let initializing = Promise.resolve();

async function onMd(message) {
  if (message.cmd === 'init') {
    run = null;
    initializing = startWorld(message);
    return initializing;
  }
  // Commands sent right after 'init' wait for it.
  await initializing;
  if (!run || message.session !== run.session) return;
  // The run, pause or step the next frames answer.
  if (message.seq !== undefined) run.seq = message.seq;

  switch (message.cmd) {
    case 'run': startRunning(message); break;
    case 'pause': pause(); break;
    case 'step': takeSteps(message.n ?? 1); break;
    case 'stop': run.running = false; run = null; break;
    case 'set': applySettings(message); break;
    case 'shift': shift(message); break;
    case 'turn': turn(message); break;
    case 'drop': drop(message); break;
    default: throw new Error(`unknown command "${message.cmd}"`);
  }
}

// ---- pictures of molecules at rest, and relaxations: orders for the threads

// A calculator as a scenario of the engine writes it. methodName: the method, as the engine
// names it (GFN2-xTB when none is said); accuracy: of the electrons, a multiplier of the
// method's own thresholds; etemp: the electronic temperature, K; solvent: the medium, or
// null for vacuum. A method that has no solvent is written without that setting: the engine
// would refuse it.
function calculatorOf(methodName, accuracy, etemp, solvent) {
  const method = methodNamed(methodName);
  const settings = {
    scf_accuracy: accuracy,
    electronic_temperature: kelvin(etemp),
  };
  if (method.hasSolvent) {
    settings.solvent = solvent ?? null;
  }
  return { name: method.name, settings };
}

// The calculator of a molecule at rest, as a frame of the engine would have it: the method
// the page has chosen at its default accuracy, and the electronic temperature and the
// solvent the page has set.
function calculatorAtRest(request) {
  return calculatorOf(request.method, 1, request.etemp, request.solvent);
}

function moleculeAtRest(request) {
  return {
    numbers: request.numbers,
    positions: request.positions,
    charge: request.charge,
    unpaired: request.unpaired ?? null,
  };
}

async function orderPictureAtRest(message) {
  const module = await loadedEngine();
  const calculator = message.calculator ?? calculatorAtRest(message);
  module.orderPicture('at_rest', message.id, moleculeAtRest(message), calculator, FROM_SCRATCH, message.also ?? null);
}

// The number of the editor's relaxation that was ordered last.
let shownRelaxation = null;

function callOffShownRelaxation() {
  if (shownRelaxation === null) return;
  engine?.cancelRelaxation(shownRelaxation);
  shownRelaxation = null;
}

async function orderRelaxation(kind, number, message) {
  const module = await loadedEngine();
  const limits = { largestForce: RELAXED_FORCE, maxSteps: RELAXATION_STEPS };
  if (kind === 'shown') {
    // The editor has one relaxation: a new one takes the place of the one before.
    callOffShownRelaxation();
    shownRelaxation = number;
  }
  module.orderRelaxation(kind, number, moleculeAtRest(message), calculatorAtRest(message), limits);
}

// What went wrong, for the page. A trap of the module (a panic in Rust) stops it for good:
// the world is gone, and the page is told so.
function failureOf(error) {
  const text = String(error?.message ?? error);
  if (error?.trapped) {
    run = null;
    const said = `the engine stopped: ${text}. Press “Reset” to start again.`;
    letGoOfModule(said);
    return { error: said, fatal: true };
  }
  return { error: text };
}

onmessage = ({ data: message }) => {
  if (message.type === 'md') {
    onMd(message).catch((error) => {
      const failure = failureOf(error);
      if (run) run.running = false;
      toPage({ type: 'md-frame', session: message.session, running: false, converged: true, ...failure });
    });
    return;
  }
  if (message.type === 'api') {
    const answer = (result) => postMessage({ type: 'api', id: message.id, ...result });
    onApi(message).then(answer, (error) => {
      const refusal = error instanceof Refused ? error.reply : { error: failureOf(error).error, consequence: 'engine_failed' };
      answer({ reply: refusal });
    });
    return;
  }
  // An order that could not be given is answered as the thread would answer a failure.
  if (message.type === 'compute') {
    orderPictureAtRest(message).catch((error) => {
      const picture = { kind: 'at_rest', number: message.id, ok: false, converged: true, ...failureOf(error) };
      postMessage({ type: 'picture', ...picture });
    });
    return;
  }
  if (message.type === 'relax' && message.cmd === 'stop') {
    callOffShownRelaxation();
    return;
  }
  const isRelaxation = message.type === 'relax' || message.type === 'relax-molecule';
  if (isRelaxation) {
    const kind = message.type === 'relax' ? 'shown' : 'hidden';
    const number = message.type === 'relax' ? message.number : message.id;
    orderRelaxation(kind, number, message).catch((error) => {
      const relaxation = { kind, number, state: 'failed', reached: null, ...failureOf(error) };
      postMessage({ type: 'relaxation', ...relaxation });
    });
  }
};
