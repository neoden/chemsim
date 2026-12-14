# The engine

The engine is the host of one simulated world: it takes a world, steps it, answers questions about it and applies actions to it. It lives in `engine/`, has no DOM, and runs the same in a browser worker and in Node. The format of what it reads and writes is in [`scenario-format.md`](scenario-format.md) and [`scenario.schema.json`](scenario.schema.json).

## Why

The engine exists so that several clients can work on the same simulation at once: the page a person watches, an AI connected to it, a script running a scenario, a pipeline rendering video. They need the same two things from it:

- a serialized way to act on the world: actions, and scenarios made of them;
- a way to observe it that does not depend on looking at a picture: queries, events, frames.

Presentations and videos then need no machinery of their own: they are a recorded sequence of actions with marks in simulated time that a camera track can refer to.

The shape of the observation interface follows from a test of how a language model handles molecular geometry. Given raw coordinates of six BH₃ + NH₃ arrangements, it derived distances and angles correctly but expensively, and predicted the outcome of the dynamics poorly: both arrangements it expected to react bonded in 0 and 1 of 6 runs, because of H···H contacts well inside the van der Waals radii that it read as attraction. The interaction energy between the fragments, a single calculation, identified both failures. So the engine computes the geometry and answers in terms of fragments and relations (distances, axes, contacts, interaction energies, relative motion) rather than world coordinates, and repeated runs with statistics are a basic operation, because a single trajectory says little about whether a reaction happens.

## Principles

**One world, own views.** The world (atoms, their stable names, positions, velocities, random streams, the model, charge, unpaired electrons, the wall) exists once, in the engine, and is the source of truth. Everything about looking at it — the camera, the point it follows, the orbital shown, the cutting plane — belongs to each viewer: the page, an AI with its own snapshots, a video with its camera track. Changing a view is not an action on the world.

