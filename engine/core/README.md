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
  `{ at, error, consequence, kind, candidates? }`.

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
  `charge` the atoms take with them, and the charge of the world falls by it. The
  resolved actions carry the charge of the world outright.
- **No action is written in two forms.** What `add` and `remove` resolve to is written
  `add_atoms` and `remove_atoms`. `remove` with a list of `atoms` in place of `what` is
  refused as an unknown field, not read as the other form.
- **`add` and `remove` do not say the spin of the world.** Adding brings the fewest unpaired
  electrons the molecule can have (none, or one if its electrons are odd in number) on top
  of those the world has, and removing takes that many away. The report says what the world
  has then. Where two radicals should pair up, `set` with `world_unpaired` says so. So each
  of the two actions speaks of the part only, never of the world after.
- **The engine names atoms and fragments.** `add` has no `ids`: a new atom is called by the
  symbol of its element and the next number no atom of that element has had (`H7`). `as` may
  be left out: the fragment is then called as the molecule is, or by its formula in small
  letters, always with a number: `nh3_1`, then `nh3_2`. The report of `add` says both.
- **No two names differ only by case.** `h2` a molecule beside `H2` an atom is refused. A
  name that is right but for its case is refused with the right one: `"NH3" is neither an
  atom nor a fragment of this world; it has nh3`.
- **A composition is compared by what it says.** In a condition, `"is": "NH3 + BH3"` holds
  for the composition the engine writes `H3N + BH3`: the order of the elements and of the
  pieces does not matter. What is not a composition is refused when the program is read.
- **A step with `when` happens once.** `"repeat": true` makes it happen every time its
  condition becomes true again; there is no `once`. A step that makes a mark cannot repeat.
- **A mark is made once.** Making it again is refused and says when it was made.
- **A condition is checked against what its query answers when the program is read.** A
  `field` the answer does not have and a limit of another kind are refused at the start:
  `the answer to "energy" has no field "kinetik"; it has: potential, kinetic, total`.
- **Every boundary taken is one step.** What the program does at time zero is done when the
  session starts, and is `Session::boundary_at_start`. In the JavaScript engine the first
  boundary taken was the start itself, so three calls made two steps.
- **A run that has ended can go on** (`Session::go_on_past_the_end`): its end no longer
  counts.
- **A molecule's own bonds are not events.** `add` reports the change of composition, not a
  "bond formed" for every bond the molecule came with.
- **The query for the angle of an axis is `axis_angle`,** not `axis`: it answers an angle.
- **A refusal says what to do about it.** It has a `consequence`: `mistake` (what was asked
  is wrong: change it), `not_now` (it cannot be done as the world is now: the atom has left,
  the mark is made already) or `engine_failed` (the same request may be answered the next
  time). `kind` says where it came from. Every refusal of an action begins with the name of
  the action.
- **What depends on where the atoms are is `not_now`, by where it is refused.** A selector
  that matches no atom, an axis that is not there, a placement that would bond, an atom that
  has left: these are refused where the world is read, and all of them say `not_now`. A name
  the world never had, a selector that is not exact enough, a charge that does not fit are
  mistakes.
- **A program is not held to an agent's standard.** An agent that is refused reads why and
  tries something else; a program cannot. So in a program a question that has no answer in
  the world as it is cannot be told (see the third answer of a condition); an action that
  cannot be done as the world is now is left out and reported; only a mistake, or a failed
  calculation in an action, stops the run.
- **A journal is held to more.** A resolved action is exact. If it does not fit the world,
  the world is not the one it was resolved for, and the run stops: a replay that went on
  without an action would be another run.
- **The names in a program are checked when it starts.** Every atom and fragment it refers
  to must be in the world at the start, or be a fragment the program itself adds. A slip of
  the pen in the last step is refused before the first. An `add` in a program must say `as`,
  and the atoms it brings are named through the fragment (`"H from third"`): the names the
  engine gives depend on what else the world has had, and a program that counted on `h2_1`
  or `H5` would act on somebody else's atoms if another came first.
- **The names a program gives are its own.** A live action that makes a mark the program
  makes, or adds a fragment under a name the program gives, is refused: the agent can choose
  another name, the program could only fail.
- **A step of the program is in one of three states** (waiting, holding, over), and goes from
  one to another by one rule (`program::after_a_look`), tested for every case. Not knowing
  changes nothing: it does not make a repeating step fire again, and it does not do an
  `else`.
