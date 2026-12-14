# Scenario format, `chemsim-scenario/1`

A scenario is a self-contained JSON document that describes an experiment: the model of the world, its parameters, how the world at time 0 is built (or the world itself), and the program of what happens after. The structure is defined by [`scenario.schema.json`](scenario.schema.json) (JSON Schema, draft 2020-12). This document is the meaning the schema cannot carry. How the engine that runs scenarios is built is in [`engine.md`](engine.md).

The same format serves three purposes:

- **a scenario** written by a person, an AI or a tool: parameters, molecules, setup, program, studies;
- **a saved world** (`save_world`): a ready world and an empty program, to hand a state to someone else or to start from it again;
- **a journal** (`journal`): the world a run began with and every action applied since, resolved, at its time. It replays the run exactly.

The format is a contract between programs, not something to be written by hand, but its structure decides what can be said, so it is kept small and explicit.

## Principles

**Everything is explicit, nothing comes from outside.** A scenario carries the geometry of every molecule, every setting of the model, every seed. There are no defaults that change the result and no links to libraries. A molecule library, SMILES, PubChem, the editor are tools that *paste* a molecule into a scenario; after that the geometry is data, and where it came from is a note (`source`).

**What the world is, and what is an interpretation of it.** The world is the nuclei (elements, positions, velocities), the number of electrons (through the charge of the whole world), the number of unpaired electrons, the time, the state of the random streams, and the names. Bonds, molecules, charges of atoms or fragments, axes, "is there a bond between N1 and B1" are interpretations: the engine answers them by its own rules and says which. Interpretations are never input: bond thresholds, events, the SCF starting guess are not part of a scenario.

**The program may rely on interpretations; the journal may not.** Selectors, axes and conditions ask the engine ("the H bonded to N1", "the lone pair of `nh3`", "once N1–B1 is bonded"). That is fine for a program: it is an intention. The journal keeps every action *resolved* to explicit atoms and numbers, so a journal replays a run without asking the engine anything.

## Document

| Field | |
|---|---|
| `format` | `"chemsim-scenario/1"`. It fixes the meaning of actions, axes and selectors. |
| `parameters` | Named values with units and limits. |
| `model` | The physics. |
| `molecules` + `setup` | The molecules (in their own coordinates, Å) and the actions that build the world at time 0. |
| `world` | Or: a ready world (bohr, atomic units). A scenario has either `world` or `molecules`/`setup`, never both. |
| `program` | What happens after the start. |
| `studies` | How to go through the space of parameters and what to measure. Optional. |
| `meta` | For people and tools. The engine reads only `meta.check`. |

## Units and names

Every number with a unit has the unit in its field name: `_A` (ångström), `_bohr`, `_fs`, `_K`, `_au` (atomic units of velocity), `_Eh` (hartree), `_kcal_mol`, `_rad`, `_deg`. A field without a unit suffix is dimensionless or a count.

Two length units on purpose:

- **Molecules are in ångström.** They are the author's data: from a library, from the editor. Building from them is deterministic, since the conversion to bohr is done once and always the same way.
- **A ready world is in bohr and atomic units.** It must load to the bit, and Å → bohr → Å does not give back the same bits. So it is kept in the units the engine computes in.

JSON numbers keep doubles exactly (when written by `JSON.stringify` and read by `JSON.parse`), which is what makes a saved world exact.

## Parameters

```json
"distance":        { "value": 3.2, "unit": "A", "range": [2.6, 4.0], "about": "B to N along the lone pair of NH3" },
"seed_velocities": { "value": 7, "kind": "seed", "about": "thermal velocities at the start" }
```

- A numeric parameter has a `value` and usually a `range`: the limits within which the scenario makes sense. That is the author's knowledge: further than 4 Å apart BH₃ and NH₃ do not feel each other. A value outside the range is refused.
- A seed (`"kind": "seed"`) is a whole number from 0 to 2³² − 1 with no "more" or "less"; studies go over seeds only by replicas.
- **Everything random is a parameter.** Each source of randomness has its own stream and its own seed: the thermal velocities (`thermalize`), the inner motion of shaken molecules (`shake`), the kicks of the thermostat. One shared stream would make "other velocities" and "other noise" impossible to tell apart.
- Any numeric field of `model`, `setup` and `program` may be `{ "$param": "name" }`. That gives parameters of the model (temperature, `tau`) for free. Not allowed in `molecules`, `world` and `studies`.

A set of parameter values fully defines a run: the same scenario with the same values and the same build of the engine gives the same run, to the bit.

## Model

