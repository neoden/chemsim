// The run: the page's session of the dynamics in its worker (workers/client.js). Starting it
// from the scene, run, pause and step, the soft wall, the frames as they come and what they
// change in the scene: a piece that flew away taken out, the atoms an agent added or removed;
// a molecule put somewhere else by hand; what the controls of the dynamics mean for the run.
// The run itself is state.md, part of the world as the page has it (null while nothing runs).
import { pieces, composition } from './scene.js';
import { firstShown, overlapMatrix } from './orbitals.js';
import { BOHR_ANGSTROM, NUMBERS, VALENCE } from '../engine/src/units.js';

// page: state, view, engine; seed (of the run's random streams, or undefined for a new one);
// setStatus(text, error), sceneNote() (what the status line says about the scene), pretty(formula);
// planeRadius() (the radius of the drawn region of the scene at rest), holding() (a molecule is
// being moved by hand: the view keeps still); what the run tells the page: redraw(),
// runChanged() (the run or its settings changed: their panel), chart(history) (the energies),
// showFrame(positions, result), select(orbital), info() (the summary), atomsChanged(twoFragments)
// (the atoms of the scene were left out or added and are numbered anew), runStopped();
// recompute() (the scene from the start), recomputeAt(positions) (the scene, nuclei moved).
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
  // Without the wall a piece that comes off flies away for good. The view glides after what is
  // left (see viewOf), the camera is not touched, and a piece that is DROP bohr from everything
  // else is taken out of the run.
  const DROP = 10 / BOHR_ANGSTROM;
  function followPieces(f) {
    const md = state.md;
    md.extent = Math.max(md.extent, 1.3 * (farthest(f.positions) + 1)); // only the region that is drawn; the zoom stays
    if (md.dropping || md.keepAll || !f.result?.coeff) return;
    const m = state.molecule, n = m.numbers.length, p = f.positions, parts = pieces({ ...m, positions: p });
    if (parts.count < 2) return;
    // pieces closer than DROP to one another stay together; the largest such group is what is kept
    const group = Array.from({ length: parts.count }, (_, k) => k);
    const find = (k) => (group[k] === k ? k : (group[k] = find(group[k])));
    for (let i = 0; i < n; i++) for (let j = 0; j < i; j++) {
      if (parts.piece[i] !== parts.piece[j] && Math.hypot(p[3 * i] - p[3 * j], p[3 * i + 1] - p[3 * j + 1], p[3 * i + 2] - p[3 * j + 2]) < DROP) group[find(parts.piece[i])] = find(parts.piece[j]);
    }
    const size = new Map();
    for (let i = 0; i < n; i++) size.set(find(parts.piece[i]), (size.get(find(parts.piece[i])) ?? 0) + 1);
    if (size.size < 2) return;
    const best = [...size].reduce((a, b) => (b[1] > a[1] ? b : a))[0]; // of equal ones, the one with the first atom
    const keep = [], gone = [];
    for (let i = 0; i < n; i++) (find(parts.piece[i]) === best ? keep : gone).push(i);
    // The charge that leaves: the electrons the engine counts on those atoms, to a whole number.
    // The unpaired electrons that stay: the spin the orbitals put on the atoms kept, to the
    // nearest number of the right parity.
    const r = f.result, charge = m.charge - Math.round(gone.reduce((q, i) => q + r.charges[i], 0));
    const electrons = keep.reduce((e, i) => e + VALENCE[m.numbers[i]], 0) - charge;
    let spin = 0;
    if (state.unpaired) {
      const S = overlapMatrix(r.shells, p), stays = new Uint8Array(n), atomOf = [];
      for (const i of keep) stays[i] = 1;
      for (const sh of r.shells) for (let k = 0; k < 2 * sh.l + 1; k++) atomOf.push(sh.atom);
      for (let o = 0; o < r.nmo; o++) {
        const w = 2 * r.occAlpha[o] - r.occ[o];
        if (Math.abs(w) < 1e-9) continue;
        for (let i = 0; i < r.nao; i++) {
          if (!stays[atomOf[i]]) continue;
          let t = 0;
          for (let j = 0; j < r.nao; j++) t += S[i * r.nao + j] * r.coeff[o * r.nao + j];
          spin += w * r.coeff[o * r.nao + i] * t;
        }
      }
    }
    let unpaired = electrons % 2;
    while (unpaired + 2 <= electrons && Math.abs(unpaired + 2 - Math.abs(spin)) < Math.abs(unpaired - Math.abs(spin))) unpaired += 2;
    md.dropping = pretty(composition({ elements: gone.map((i) => m.elements[i]), positions: Float64Array.from(gone.flatMap((i) => [p[3 * i], p[3 * i + 1], p[3 * i + 2]])) }));
    engine.md('drop', { session: md.session, keep, charge, unpaired });
  }

  // the worker has left out what flew away: the scene is now the atoms f.kept
  function applyDrop(f) {
    const m = state.molecule, md = state.md, keep = f.kept, fragments = Uint8Array.from(keep, (i) => m.fragments[i]);
    const two = fragments.includes(0) && fragments.includes(1), numbers = keep.map((i) => m.numbers[i]);
    state.molecule = {
      ...m, elements: keep.map((i) => m.elements[i]), numbers, positions: f.positions, charge: f.charge,
      fragments: two ? fragments : new Uint8Array(keep.length), nFragments: two ? 2 : 1, parts: two ? m.parts : [m.parts?.[fragments[0]] ?? 'molecule'],
      electrons: numbers.reduce((e, z) => e + VALENCE[z], 0) - f.charge,
    };
    state.unpaired = f.unpaired;
    state.result = null; // the orbitals of the smaller scene are new ones
    for (const k of ['t', 'etot', 'epot']) md.history[k] = []; // its energy is another energy
    page.atomsChanged(two);
    setStatus(`${md.dropping} has flown 10 Å away from the rest and is taken out of the scene. “Reset” brings everything back.`);
    md.dropping = null;
  }

  // An agent has added or removed atoms: the scene is now what the world has, in its order, so
  // that the indices the page uses (a molecule moved by hand, a piece left out) are the world's.
  // Two fragments are drawn in two colours where they overlap; one, or more than two, in one.
  function applyScene(f) {
    const sc = f.scene, m = state.molecule, md = state.md, n = sc.ids.length;
    const index = new Map(sc.ids.map((id, i) => [id, i])), frag = new Int32Array(n).fill(-1);
    const live = sc.fragments.filter((fr) => fr.atoms.some((id) => index.has(id)));
    live.forEach((fr, k) => { for (const id of fr.atoms) if (index.has(id) && frag[index.get(id)] < 0) frag[index.get(id)] = k; });
    const two = live.length === 2, numbers = sc.elements.map((el) => NUMBERS[el]);
    state.molecule = {
      ...m, elements: [...sc.elements], numbers, positions: f.positions, charge: sc.charge,
      fragments: two ? Uint8Array.from(frag, (k) => (k === 1 ? 1 : 0)) : new Uint8Array(n), nFragments: two ? 2 : 1, parts: live.map((fr) => fr.name),
      electrons: numbers.reduce((e, z) => e + VALENCE[z], 0) - sc.charge,
    };
    state.unpaired = sc.unpaired;
    state.result = null; // the orbitals of another set of atoms are new ones
    for (const k of ['t', 'etot', 'epot']) md.history[k] = []; // its energy is another energy
    page.atomsChanged(two);
    md.extent = Math.max(md.extent, 1.3 * (farthest(f.positions) + 1));
  }

  // The world of a run starts with the scene as it is: its coordinates are the scene's, about the
  // centre, and that is where the view looks and the wall stands.
  function start() {
    const m = state.molecule, p = m.positions, wallRadius = wallFor(p);
    state.md = {
      session: ++sessions, running: false, wallRadius, wallCenter: [0, 0, 0], origin: [0, 0, 0], extent: wallRadius + 1, planeRadius: page.planeRadius(),
      time: 0, steps: 0, epot: state.result.energy, ekin: 0, etot: state.result.energy, temperature: 0, rate: 0,
      history: { t: [], etot: [], epot: [] },
    };
    engine.md('init', {
      session: state.md.session, numbers: m.numbers, positions: p, charge: m.charge, unpaired: state.unpaired,
      fragments: Array.from(m.fragments), names: m.parts ?? ['molecule'],
      etemp: state.settings.etemp, params: mdParams(), speed: state.settings.speed, wall: wallSent(),
      seed: page.seed ?? (Math.random() * 2 ** 31) | 0,
    });
  }

  // The positions of a frame as the view has them: less the point it looks at, the middle of the
  // nuclei, approached gradually so that a jump (a piece left out, a molecule moved by hand)
  // becomes a glide. While a molecule is being dragged the point stays, so that the picture
  // does not slide away under the cursor. The wall stays where it is in the world and is drawn
  // where it is.
  function viewOf(world) {
    const md = state.md, n = world.length / 3, target = [0, 0, 0];
    if (page.holding()) return Float64Array.from(world, (v, k) => v - md.origin[k % 3]);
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
        ? `The electronic problem did not converge (${f.error}). The dynamics has been stopped: it cannot go on with unconverged forces. This usually means that atoms came too close together or that an occupied and an empty level have almost the same energy. Raise the electronic temperature under “Settings” (to 1500–3000 K, say) and press “Start” again, or press “Reset”.`
        : `Calculation error: ${f.error}. The dynamics has been stopped.`, true);
      page.runChanged();
      return;
    }
    if (f.positions) f.positions = viewOf(f.positions);
    if (f.kept) applyDrop(f);
    if (f.scene) applyScene(f);
    Object.assign(md, { time: f.time, steps: f.steps, epot: f.epot, ekin: f.ekin, etot: f.etot, temperature: f.temperature, rate: f.rate });
    const hist = md.history;
    if (!hist.t.length || f.time > hist.t[hist.t.length - 1]) {
      hist.t.push(f.time); hist.etot.push(f.etot); hist.epot.push(f.epot);
      if (hist.t.length > 1500) for (const k of ['t', 'etot', 'epot']) hist[k] = hist[k].filter((_, i) => i % 2 === 0); // keep it light
    }
    page.chart(hist);
    if (!state.settings.wall) followPieces(f);
    if (f.result?.coeff) { f.result.ms = 0; page.showFrame(f.positions, f.result); }
    if (f.kept || f.scene) { page.select(firstShown(state.result)); page.runChanged(); }
    page.info();
    if (changed) page.runChanged();
    state.frames++;
    page.redraw();
  }

  // What the controls of the dynamics do to the run (the panel is ui/dynamics.js)
  const sendParams = () => { if (state.md) engine.md('set', { session: state.md.session, params: mdParams() }); };
  const controls = {
    toggle: () => command(state.md?.running ? 'pause' : 'run'),
    step: () => command('step'),
    reset: () => { stop(); page.recompute(); },
    set(key, v) {
      state.settings[key] = v;
      page.runChanged();
      if (key === 'speed') { if (state.md) engine.md('set', { session: state.md.session, speed: v }); return; }
      if (key !== 'etemp') return sendParams();
      // the electronic temperature also changes the static picture
      if (state.md) engine.md('set', { session: state.md.session, etemp: v }); else page.recompute();
    },
    wall(on) {
      state.settings.wall = on;
      // put back about where the view looks, around pieces that have gone far: the wall must not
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
    wallShown: () => { page.redraw(); }, // the wall is shown while the settings are open
    unpaired(n) {
      state.unpaired = n;
      // the running session goes on with the new spin state, from the same nuclei
      if (state.md) engine.md('set', { session: state.md.session, unpaired: n });
      else page.recomputeAt(state.molecule.positions);
      page.info();
    },
  };

  // A molecule put somewhere else by hand: positions are where its nuclei go as the page sees
  // them now. In a run the dynamics is told what to do, not where to put them (shift by, turn
  // by), since the run has gone on since the frame on the screen: the change applies to the
  // nuclei where they are by then, and the other molecules are left alone.
  function place(positions, change) {
    for (let k = 0; k < positions.length; k += 3) if (Math.hypot(positions[k], positions[k + 1], positions[k + 2]) > 16) return; // not out of sight
    if (!state.md) return page.recomputeAt(positions);
    const md = state.md, R = Math.max(md.wallRadius, wallFor(positions));
    state.molecule = { ...state.molecule, positions };
    if (R !== md.wallRadius) { md.wallRadius = R; if (state.settings.wall) engine.md('set', { session: md.session, wall: wallSent() }); }
    md.extent = Math.max(md.extent, md.wallRadius + 1);
    engine.md(change.cmd, { session: md.session, ...change });
    page.redraw();
  }

  return { start, command, stop, place, onFrame, controls, wallFor, wallInView };
}