- **`is` is read against what it compares,** as `below` and `above` are: `true` or `false`
  for a yes or no, a number for a number, a composition for a composition. Two amounts are
  compared with `below` and `above`. A text for a yes or no is refused when the program is
  read.
- **An answer is a type, not a document.** Each query has an answer of its own type; what a
  condition may name in it and how it is read come from one list. A value that is not there
  now (no impact parameter at rest, no thermal energy without a thermostat) is no mistake,
  and a test of it is neither passed nor failed.
- **`["molecules"]`** answers the names an `add` may use; an unknown name is refused with
  the known ones.
- **What costs calculations:** `interaction`, and the report of a placement, take four (the
  whole world for the charges of the parts, the two together, each alone); `shake` without
  `charges` takes one more than with them.
- **The command fails when the run does.** `chemsim run` exits with a failure when the run
  stalled or failed, after writing what it was asked to write.
- **A world always knows its bonds.** They are judged when the world is made and whenever
  its atoms move, and a saved world always has `state.bonds`. Asking never changes a world.
- **What there is can be asked for.** `["world"]` answers the charge, the unpaired
  electrons, the atoms and the fragments; `["model"]` the model as it stands; `["run"]` the
  state of the run, when it started and its marks.
- **Nothing is passed over in silence.** `side` of `push` without `impact` is refused; an
  `anchor` of `place` that is not among the moved atoms is refused; `contacts` of one set
  that is the whole world is refused; `shake` says in its report which items it did not
  shake and why.
- **A saved world keeps the molecules a scenario names,** and a scenario may have
  `molecules` beside a ready `world`, so `add` by name works after loading.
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
- **A condition that cannot be asked is a mistake, not a "no".** A condition that names an
  atom the world never had fails the run, as an action would; one that names a field the
  answer does not have, or a limit of another kind, is refused when the program is read. In
  the JavaScript engine it counted as not holding: its
  `else` was done at the deadline, and `not` made a "yes" of it.
- **A condition has a third answer: it cannot be told.** When the calculator fails on a
  question, or the question has no answer in the world as it is (an atom it asks about has
  left, a value it compares is not there), the condition is neither true nor false. Nothing
  fires, no `else` is done, `not` of it cannot be told either, and it is asked again at the
  next boundary. It is reported once, when it begins.
- **`collision` and `interaction` refuse sets they cannot compare:** an empty one, two that
  share atoms, the whole world against nothing.
- **Parts of a charged world keep their charge.** `interaction` and `part` read the charges
  of the parts from the whole world. Two parts that are not all of it are computed together
  with the charge the world gives them, not as a neutral pair.
- **`else` is for a condition that never came.** A step with `within` does its `else` only if
  its condition has not come true once by that time. In the JavaScript engine a step that
  repeats did its `else` at the deadline whenever the condition was not just then becoming
  true, also after it had come.
- **A replayed run keeps its authors.** A step of a program may say who did it (`by`); a
  journal is written with it, and replaying the journal writes the same authors again.
- **A saved world keeps the number of its step,** so a world that is loaded goes on counting.
- **`shake` takes `molecules`, a list, and each item is one molecule.** The field is not
  `what`, because everywhere else a list of selectors is all their atoms together. An item
  may itself be a list of atoms that make one molecule.
- **`shake` knows the charges of its molecules.** It runs each molecule on its own and
  needs its charge and spin. Not told, it takes the charge each has in the world, read from
  the charges of its atoms, and the fewest unpaired electrons that allows; the report says
  what it took. `"charges": [1, -1]` and `"unpaired": [0, 0]` say otherwise, one number for
  each molecule. A fragment no longer remembers the charge of the molecule it came as.
- **A frame has its orbitals when it is asked for with them** (`Session::frame_with_orbitals`):
  their energies, occupations, coefficients and the shells of functions they are built of,
  with the p functions in the order x, y, z. As in the JavaScript engine they come from a
  calculator of their own, so a run is the same to the bit whether or not anybody looked.
- **What was computed is not part of the world.** The forces and the energy at the current
  positions are kept by the session beside the world, and let go of when an action changes
  the world in a way that changes them. The world itself holds only what is saved.

## What a scenario cannot be checked for at the start

What the program checks at the start is the shape of everything in it. Whether its names
exist in the world it will meet is known only when its steps come. A step that then names
what the world does not have fails the run, be it in an action or in a condition, and the
failure says where: `program.steps[1].when: ["distance","lefft","right"]: "lefft" is neither
an atom nor a fragment of this world`. If that happens at the very start, the scenario does
not start.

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
