# The engine core in Rust

The host of one simulated world: it takes a world, steps it, answers questions about it and
applies actions to it. A library (`chemsim-engine`) with a command-line program (`chemsim`)
around it. It needs neither a browser nor Node.

It does what the JavaScript engine in `engine/src/` does. Where the two mean the same thing
they give the same runs: on the example scenario without its `push` they end within 1e-11 Å
of each other after 2000 fs, with the same events at the same times. Its scenarios are
written differently and some actions mean something else, see below. The page still runs on the
JavaScript engine; this one is not wired into it yet.

## Run a scenario

```sh
cd engine/core
cargo build --release
./target/release/chemsim run examples/bh3-nh3.json distance=2.8 energy=5 \
    --ask '["distance","N1","B1"]' --journal journal.json --save world.json
```

- `name=value` sets a parameter of the scenario, in the unit the scenario declares for it.
- `--for FS` stops the run after this many femtoseconds of the world. A scenario whose program has
  no end, such as a saved world, needs it.
- `--ask` asks a query at the end of the run; it may be repeated.
- `--journal` writes the history of the run as a scenario that replays it to the bit.
- `--save` writes the final world as a scenario to start from.
- `--frame` writes the last frame with its orbitals: what a viewer draws.

## Checks

```sh
cargo test                        # everything: the engine on springs, then on GFN2-xTB
cargo test --no-default-features  # the engine alone, without the quantum chemistry
cargo +stable fmt --check         # the formatting
```

The unit tests are at the end of each file and use a calculator made of springs, so they are
exact and quick. `tests/borane_and_ammonia.rs` runs the example scenario on GFN2-xTB.

## How it is laid out

`src/lib.rs` lists the pieces from the top down. Two things are worth knowing first.

**Text is read once, into types.** A scenario, an action, a query, a selector such as
`"H bonded to N1"`: each is read into a type when it arrives, and refused there if it is not
one of the forms. Nothing downstream looks at text again. What can only be told against a
world (whether `water` names a fragment of it) is told when it is used.

**The core takes and gives types; JSON is a layer on top.**

- `src/session.rs` is what a user of the library holds. `Session::observe` takes a `Query`,
  `Session::intervene` takes an `Action`, and whatever is refused comes back as an `Error`.
- `src/json.rs` is for hosts that send and receive text: it reads their JSON into those
  types, calls the session, and writes the result back. Every refusal has one shape there:
  `{ at, error, candidates? }`.

## Every amount comes with its unit

Nothing that is measured is a bare number, in what the engine reads and in what it writes
alike: scenarios, actions, queries, answers, reports, frames, saved worlds, journals.

```json
{ "op": "push", "what": "nh3", "toward": "bh3",
  "energy": { "unit": "kcal_mol", "amount": 5 },
  "impact": { "unit": "A", "amount": 0.5 } }
```

| What | Units |
|---|---|
| length | `A`, `bohr` |
| energy | `kcal_mol`, `kJ_mol`, `eV`, `Eh` |
| time | `fs`, `ps` |
| temperature | `K` |
| angle | `deg`, `rad` |
| velocity | `A_fs`, `A_ps`, `au` |
| force | `kcal_mol_A`, `Eh_bohr` |
| stiffness | `kcal_mol_A2`, `Eh_bohr2` |

- Any unit of the kind may be written; the engine converts. A bare number, a unit of another
  kind or an unknown unit is refused with the name of the field:
  `push: energy: "kcal" is not a unit of energy; use one of: kcal_mol, kJ_mol, eV, Eh`.
- A list of positions or velocities says its unit once:
  `"positions": { "unit": "A", "amount": [[0, 0, 0], [0.74, 0, 0]] }`. So does a molecule
  (`elements` beside `positions`), the `world` section and a frame.
- A position, wherever a point is wanted, is `{ "unit": "A", "amount": [x, y, z] }`.
- The engine answers in the units people use (`A`, `deg`, `kcal_mol`, `K`, `A_ps`) and writes
  what must replay to the bit (resolved actions, saved worlds, frames) in the units it
  computes in (`bohr`, `rad`, `au`, `Eh`).