```json
"model": {
  "engine": { "method": "GFN2-xTB", "scf_accuracy": 0.1, "electronic_temperature_K": 300, "solvent": null },
  "dynamics": {
    "integrator": "BAOAB", "dt_fs": 0.5,
    "thermostat": { "type": "langevin", "temperature_K": 300, "tau_fs": 100, "remove_drift": true, "seed": 1 }
  },
  "wall": null,
  "rng": { "algorithm": "mulberry32" }
}
```

- `engine.scf_accuracy` is the accuracy multiplier of the calculator (smaller is tighter). `solvent` is `null` (vacuum), the only value for now.
- `dynamics.integrator` is `BAOAB`: Langevin dynamics in the BAOAB splitting. With `thermostat: null` it is velocity Verlet.
- The thermostat's stream starts from `seed` or goes on from `rng_state` (exactly one of them). A saved world writes `rng_state`: the stream goes on where it was.
- `remove_drift`: the total momentum the random kicks give is taken away after every step, so the thermostat does not move the centre of mass.
- `wall`: `null` or a soft sphere: beyond `radius_bohr` from `center_bohr` a nucleus feels a spring `k_Eh_per_bohr2` towards the centre. It takes no energy away.
- `rng.algorithm` is the algorithm of every stream.

Nothing in the model has a default; a missing field is an error.

## Charge and spin

The charge of the whole world fixes the number of electrons: **electrons = Σ valence electrons − charge**, with the valence electrons of GFN2-xTB (`VALENCE` in `engine/src/units.js`; the d metals count their d electrons, the lanthanides three). It cannot be read from the nuclei: the same five nuclei, N and 4 H, are NH₄⁺ with 8 valence electrons and the radical NH₄ with 9. So it is part of the world. So is `unpaired`, the number of unpaired electrons, which the dynamics conserves.

`unpaired` must have the parity of the electron count and not exceed it.

`add` and `remove` carry the charge and the unpaired electrons of the world *after* them, explicitly. There is no rule like "spins opposite when that is lower": two radicals together may be a singlet or a triplet, and that is the author's choice. A hint is a query (`part`: the charge and unpaired electrons of a part, meaningful once it has come off).

The charge of an atom or a fragment is an interpretation of the density (Mulliken puts −0.22 on the nitrogen of NH₄⁺ and +0.31 on each hydrogen, not the formal "plus on nitrogen"): a query, never a field.

## Names

**Atom ids** are given by whoever adds the atoms. The convention is the element and a running number over the world: `B1`, `N1`, `H1`…`H6`, two ammonias being `N1` and `N2`. Only uniqueness is required. The element is the one thing about an atom that never changes (there are no nuclear reactions), so nothing in such an id can become untrue; which molecule it is in, its bonds and its position are state. **An id is never reused**: a removed atom takes its id with it.

**A fragment is a historical set**: the atoms one `add` brought, under the name it gave (`as`). It describes the past, not the present: `from nh3` still works after the ammonia has reacted. The molecules as they are now are *pieces*, which the engine reads from its bond graph.

Atom ids and fragment names share one space of names (a selector takes either): a fragment may not be called like an atom.

## Selectors, points and axes

Selectors point at atoms without knowing their ids. They are queries to the world as it is now and rely on the engine's bond graph. A selector is a string, or a list of strings (the union):

| Selector | Atoms |
|---|---|
| `N1` | an atom by id |
| `nh3`, `from nh3` | the atoms the fragment brought (those still in the world) |
| `N from nh3` | those of one element |
| `bonded to N1`, `H bonded to N1` | the atoms bonded to it now; of one element |
| `nearest H to B1`, `nearest atom to B1` | the nearest atom of that element to a point, outside the point's own atoms |
| `piece of N1` | the molecule the atom is in now |
| `all` | every atom |

A selector with several matches gives all of them. Where one atom is needed (`roll.atom`, `bond`), several matches are an error that lists the candidates, never a silent choice of the first. A removed atom is named as removed.

**Points**: a selector stands for the centroid of its atoms; `mid A B` is the middle between two; `{ "position_A": [x, y, z] }` is a position in the world.

**Axes** are directions with an origin, computed from the current coordinates:

- `frag.lp`: the lone pair of a fragment. The centre is the fragment's atom with the most bonds inside the fragment; the axis points away from the sum of the unit vectors of those bonds. A centre whose bonds sum to (nearly) nothing (planar, linear) has no lone pair direction: an error, not an untrue answer.
- `frag.normal`: the normal of the best plane through a planar fragment (the smallest principal axis of its spread), two-sided: wherever it is used, the end nearer the target is taken. A fragment that is not planar has none.
- `{ "from": point, "to": point }`: from a point towards another.