**Functions over two states.** The engine is a set of functions over the *world* (`world_state`: the model, the world, and the engine's own data) and the *run* (`run_state`: the program, how far it has got, the events, the journal). The program is the intention of an experiment; the journal is what actually happened; neither is part of the world.

**The step is indivisible.** Everything happens at the boundary between two steps: actions, queries, the program's conditions, taking a frame. A boundary is named by the step number and the world's time.

**Interpretation versus resolution.** Selectors ("the H bonded to N1"), axes ("the lone pair of `nh3`"), conditions ("once N1–B1 is bonded") rely on how the engine reads the world. Every action is first resolved into a form with explicit atoms and numbers, the world changes only by applying that form, and the journal keeps it. A journal therefore replays without interpretation.

**Nothing hidden.** Every number that changes a result is in the scenario. Bond thresholds, the SCF starting guess, the bond detector's memory are the engine's own business and its output, never its input; when it interprets, it names its rule.

**Determinism.** The same scenario, the same parameters, the same journal of live actions and the same build give the same run, to the bit. The pace (pause, speed, steps per frame) and the viewers do not touch it.

## Pieces

```
engine/                             no DOM; node and the browser
  src/
    engine.js     createEngine(): start, make_world, save_world, load_world, step, iterate,
                  observe, intervene, journal, frame; the program; the events
    actions.js    the actions: interpretation into the resolved form, and applying it
    queries.js    the queries: distances, axes, bonds, contacts, interaction, collision, charges...
    select.js     selectors, points, axes
    bonds.js      the bond graph with hysteresis, pieces, compositions, events
    integrate.js  the step: velocity Verlet / BAOAB Langevin, the wall, Maxwell–Boltzmann
    world.js      the world as data: checks of the model, charge and spin; to and from JSON
    params.js     parameters: values, limits, $param substitution
    rng.js        mulberry32 streams
    geometry.js   vectors, rotations, eigenvectors, the best overlay
    units.js      constants and the tables of the elements: masses, radii, valence electrons
    xtb.js        the calculator: GFN2-xTB (axtb compiled to WebAssembly) behind compute()
    xtb-binding.js  the module's interface and the WASI calls it needs
  xtb_wasm.wasm   the module (engine/build.sh builds it from xtb-wasm/ and third_party/axtb,
                  the same file anywhere; xtb_wasm.json records from what)
  cli/scene.mjs   runs a scenario or a study in node and prints what happened
  examples/       scenarios
  tests/          core, schema, boundary (nothing imported from outside engine/, no DOM),
                  module (the module is the one recorded, its sources unchanged since)

app/src/workers/                    the page, not the engine
  worker.js      the loop of a run in the page: around iterate(), at the page's pace
  view-worker.js the picture of a run: the orbitals of its frames, in a thread of its own
  client.js      the page's side of both workers
```

### The calculator

The engine does not compute energies itself. `createEngine({ calculator })` takes a function that makes a calculator: an object with `compute(request) → result`, sync or async:

```
request: { numbers, positions (bohr, flat 3n), charge, unpaired, etemp (K), accuracy,
           forces, orbitals, fresh }
result:  { ok, energy (Eh), forces (Eh/bohr), charges, ..., with orbitals: eps, occ, coeff, shells }
         or { ok: false, converged, error }
```

Behind it is GFN2-xTB from `axtb`, in WebAssembly (`engine/src/xtb.js`); a native build of the same code can stand behind the same interface when large systems or many runs need it (a step of 200 atoms takes 318 ms in WebAssembly, 64 ms natively on 8 threads). The orchestration in JavaScript — the world, actions, events, the program — costs microseconds a step against the milliseconds of the calculation, so it stays in JavaScript.

Each world has calculators of its own, used for different things, because a calculator starts each SCF from the electrons of its previous one and so carries a history:

- **run**: the forces of the steps. Nothing else touches it, so the run's sequence of calculations is the same every time.
- **side**: queries and reports (interaction energies, charges, shaking a molecule on its own). Each query starts from scratch (`fresh`), so answers do not depend on what was asked before, and the run is not touched.
- **view**, made when first needed: the orbitals of frames for drawing.

The run never asks for orbitals. With them axtb diagonalizes in full rather than for the occupied orbitals alone; the result is the same physics but not the same bits, and a run whose steps sometimes asked for orbitals (depending on how fast frames are drawn) would not replay. Asking every step would double its cost (50 atoms: 12 → 24 ms). So orbitals for the picture are a separate calculation at the frame's positions.

## API

```js
import { createEngine } from './engine/src/engine.js';
const engine = createEngine({ calculator: () => createXtbEngine(wasm), build: 'axtb 0.1.2' });
```

All functions that may compute are async. The state is **linear, not immutable**: the calculators keep their SCF guess, so each state is used once; a fork goes through `save_world` → `load_world`, with fresh calculators.

| Function | |
|---|---|
| `start(scenario, params?, { report? })` | → `{ world_state, run_state, warnings }`. Substitutes the parameters (refusing values outside their ranges), checks the model, builds the world (a ready one as it is; otherwise an empty one plus the setup's actions), computes the forces, compares with `meta.check`. The run's journal begins with the building, resolved. |
| `make_world(scenario, params?)` | The world alone. |
| `save_world(world_state, meta?)` | → a scenario with the world and an empty program. |
| `load_world(scenario)` | `make_world` of such a scenario. |
| `step(world_state)` | One step of physics → `{ world_state, events }`, or `{ error }` with the world left at its last boundary. |
| `iterate(world_state, run_state)` | An async generator of boundaries: steps plus the program (below). |
| `observe(world_state, query)` | → `{ at, answer, rule?, ... }` or `{ at, error, candidates? }`. |
| `intervene(world_state, action, by, { run?, report? })` | Applies an action at the current boundary → `{ at, resolved, report }`; with `run`, the resolved form goes into its journal under `by`. |
| `journal(run_state, world_state?)` | → the history as a scenario. |
| `frame(world_state, { orbitals? })` | → `{ at, ids, numbers, positions_bohr, epot_Eh, result? }`: what a viewer needs. |

### iterate and the loop outside

`iterate` takes the current boundary first if the program has not seen it, then steps; on every boundary it takes the steps of the program whose time has come, asks the conditions, checks the end, and yields:

```jsonc
{ "at": { "step": 354, "time_fs": 177 },
  "events":    [{ "at": {...}, "type": "bond-formed", "atoms": ["N1", "B1"] }],
  "triggered": [{ "condition": 0, "began_at": { "step": 154, "time_fs": 77 } }],
  "applied":   [{ "at": {...}, "by": "scenario", "do": { "op": "set", ... } }],
  "errors":    ["..."],            // only when something could not be asked or done
  "done": false, "world_state": ..., "run_state": ... }
```

The program runs inside `iterate`, next to the engine: an action on a condition lands exactly on the boundary where the condition was met, and conditions are function calls, not messages back and forth. Everything that depends on clocks and people is the loop outside:

```js
for await (const b of engine.iterate(world, run)) {
  draw(await engine.frame(b.world_state));
  for (const a of takeQueued()) await engine.intervene(world, a, a.by, { run });   // the page and the AI, at this boundary
  if (paused() || b.triggered.length || b.done) break;                            // a pause is not taking boundaries
  await sleepForSpeed();
}
```

A live session without a scenario is a run with an empty program: it has a journal and no end.

When the calculator fails on a step (the SCF does not converge), the world stays at its last boundary, the boundary reports an `engine-failed` event and `done`; calling `iterate` again tries the same step again, with whatever has been changed meanwhile (a higher electronic temperature, say).

### Queries

A query is an array, `[kind, ...arguments]`; places are selectors, points and axes. The answer is `{ answer, rule?, ... }`, units in the field names.

| Query | Arguments | Answer |
|---|---|---|
| `distance` | point, point | Å |
| `angle` | point, vertex, point | degrees |
| `dihedral` | four points | degrees |
| `axis` | axis, point | the angle between the axis and the direction to the point (two-sided axes: the nearer end) |
| `bond` | atom, atom | whether they are bonded, and `distance_A` |
| `bonds` | — or a selector | pairs of ids |
| `composition` | — | the formulas of the pieces: `"H3N + BH3"` |
| `pieces` | — | each piece: formula and atoms |
| `near` | point, radius Å | atoms within it, with distances |
| `contacts` | — or two sets | the closest non-bonded pairs against the sum of van der Waals radii (`overlap_A`) |
| `interaction` | set, set (default: the rest) | E(A+B) − E(A) − E(B) in kcal/mol, the force along the line of their centres (positive: pushes apart), the charges of the parts |
| `collision` | set, set | distance and closing speed of the centres of mass, kinetic energy of the relative motion (all of it and along the line), impact parameter, 3/2 kT for scale |
| `charges` | selector | Mulliken charges of the whole world |
| `part` | set | charge and unpaired electrons of the set if it were taken away: a hint for `remove` |
| `energy` | — | potential (calculator plus wall), kinetic, total, Eh |
| `temperature` | — | K, over 3N − 3 degrees of freedom |

**Bonds** are judged by the distance against the sum of covalent radii r, with hysteresis so that a stretching bond does not flicker: one forms below max(1.0 Å, 1.2 r) and breaks above max(1.25 Å, 1.45 r); judged afresh (at the start, after atoms were moved by hand) the middle, max(1.05 Å, 1.3 r). B–N forms at 1.86 Å and breaks at 2.25 Å; the adduct has 1.66 Å.

**Events** are what the engine notices on a step: `bond-formed`, `bond-broken` (atoms), `composition` (from, to), `engine-failed` (error). They are output, not a journal: the journal is what was done to the world.

### Actions and their reports

`intervene` takes any action of the format (`add`, `remove`, `place`, `orient`, `push`, `thermalize`, `shake`, `set`, `mark`, or one already resolved) and returns `resolved`, the form that went into the world, and a `report` of what came of it: for placing actions the bonds they made or broke, the closest contacts and the interaction energy with the rest ("placed with a clash" is visible at once); for `push` the relative motion; for `thermalize` the temperature. An action that fails changes nothing.

## State

`world_state` holds what is saved — the model (with the thermostat's `rng_state`), `time_fs`, `charge`, `unpaired`, `atoms` (`id`, `element`), positions `x` and velocities `v` (flat `Float64Array`s, bohr and atomic units), `fragments` — and the engine's own data, which is not: the forces at the current positions, the potential energy, the bond graph with its memory, the masses, every id used so far, the calculators. The step counter starts at 0 for every world, loaded or built.

`run_state` holds the initial model, world (or the resolved building) and parameters; the program; its progress (which steps are done, when each held condition began, the marks); the events; the journal (`{ at, by, do }` and `{ at, by, mark }`); and whether it is done or has failed.

## Reproducibility

- Same scenario, parameters, live actions and build → the same run, to the bit (`engine/tests/core.test.mjs`: two runs; a journal with live actions replayed; frames with orbitals taken between the steps changing nothing).
- After `save_world` → `load_world` the run goes on within the SCF accuracy, not to the bit: the fresh calculator starts its SCF from scratch (10⁻⁷ Å over 50 fs). If that ever matters, the density can go into the saved world.
- Another build or another machine: differences in the last bits, and trajectories part within picoseconds. The energy in `meta.check` shows it at the start. For a video this does not matter (the trajectory is recorded and rendered); to reproduce a failure elsewhere, save the world just before it.

## In the page

The page runs a world in a worker, with the loop around `iterate` there: the pace (fs of simulation per second of wall time), pause, single steps. Everything the page does is an action at the next boundary, journalled as `user`: thermal velocities from the URL's seed; the thermostat, the wall, the time step, the electronic temperature and the spin as `set`; a molecule moved or turned by hand as `translate` or `rotate` of its own atoms; a piece that flew 10 Å away as `remove`, tried first on a copy of the world.

The world's coordinates never move. The page looks at a point of its own — the middle of the nuclei, approached gradually so that a jump becomes a glide — and converts at one place: world minus that point for drawing, plus it for what the hand does. While a molecule is dragged the point stays, so that the picture does not slide away under the cursor; and the run's clock stops until the molecule is let go, since a molecule moved while time runs would be thrown into the others at every movement of the mouse. There is no spring pulling a nucleus towards the cursor: actions on the world are arrangements, rotations, velocities and settings of the model, nothing that acts during a step.

The frames go from the dynamics worker to a second worker, through a channel between them; it computes the orbitals for each and hands the page frames ready to draw. When it falls behind it takes the newest frame and skips the rest, and the run never waits for it; on large molecules the run is faster than when it computed the orbitals itself (ibuprofen 84 steps/s against 73, cholesterol 20 against 16). Messages that must not be lost (an error, a piece left out) travel the same way, so they never overtake older frames. Run, pause and step are numbered, and the page takes "running" or "paused" only from frames that answer the last of them.

## In node

```sh
node engine/cli/scene.mjs engine/examples/bh3-nh3.json          # run the scenario; events, triggers and actions as they happen
node engine/cli/scene.mjs engine/examples/bh3-nh3.json distance=2.8 --ask '["interaction","nh3","bh3"]'
node engine/cli/scene.mjs engine/examples/bh3-nh3.json --journal j.json --save-world w.json
node engine/cli/scene.mjs engine/examples/bh3-nh3.json --study "how often"   # 12 runs: the share that bonded, with its 95 % interval
node engine/tests/core.test.mjs                                    # the engine core
node engine/tests/schema.test.mjs                                  # the schema against the documents the engine reads and writes
node engine/tests/boundary.test.mjs                                # nothing in engine/ imports from outside it; no DOM in its sources
node engine/tests/module.test.mjs                                  # the module is the one built from the sources here
```

The example, BH₃ + NH₃ with the lone pair turned to boron 3.2 Å away, runs 2 ps in 1.5 s; its study "how often" finds the B–N bond in 2 of 12 runs (95 % interval 0.05–0.45).

## Not yet

- Checkpoints: stopping an experiment and going on with the same one, program included.
- Undo: taking back a journal entry by restoring the world saved before it.
- Snapshots for an AI from its own camera, with atom labels; publishing a view and "show me".
- Templates in selectors (SMARTS), parameters that are not numbers (a molecule, an axis, a solvent), a second degree of freedom for `orient` beyond `roll`, relaxing contacts when placing.
- A native calculator behind the same interface, and studies run in parallel processes.
- Video: a trajectory recorded by the engine, rendered frame by frame with a camera track tied to marks.