- Counts are not measured and stay plain: charges, unpaired electrons, seeds, step numbers.
- A parameter declared with a `unit` is a quantity: `{ "$param": "gap" }` stands for
  `{ "unit": "A", "amount": 3.2 }`. Inside an amount that is written out, where only a number
  fits, it stands for the number, and the unit written there must be the parameter's.
- In a program, the limit of `below` and `above` is a quantity of the kind the answer is:
  `{ "ask": ["distance", "N1", "B1"], "below": { "unit": "A", "amount": 2 } }`. A limit of
  another kind is refused when the program is read, where the kind of the answer is known
  beforehand, and reported when the condition is asked otherwise.

## The states of a run

`Session::next_boundary` gives the next boundary, or `None` when the run does not go on.
`Session::state` says why:

| State | Meaning |
|---|---|
| `Running` | the next boundary can be taken |
| `Ended` | the end the program names has come |
| `Stalled` | the calculator failed on a step; the world stands at its last boundary |
| `Failed` | an action of the program could not be carried out |

A stalled run stays stalled. Trying the same step again is asked for explicitly, with
`Session::retry_after_stall`, usually after something was changed (a higher electronic
temperature, say).

## What differs from the JavaScript engine

- **Unknown fields are refused.** A misspelled field of the model, of an action or of the
  program is an error, not something silently ignored.
- **A text that is no selector is refused when it is read.** `"bonded too H1"` in a program
  stops the scenario from starting. In the JavaScript engine it stopped the run when the
  step's time came.
- **`set` is checked when it is read.** `{ "op": "set", "dynamics": { "dt": "fast" } }` is
  refused at the start, and `set` takes only the fields the format names.
- **A list as the direction of `place` is refused.** `along: ["Cl1", "C1"]` used to be read as
  "towards the middle of the two", whatever their order. Write
  `{ "from": "Cl1", "to": "C1" }` for a direction from one atom to another.
- **`all` is not a name.** An atom or a fragment may not be called `all`, which is a word of
  the selector language.
- **Named molecules are a shorthand of the text.** `add` with `"molecule": "nh3"` has the
  molecule put in when the scenario is read; the world and the actions never see a name.
- **A failed calculator does not retry by itself.** See the states above.
- **An atom never disappears.** One that is removed stays in the world as gone: it keeps its
  id, its element and the place it left at, and is written to a saved world with
  `"gone": true`. It is not computed, bonded, asked about or counted. So the number of an atom
  never changes, an id always means the same atom, and a selector that names one that left
  is told "atom H7 has left the world". A frame lists every atom with a `present` flag.
- **The model is the setup, the world is the state.** A thermostat is written with its `seed`
  and nothing else of its random numbers. How far its stream of kicks has gone is the
  world's: it is saved as `state.thermostat_rng` and a loaded world goes on with the same
  kicks. `set` with a `seed` begins a new stream; any other change of the thermostat leaves
  the stream where it is. There is no `rng_state`.
- **A saved world keeps the engine's own state.** The `world` section has a place for it,
  `state`, for what the positions do not tell and the future depends on. Besides the stream
  of the thermostat that is
  `state.bonds`, the pairs of atoms that count as bonded: a bond forms below one distance and
  breaks above a larger one, so between the two a pair is bonded only if it was before. A
  world loaded with it sees the same bonds form and break as the run it was saved from. A
  world written by hand has none, and its bonds are judged afresh.
- **The charge of the world is said once.** A molecule says its own `charge`, and `add`
  changes the charge of the world by it; `add` has no `world_charge`. `remove` says the
  `charge` the atoms take with them, and the charge of the world falls by it. What goes into
  the journal is unchanged: the resolved `add` and `remove` carry the charge of the world
  outright.
- **The spin is said only when it is unusual.** `world_unpaired` of `add` and `remove` may be
  left out. Then adding brings the fewest unpaired electrons the molecule can have (none, or
  one if its electrons are odd in number) on top of those the world has, and removing takes
  that many away. What was taken is in what the action resolved to.
- **The engine names atoms and fragments.** `add` has no `ids`: a new atom is called by the
  symbol of its element and the next number no atom of that element has had (`H7`). `as` may
  be left out: the fragment is then called as the molecule is, or by its formula in small
  letters, with `#2`, `#3` while the name is taken. The report of `add` says both.
