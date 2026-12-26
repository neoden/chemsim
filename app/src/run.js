// The run: the page's session of the dynamics in its worker (workers/client.js). Starting it
// from the scene, run, pause and step, the soft wall, the frames as they come and what they
// change in the scene: a fragment that flew away taken out, the atoms an agent added or removed;
// a molecule put somewhere else by hand; what the controls of the dynamics mean for the run.
// The run itself is state.md, part of the world as the page has it. It is there from the
// moment a scene is computed, standing at time zero: what is done to the scene before time
// first goes (a molecule put somewhere else, a setting changed) is done in the engine's
// world, as everything after it. It is null only while there is no scene to run: in the
// molecule editor, or when the scene could not be computed.
import { composition, idsOf } from './scene.js';
import { firstShown } from './orbitals.js';
import { BOHR_ANGSTROM, NUMBERS, VALENCE } from '../engine/src/units.js';
import { inBohr, inFemtoseconds, inKelvin } from './quantities.js';
import { methodNamed } from './methods.js';

// page: state, view, engine; seed (of the run's random streams, or undefined for a new one);
// setStatus(text, error), sceneNote() (what the status line says about the scene), pretty(formula);
// planeRadius() (the radius of the drawn region of the scene at rest), holding() (a molecule is
// being moved by hand: the view keeps still); what the run tells the page: redraw(),
// runChanged() (the run or its settings changed: their panel), chart() (the plot of the energies),
// showFrame(positions, result), select(orbital), info() (the summary), atomsChanged(isAnotherWorld)
// (the atoms of the scene were left out or added and are numbered anew; isAnotherWorld: they
// are those of a world that a scenario described), runStopped();
// fragments() (the fragments the scene is in now: { fragmentOf, count });
// recompute() (the scene from the start), recomputeAt(positions) (the scene, nuclei moved);
// changeMethod(name) (the world begun again, computed by another method);
// startAgain() (the person's "Reset": the world from time zero, as it was set up);
// pictureAlso() (what the pictures of the frames have beside the orbitals: what is shown);
// replayChanged() (how much of a journal the world replays is still ahead has changed).
export function createRun(page) {
  const { state, view, engine, setStatus, sceneNote, pretty } = page;

  const mdParams = () => ({ dt: state.settings.dt, thermostat: state.settings.thermostat, temperature: state.settings.temperature, tau: state.settings.tau });
  let sessions = 0;

  // how far from a point the farthest nucleus is, bohr (positions and point as the view has them)
  function farthest(p, c = [0, 0, 0]) {
    let mr = 0;
    for (let k = 0; k < p.length; k += 3) mr = Math.max(mr, Math.hypot(p[k] - c[0], p[k + 1] - c[1], p[k + 2] - c[2]));
    return mr;
  }
  // where the wall's centre is in the view: in a run it stays in the world while the view follows the nuclei
  const wallInView = () => (state.md ? state.md.wallCenter.map((v, k) => v - state.md.origin[k]) : [0, 0, 0]);
  // The radius of the soft wall for nuclei at p, bohr: the one set by hand, but not inside the
  // nuclei; otherwise just inside what the camera frames for the molecule at rest.
  function wallFor(p) {
    const set = state.settings.wallRadius;
    const far = farthest(p, wallInView());
    return set ? Math.max(set / BOHR_ANGSTROM, far + 0.5) : far + 2.5;
  }
  // what the dynamics is told: the wall in the world's coordinates, or none
  const wallSent = () => (state.settings.wall ? { center: state.md.wallCenter, radius: state.md.wallRadius } : null);
  // the wall of the running session has changed: tell the dynamics, keep the drawn region around it
  function wallChanged() {
    const md = state.md;
    if (md) {
      if (state.settings.wall) md.extent = md.wallRadius + 1;
      engine.md('set', { session: md.session, wall: wallSent() });
    }
    page.runChanged();
    page.redraw();
  }
  // Without the wall a fragment that comes off flies away for good. The view glides after what
  // is left (see viewOf), the camera is not touched, and a fragment that is DROP bohr from
  // everything else is taken out of the run.
  const DROP = 10 / BOHR_ANGSTROM;
  function followFragments(f) {
    const md = state.md;
    md.extent = Math.max(md.extent, 1.3 * (farthest(f.positions) + 1)); // only the region that is drawn; the zoom stays
    if (md.dropping || md.keepAll || !f.result?.coeff) return;
    const m = state.molecule, n = m.numbers.length, p = f.positions, parts = page.fragments();
    if (parts.count < 2) return;
    // fragments closer than DROP to one another stay together; the largest such group is what is kept
    const group = Array.from({ length: parts.count }, (_, k) => k);
    const find = (k) => (group[k] === k ? k : (group[k] = find(group[k])));
    for (let i = 0; i < n; i++) for (let j = 0; j < i; j++) {
      if (parts.fragmentOf[i] !== parts.fragmentOf[j] && Math.hypot(p[3 * i] - p[3 * j], p[3 * i + 1] - p[3 * j + 1], p[3 * i + 2] - p[3 * j + 2]) < DROP) group[find(parts.fragmentOf[i])] = find(parts.fragmentOf[j]);
    }
    const size = new Map();
    for (let i = 0; i < n; i++) size.set(find(parts.fragmentOf[i]), (size.get(find(parts.fragmentOf[i])) ?? 0) + 1);
    if (size.size < 2) return;
    const best = [...size].reduce((a, b) => (b[1] > a[1] ? b : a))[0]; // of equal ones, the one with the first atom
    const keep = [], gone = [];
    for (let i = 0; i < n; i++) (find(parts.fragmentOf[i]) === best ? keep : gone).push(i);
    md.dropping = pretty(composition({ elements: gone.map((i) => m.elements[i]), positions: Float64Array.from(gone.flatMap((i) => [p[3 * i], p[3 * i + 1], p[3 * i + 2]])) }));
    // The engine works out the charge that leaves and the spin of what stays; the frame that
    // answers says what they are.
    engine.md('drop', { session: md.session, keep });
  }

  // the worker has left out what flew away: the scene is now the atoms f.kept
  function applyDrop(f) {
    const m = state.molecule, md = state.md, keep = f.kept;
    const numbers = keep.map((i) => m.numbers[i]);
    const ids = idsOf(m);
    state.molecule = {
      ...m, ids: keep.map((i) => ids[i]), elements: keep.map((i) => m.elements[i]), numbers, positions: f.positions, charge: f.charge,
      electrons: numbers.reduce((e, z) => e + VALENCE[z], 0) - f.charge,
    };
    state.unpaired = f.unpaired;
    state.result = null; // the orbitals of the smaller scene are new ones
    page.atomsChanged();
    setStatus(`${md.dropping} has flown 10 Å away from the rest and is taken out of the scene. “Reset” brings everything back.`);
    md.dropping = null;
  }

  // An agent has added or removed atoms: the scene is now what the world has, in its order, so
  // that the indices the page uses (a molecule moved by hand, a fragment left out) are the world's.
  function applyScene(f) {
    const sc = f.scene, m = state.molecule, md = state.md;
    const numbers = sc.elements.map((el) => NUMBERS[el]);
    state.molecule = {
      ...m, ids: [...sc.ids], elements: [...sc.elements], numbers, positions: f.positions, charge: sc.charge,
      electrons: numbers.reduce((e, z) => e + VALENCE[z], 0) - sc.charge,
    };
    state.unpaired = sc.unpaired;
    state.result = null; // the orbitals of another set of atoms are new ones
    page.atomsChanged(Boolean(f.another));
    md.extent = Math.max(md.extent, 1.3 * (farthest(f.positions) + 1));
  }

  // The world of a run starts with the scene as it is: its coordinates are the scene's, about the
  // centre, and that is where the view looks and the wall stands. The scene has just been
  // computed and is on the screen, so the first frame of the world, which is of the same
  // nuclei, comes without its picture: the pictures are switched on right after it.
  function start() {
    const m = state.molecule, p = m.positions, wallRadius = wallFor(p);
    state.md = {
      session: ++sessions, running: false, wallRadius, wallCenter: [0, 0, 0], origin: [0, 0, 0], extent: wallRadius + 1, planeRadius: page.planeRadius(),
      time: 0, steps: 0, epot: state.result.energy, ekin: 0, etot: state.result.energy, temperature: 0, rate: 0,
    };
    engine.md('init', {
      session: state.md.session, numbers: m.numbers, positions: p, charge: m.charge, unpaired: state.unpaired,
      method: state.settings.method,
      etemp: state.settings.etemp, solvent: state.settings.solvent, params: mdParams(), speed: state.settings.speed, wall: wallSent(),
      also: page.pictureAlso(),
      seed: page.seed ?? (Math.random() * 2 ** 31) | 0,
      pictures: false,
    });
    engine.md('set', { session: state.md.session, pictures: true });
  }

  // The positions of a frame as the view has them: less the point it looks at, the middle of the
  // nuclei, approached gradually so that a jump (a fragment left out, a molecule moved by hand)
  // becomes a glide. While a molecule is being dragged the point stays, so that the picture
  // does not slide away under the cursor; and until time first goes it stays too, so that
  // molecules are put where the person puts them and the rest of the scene does not move.
  // The wall stays where it is in the world and is drawn where it is.
  // timeHasGone: the frame is of a world in which time has gone.
  function viewOf(world, timeHasGone) {
    const md = state.md, n = world.length / 3, target = [0, 0, 0];
    if (page.holding() || !timeHasGone) return Float64Array.from(world, (v, k) => v - md.origin[k % 3]);
    for (let k = 0; k < world.length; k++) target[k % 3] += world[k] / n;
    md.origin = md.origin.map((v, k) => (Math.abs(target[k] - v) < 1e-3 ? target[k] : v + 0.08 * (target[k] - v)));
    return Float64Array.from(world, (v, k) => v - md.origin[k % 3]);
  }

  // run, pause and step are numbered: a frame tells whether the run goes on only once it
  // answers the last of them (frames made before it are still on their way)
  function command(cmd, data = {}) {
    if (!state.md) start();
    const md = state.md, clock = cmd === 'run' || cmd === 'pause' || cmd === 'step';
    if (clock) md.seq = (md.seq ?? 0) + 1;
    engine.md(cmd, { session: md.session, ...(clock ? { seq: md.seq } : {}), ...data });
    if (clock) { md.running = cmd === 'run'; setStatus(sceneNote()); page.runChanged(); }
    // whose run it is: an agent's goes on while the person looks back along the film
    if (clock) md.byAgent = cmd === 'run' && Boolean(data.byAgent);
  }

  function stop() {
    if (!state.md) return;
    engine.md('stop', { session: state.md.session });
    state.md = null;
    page.runStopped(); // an agent waiting for it waits no more, the view looks at the middle of the scene again
  }

  function onFrame(f) {
    const md = state.md;
    if (f.fatal) { setStatus(f.error, true); if (md) md.running = false; page.runChanged(); return; }
    if (!md || f.session !== md.session) return;
    // a frame made before the last run, pause or step does not say whether the run goes on
    const running = f.error || f.seq === (md.seq ?? 0) ? f.running : md.running, changed = running !== md.running;
    md.running = running;
    if (f.error) {
      if (md.dropping) { md.dropping = null; md.keepAll = true; } // what is left cannot be solved alone: nothing is taken out in this run
      setStatus(f.converged === false
        ? `The electronic problem did not converge (${f.error}). The dynamics has been stopped: it cannot go on with unconverged forces. This usually means that atoms came too close together or that an occupied and an empty level have almost the same energy. Raise the electronic temperature in the settings of the run (to 1500–3000 K, say) and press “Start” again, or press “Reset”.`
        : `Calculation error: ${f.error}. The dynamics has been stopped.`, true);
      page.runChanged();
      return;
    }
    if (f.restarted) {
      const off = Math.abs(f.restarted.jump.amount).toFixed(0);
      const when = f.restarted.at.time.amount.toFixed(1);
      setStatus(`At ${when} fs the calculation of the electrons had gone over to another solution: the energy was ${off} kcal/mol from what the forces say. It was started again from scratch and the run goes on, but what ran just before this may be wrong.`, true);
    }
    // A world that is back at time zero ("Reset") is looked at from where it was looked at
    // there: the point the view looks at has followed the run since.
    if (f.steps === 0 && md.steps > 0 && md.originAtZero) md.origin = [...md.originAtZero];
    if (f.steps === 0) md.originAtZero = [...md.origin];
    if (f.positions) f.positions = viewOf(f.positions, f.steps > 0);
    // What fragments the atoms of this frame are in, as the engine reads them. It is taken
    // before the atoms of the scene change, so that the two never disagree on how many
    // atoms there are.
    if (f.fragmentOf) md.fragmentOf = f.fragmentOf;
    if (f.bonds) md.bonds = f.bonds;
    if (f.kept) applyDrop(f);
    if (f.scene) applyScene(f);
    // What a journal that the world replays did on the way: the settings follow it.
    if (f.world) follow(f.world);
    Object.assign(md, { time: f.time, steps: f.steps, epot: f.epot, ekin: f.ekin, etot: f.etot, temperature: f.temperature, rate: f.rate });
    takeReplay(f);
    page.chart();
    // While a journal is replayed, what leaves the world leaves it by the journal.
    if (!state.settings.wall && !md.replay) followFragments(f);
    // While a molecule is held the page has its nuclei where the hand put them: a frame of
    // the world, which does not know of it yet, does not put them back.
    if (f.result?.coeff && !held) { f.result.ms = 0; page.showFrame(f.positions, f.result); }
    // (a frame that came without its picture, while the page looks back, has no levels to choose from)
    if (f.kept || f.scene) { if (state.result) page.select(firstShown(state.result)); page.runChanged(); }
    page.info();
    if (changed) page.runChanged();
    state.frames++;
    page.redraw();
  }

  // What is still ahead of a journal that the world replays (a saved experiment that was
  // opened): md.replay is { ahead, endsAt, ended }, or null when nothing is. ahead: how many
  // of its actions are still to be done; endsAt: the time, fs, at which the run it tells of
  // ends, or null once the world is past it; ended: the run has just come to that end.
  function takeReplay(f) {
    const md = state.md;
    const before = md.replay;
    const ahead = f.replayAhead ?? 0;
    const endsAt = f.replayEndsAt ?? null;
    const isReplaying = ahead > 0 || endsAt !== null;
    const ended = Boolean(before) && !isReplaying;
    md.replay = isReplaying ? { ahead, endsAt } : null;
    const changed = (before?.ahead ?? 0) !== ahead || (before?.endsAt ?? null) !== endsAt;
    if (changed) page.replayChanged(ended);
  }

  // What the controls of the dynamics do to the run (the panel is ui/dynamics.js)
  const sendParams = () => { if (state.md) engine.md('set', { session: state.md.session, params: mdParams() }); };
  const controls = {
    toggle: () => command(state.md?.running ? 'pause' : 'run'),
    step: () => command('step'),
    reset: () => page.startAgain(),
    set(key, v) {
      // A world keeps the method it was begun with: another method is another world of
      // the same atoms (main.js, changeMethod).
      if (key === 'method') {
        page.changeMethod(v);
        return;
      }
      state.settings[key] = v;
      page.runChanged();
      if (key === 'speed') { if (state.md) engine.md('set', { session: state.md.session, speed: v }); return; }
      if (key !== 'etemp' && key !== 'solvent') return sendParams();
      // the electronic temperature and the solvent are the calculator's: they also change the
      // static picture
      if (state.md) engine.md('set', { session: state.md.session, [key]: v });
      else page.recompute();
      if (key === 'solvent') page.info();
    },
    wall(on) {
      state.settings.wall = on;
      // put back about where the view looks, around fragments that have gone far: the wall must not
      // slam them inwards
      if (state.md && on) {
        state.md.wallCenter = [...state.md.origin];
        state.md.wallRadius = Math.max(state.md.wallRadius, farthest(state.molecule.positions) + 2.5);
      }
      wallChanged();
    },
    // angstrom, or null when what was typed is not a radius
    wallRadius(r) {
      if (r !== null) {
        state.settings.wallRadius = r;
        if (state.md) state.md.wallRadius = wallFor(state.molecule.positions);
        // a wall asked for is a wall to be seen: the camera backs away until its circle is in the picture
        const R = state.md ? state.md.wallRadius : wallFor(state.molecule.positions);
        view.camera.distance = Math.max(view.camera.distance, 2.6 * R);
      }
      wallChanged();
    },
    wallRadiusNow: () => (state.md ? state.md.wallRadius : wallFor(state.molecule.positions)),
    unpaired(n) {
      state.unpaired = n;
      // the running session goes on with the new spin state, from the same nuclei
      if (state.md) engine.md('set', { session: state.md.session, unpaired: n });
      else page.recomputeAt(state.molecule.positions);
      page.info();
    },
  };

  // ---- what was done to the world through the engine's own methods (workers/client.js,
  // call): by the person with the actions of the page, or by an agent

  // The page follows what an action or another world changed: the model into its settings
  // and controls. followed: what the worker answered beside the engine's reply,
  // { model, charge, unpaired, scene_changed }.
  function follow({ model, charge, unpaired, scene_changed: sceneChanged }) {
    const settings = state.settings;
    const md = state.md;
    const dynamics = model.dynamics;
    const thermostat = dynamics.thermostat;
    settings.dt = inFemtoseconds(dynamics.dt);
    settings.thermostat = Boolean(thermostat);
    if (thermostat) {
      settings.temperature = inKelvin(thermostat.temperature);
      settings.tau = inFemtoseconds(thermostat.tau);
    }
    const electronicTemperature = model.calculator.settings.electronic_temperature;
    if (electronicTemperature) settings.etemp = inKelvin(electronicTemperature);
    settings.solvent = model.calculator.settings.solvent ?? null;
    settings.method = methodNamed(model.calculator.name).name;
    settings.wall = Boolean(model.wall);
    if (model.wall && md) {
      md.wallRadius = inBohr(model.wall.radius);
      md.wallCenter = [...inBohr(model.wall.center)];
      md.extent = Math.max(md.extent, md.wallRadius + 1);
    }
    // A new set of atoms comes with its frame (applyScene), with its charge and spin.
    if (!sceneChanged) {
      state.unpaired = unpaired;
      const molecule = state.molecule;
      if (charge !== molecule.charge) {
        state.molecule = { ...molecule, charge, electrons: molecule.electrons + molecule.charge - charge };
      }
    }
    page.runChanged();
    page.redraw();
  }

  // An action of the person, as the engine's `act` takes it in `do`. The page reads no
  // report, so none is worked out. glideMs: an action that moves atoms is shown as a
  // movement that takes this long. Resolves with what the engine answered: a refusal has
  // `error`, in the engine's words. followed: what the worker told of the world after it
  // (see follow), with `added`, the ids of the atoms the action brought.
  async function act(action, glideMs = 0) {
    const md = state.md;
    if (!md) return { reply: { error: 'there is no world to act on' }, followed: null };
    const answer = await engine.call(md.session, 'act', { do: action, report: false }, { glideMs, by: 'person' });
    if (answer.page && state.md === md) follow(answer.page);
    return { reply: answer.reply, followed: answer.page ?? null };
  }

  // The world from time zero again, as it was set up: with everything that was done to it
  // before time first went (workers/worker.js, startAgain). Resolves with what the engine
  // answered.
  async function again() {
    const md = state.md;
    if (!md) return { error: 'there is no world to start again' };
    const answer = await engine.call(md.session, 'again', {}, { by: 'person' });
    if (answer.page && state.md === md) {
      md.running = false;
      md.keepAll = false;
      // (what a journal still had ahead is not part of how the world was set up)
      md.replay = null;
      follow(answer.page);
    }
    return answer.reply;
  }

  // Another world in the place of this one: the one a scenario describes (a saved
  // experiment). Resolves with what the engine answered; a scenario that is refused leaves
  // the world as it was.
  async function open(scenario) {
    const md = state.md;
    if (!md) return { error: 'there is no world to put it in the place of' };
    const answer = await engine.call(md.session, 'start', { scenario }, { by: 'person' });
    if (answer.page && state.md === md) {
      md.running = false;
      md.keepAll = false;
      md.replay = null;
      // The new world is looked at about its own middle.
      md.origin = [0, 0, 0];
      md.originAtZero = null;
      follow(answer.page);
    }
    return answer.reply;
  }

  // The journal of the world as a scenario of the engine, with what the world still has to
  // replay (workers/worker.js, wholeJournal): { scenario }, or a refusal with `error`.
  async function wholeJournal() {
    const md = state.md;
    if (!md) return { error: 'there is no world to save' };
    const answer = await engine.call(md.session, 'whole_journal', {}, { by: 'person' });
    return answer.reply;
  }

  // The world as it stands now, as a scenario of the engine that begins from it (the
  // engine's `save_world`): { scenario }, or a refusal with `error`. Nothing of how the
  // world got here is in it.
  async function worldNow() {
    const md = state.md;
    if (!md) return { error: 'there is no world to write down' };
    const answer = await engine.call(md.session, 'save_world', {}, { by: 'person' });
    return answer.reply;
  }

  // A molecule carried by hand. While it is held, the page moves it by itself: the scene is
  // computed with its nuclei where the hand has them (time stands meanwhile), and the world
  // of the engine is not touched. When it is let go, the engine is told once what was done
  // with it. So one carrying is one action in the engine's journal, not one for every
  // movement of the pointer.
  //   wallRadius   the radius of the wall the engine has, bohr
  let held = null;

  // Whether the nuclei at these positions are all in sight.
  function inSight(positions) {
    for (let k = 0; k < positions.length; k += 3) {
      if (Math.hypot(positions[k], positions[k + 1], positions[k + 2]) > 16) return false;
    }
    return true;
  }

  // The molecule is held at these positions (of all nuclei, as the page sees them). Answers
  // false if that would be out of sight: then nothing is moved.
  function hold(positions) {
    if (!inSight(positions)) return false;
    const md = state.md;
    if (md) {
      if (!held) held = { wallRadius: md.wallRadius };
      // Until time first goes the wall is fitted to where the molecules are put, as it is
      // to a scene that is loaded; later it only grows.
      md.wallRadius = md.steps === 0 ? wallFor(positions) : Math.max(md.wallRadius, wallFor(positions));
      md.extent = md.steps === 0 ? md.wallRadius + 1 : Math.max(md.extent, md.wallRadius + 1);
    }
    page.recomputeAt(positions);
    return true;
  }

  // The molecule is let go. change: what was done with it since it was taken, for the
  // engine: { cmd: 'shift', atoms, by } or { cmd: 'turn', atoms, axis, angle } of a molecule
  // carried by the pointer; { do: action } for an action of the engine that says it (a
  // molecule placed with a slider); or null if it was not moved.
  function letGo(change) {
    const md = state.md;
    const wasHeld = held;
    held = null;
    if (!md || !change) return;
    // (the wall follows by the page's own rule: nobody asked for it)
    const wallMoved = wasHeld && wasHeld.wallRadius !== md.wallRadius;
    if (wallMoved && state.settings.wall) {
      engine.md('set', { session: md.session, wall: wallSent(), byPage: true });
    }
    if (change.do) act(change.do);
    else engine.md(change.cmd, { session: md.session, ...change });
    page.redraw();
  }

  return { start, command, stop, hold, letGo, act, again, open, wholeJournal, worldNow, follow, onFrame, controls, wallFor, wallInView };
}