## Actions

Actions change the world. Each one is applied at a boundary between steps and is resolved first (see below). An action that cannot be done (an unknown or ambiguous selector, no axis, an id in use, a spin that does not fit) is an error: the world stays as it was and nothing is journalled, even if the action had been half done.

| Action | Meaning |
|---|---|
| `add` | Adds `molecule` (a name from `molecules` or the molecule itself) with its centroid at `center_A`, atom ids `ids` (one per atom, in its order), as the fragment `as`. Velocities zero. Carries `world_charge` and `world_unpaired` after it. |
| `remove` | Removes the atoms of `what`. Carries `world_charge` and `world_unpaired` after it. |
| `place` | Moves the atoms of `what` (velocities kept) so that `anchor` (default: their centroid) lands at `at`: a position, or `distance_A` from the point `from` along `along` (an axis, or a point to head for; default: the direction from `from` to the anchor as it is). `from` must not be among the moved atoms. |
| `orient` | Turns the atoms of `what` about the origin of `axis` so that the axis points at `toward`. With `roll`, then turns them about that line until `roll.atom` faces `roll.toward` as well as it can. Velocities turn with the positions. |
| `push` | Sets the relative motion of the centres of mass of `what` and `toward`: kinetic energy `energy_kcal_mol` of the relative motion, aimed to pass `impact_A` from the other's centre, off centre towards `side`. The total momentum and the motion inside each set are kept. It *sets* the motion: with energy 0 the two centres no longer move relative to each other. |
| `thermalize` | Maxwell–Boltzmann velocities for `what` (default: all), drawn from a stream started from `seed`, with their drift removed, scaled to exactly `temperature_K` over 3n − 3 degrees of freedom. The same seed gives the same velocities. |
| `shake` | Each molecule of `what` (each item one molecule, usually a fragment) is shaken on its own for `fs` at `temperature_K` (Langevin, `tau_fs` or the model's), from a stream started from `seed`, then laid back onto its place by the best mass-weighted overlay, its velocities turned the same way: thermal inner geometry and motion, the same arrangement. `fs: 0` does nothing. |
| `set` | Changes the named fields of the model, and only those: `engine`, `dynamics`, `thermostat` (short for `dynamics.thermostat`), `wall`; or the charge and spin of the world (`world_charge`, `world_unpaired`). Objects are merged into what is there; `null` switches the thermostat or the wall off. A thermostat switched on again needs its stream: `seed` (a new one) or `rng_state`. Giving `seed` drops the old `rng_state`, and the other way round. |
| `mark` | Program only: names the moment (`name`). It goes into the journal; later steps, the end, viewers and videos refer to it. |

## The resolved form

Before it changes the world, every action is resolved against the world as it is: selectors become atom ids, axes and points become numbers. The world changes only by applying the resolved form, and the journal keeps it:

| Resolved | Meaning | Comes from |
|---|---|---|
| `add` | `atoms` with `id`, `element`, `position_bohr`; `as`; `world_charge`, `world_unpaired` | `add` |
| `remove` | `atoms` (ids); `world_charge`, `world_unpaired` | `remove` |
| `translate` | `atoms`, `by_bohr` | `place` |
| `rotate` | `atoms`, `center_bohr`, unit `axis`, `angle_rad`; velocities turn too | `orient` (one, or two with `roll`) |
| `set_state` | `atoms` and their `position_bohr` and/or `velocity_au` | `push`, `thermalize`, `shake` |
| `set` | as given | `set` |

Resolved actions are accepted wherever actions are (a journal's setup and program are made of them). Applying them needs no interpretation, so a journal replays a run on any engine with the same model, and with the same build to the bit.

## Program

```json
"program": {
  "end": { "any": [{ "after_mark": "bonded", "plus_fs": 300 }, { "fs": 2000 }] },
  "steps": [
    { "when": { "ask": ["bond", "N1", "B1"], "is": true, "hold_fs": 100 }, "once": true,
      "do": { "op": "mark", "name": "bonded" } },
    { "after_mark": "bonded", "plus_fs": 200, "do": { "op": "set", "thermostat": { "temperature_K": 600 } } }
  ]
}
```

**Boundaries.** A step of the dynamics is indivisible. Everything happens at the boundary between two steps: actions, queries, conditions. The program is looked at on every boundary, the one the run starts at included, and its steps are taken in the order they are listed. A step's `do` is an action, a mark, or a list of them, applied in order.

**Times are the world's time**, absolute (`time_fs` of the world), not counted from the start of the run. A journal records actions at the exact times of their boundaries, and a replay finds the same boundaries because its clock adds the same numbers. A time is met at the first boundary not earlier than it (within 10⁻⁶ fs).

- `at_fs`: once, at that time.
- `after_mark` + `plus_fs`: once, that long after the mark was first set.
- `when`: a condition, asked at every boundary.
  - A condition asks a query (`ask`) and compares the answer, or one `field` of it: `is` (equal as JSON), `below`, `above`. `all`, `any` and `not` combine conditions; every branch is evaluated on every boundary, so each keeps its own `hold_fs`.
  - `hold_fs`: the condition must hold this long without a break. The step fires once it has; `triggered` reports when it began.
  - With `once`, the step fires once and is done. Without it, it fires each time the condition *becomes* true (on the edge), not on every boundary while it stays true.
  - `within_fs` + `else`: a deadline counted from the start of the run. If the step has not fired by then, `else` is done and the step is over.
  - A query that cannot be answered (an atom removed, no axis) makes the condition false, and the boundary reports the error.
- An action of the program that fails ends the run, with the error: going on would run another experiment than the one written.

Conditions rest on the engine's interpretation (its bonds, its charges), and that is allowed: the program is the experiment's intention, not the engine's input.

**End.** `end` is `{ "fs": t }` (world time), `{ "after_mark", "plus_fs" }`, or `{ "any": [...] }`, checked after the steps of a boundary. An end must include a limit in time (an `fs` on its own or within `any`), so that a run that never meets its mark still ends; the engine checks this, the schema cannot. Without `end` the program never ends by itself: a live session, ended by whoever runs it.

**Pause, speed and steps are not in the program.** They belong to the loop that runs the engine. A live session in which someone paused for five minutes and then turned a molecule is recorded as "at 1240 fs: rotate".

## Studies

```json
{ "name": "distance and energy",
  "vary": { "distance": { "grid": 5 }, "energy": { "values": [0, 2, 5] }, "seed_velocities": { "replicas": 12 } },
  "measure": { "reached_mark": "bonded", "within_fs": 1000 } }
```

A study goes through the space of parameters; it is not a separate list of values. What is not named in `vary` stays at its `value`.

- `grid: n`: n points evenly over the parameter's `range`.
- `values`: explicit values; they must lie within the range.
- `replicas: n`: for seeds, the seeds 1…n. `"together"`: the same replica numbers as the one other seed varied by replicas, rather than all combinations.
- The points are all combinations of the varied parameters.

`measure: { reached_mark, within_fs }`: whether the mark was set within that long after the start. The answer is, for each point of the non-seed parameters, the share of replicas with a 95 % interval (Wilson), what varied and how, and the criterion. Studies are run by a client (`engine/cli/scene.mjs --study`), which starts the scenario once per point; the engine knows nothing of them.

Which seed is varied says what is being asked: the velocities (`seed_velocities`) — does a reaction start from this arrangement; only the thermostat's noise (`seed_noise`, every copy starting with the same velocities) — how firm is this one start; the molecules' inner state (`shake` > 0, `seed_shake`, usually with the velocities `together`) — thermal molecules in this arrangement.

## Meta

Free-form, for people and tools: `about`, where a document came from (`exported_from`), anything else. The engine reads only `meta.check`:

- `world_energy_Eh` (a scenario that starts from a world) or `world_energy_Eh_at_defaults` (a built world, every parameter at its value): the energy of the initial world. Off by more than 10⁻⁶ Eh: a warning that another build of the engine or another accuracy is in use.
- `engine_build`: a warning if the running build says otherwise.

## Saved worlds and journals

**A saved world** (`save_world`) is a scenario with the `world` (in bohr, with velocities, fragments, the thermostat's `rng_state` in the model), no parameters, and an empty program without an end. The program of the old experiment has nothing to do with it: a saved world starts a new scenario: to show someone a state, to go on from it differently, to fork.

Going on from a saved world agrees with going on without the break within the SCF accuracy, not to the bit: the calculator starts each SCF from the electrons of the previous step, and that guess is not part of the world (measured: 10⁻⁷ Å over 50 fs).

**A journal** (`journal`) is the history: the world the run began with (`world`; or, for a built world, `setup` with the building resolved), and every later action resolved as an `at_fs` step with `by` (who: `user`, `AI`, `scenario`, or a client's name), marks included, and an end at the time the journal was taken. It replays the run to the bit with the same build.

**A checkpoint** (to stop an experiment and go on with the same one, program included) is not defined yet.