- **`push` moves only what it pushes.** `what` is sent at `toward` with the collision
  energy `energy`: the kinetic energy of its motion relative to the target, as the target
  moves now. The target is left as it was, and the motion inside `what` is kept. In the
  JavaScript engine `push` changed the velocities of both, so that their common momentum
  stayed; a molecule could not be sent at another that knows nothing of it. Runs with a
  `push` therefore differ from the JavaScript engine's.
- **Atoms are not put within bonding distance by accident.** `add`, `place` and `orient` are
  refused if they would bond an atom they moved to one they did not, and the refusal names
  the pairs with their distances. Two atoms that were not bonded bond below 1.2 times the sum
  of their covalent radii (1.86 Å for B–N). Add `"may_bond": true` when the bond is meant.
- **Actions do not forget the bonds.** After an action the bonds are judged again with what
  was remembered, not afresh, so a stretched bond elsewhere survives it.
- **What an action does to the bonds is an event.** The bonds an action makes or breaks and
  the change of composition it brings are events like those of a step: they are in the reply
  to the action and in the events of the run.
- **Fields have no units in their names.** `distance_A`, `temperature_K`, `at_fs` are
  `distance`, `temperature`, `at`, each a quantity. The time `shake` runs for is `duration`,
  the end of a program at a time is `{ "at": ... }`, and a molecule lists `elements` and
  `positions` instead of atoms with a position each.
- **The wall is kept as written:** `center`, `radius` and `k`, in the model and in `set`
  alike, in whatever units they were given.
- **`["position", selector]`** answers where atoms are:
  `{ "unit": "A", "amount": { "N1": [x, y, z] } }`.
- **A refusal names the field,** with the path to it, in every action:
  `set: dynamics.dt: a time is written with its unit...`,
  `orient: unknown field `roll.towards`; it may have: atom, toward`.
- **The word for a force has its own field.** `interaction` answers `force` (a quantity) and
  `force_in_words` (`pushes apart`, `pulls together`, `about zero`).
- **Every time in a program is counted from the start of the run:** `at`, `within`
  and the `at` of the end. A program is the plan of an experiment from the moment it begins;
  what the clock of the world shows then does not matter. In the JavaScript engine `at_fs`
  and the end went by the clock of the world and `within_fs` by the start of the run, so a
  program run on a world saved at 500 fs did its early steps at once.
- **`else` is for a condition that never came.** A step with `within` does its `else` only if
  its condition has not come true once by that time. In the JavaScript engine a step without
  `once` did its `else` at the deadline whenever the condition was not just then becoming
  true, also after it had come.
- **A replayed run keeps its authors.** A step of a program may say who did it (`by`); a
  journal is written with it, and replaying the journal writes the same authors again.
- **A saved world keeps the number of its step,** so a world that is loaded goes on counting.
- **`shake` is told the charges of its molecules.** It runs each molecule on its own and
  needs its charge and spin: `"charges": [1, -1]` and `"unpaired": [0, 0]`, one number for
  each molecule of `what`. Not told, a molecule is taken as neutral with the fewest unpaired
  electrons. A fragment no longer remembers the charge of the molecule it came as.
- **A frame has its orbitals when it is asked for with them** (`Session::frame_with_orbitals`):
  their energies, occupations, coefficients and the shells of functions they are built of,
  with the p functions in the order x, y, z. As in the JavaScript engine they come from a
  calculator of their own, so a run is the same to the bit whether or not anybody looked.
- **What was computed is not part of the world.** The forces and the energy at the current
  positions are kept by the session beside the world, and let go of when an action changes
  the world in a way that changes them. The world itself holds only what is saved.

## What a scenario cannot be checked for at the start

What the program checks at the start is the shape of everything in it. Whether its names
exist in the world it will meet is known only when its steps come.

## The documents of the format are not updated yet

`engine/docs/scenario-format.md` and `scenario.schema.json` describe what the JavaScript
engine reads, and the page runs on that engine. Everything under "What differs" is described
only here until the page moves to this engine. `examples/bh3-nh3.json` in this directory is
the example scenario in the form this engine reads; `engine/examples/` has it as the
JavaScript engine reads it.

## It is a workspace of its own

`engine/Cargo.toml` and its lock file are part of what the recorded hash of the WebAssembly
module covers (`engine/xtb_wasm.json`). So that adding this crate changes nothing there, it
has its own `[workspace]` and its own `Cargo.lock`.
