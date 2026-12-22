# The engine core in Rust

The host of one simulated world: it takes a world, steps it, answers questions about it and
applies actions to it. A library (`chemsim-engine`) with a command-line program (`chemsim`)
around it. It needs neither a browser nor Node.

**What a host can do with it, method by method, is in [API.md](API.md)**, which the engine
writes itself (`chemsim reference`). This file says how to build and check it, how it is
laid out, and how it differs from the JavaScript engine.

It replaced the engine the page had in JavaScript. The page runs on it through the
WebAssembly module in `engine/page/`; over MCP it is the `chemsim` program here. Where the two
engines meant the same thing they gave the same runs: on the example scenario without its
`push` they ended within 1e-11 Å of each other after 2000 fs, with the same bonds forming and
breaking at the same times (measured when both existed). Scenarios are written differently
here and some actions mean something else: see "What differs from the JavaScript engine"
below, kept for whoever has a scenario or a habit from before.

## Run a scenario

```sh
cd engine
cargo build --release
./target/release/chemsim run core/examples/bh3-nh3.json distance=2.8 energy=5 \
    --ask '{"query":"distance","from":"N1","to":"B1"}' --journal journal.json --save world.json
```

- `name=value` sets a parameter of the scenario, in the unit the scenario declares for it.
- `--for FS` stops the run after this many femtoseconds of the world. A scenario that is not
  sure to pause by itself, such as a saved world, needs it.
- `--until EVENT` goes on through the pauses before the event of this name, and stops when
  it has happened.
- `--ask` asks a query where the run stopped; it may be repeated.
- `--journal` writes the history of the run as a scenario that replays it to the bit.
- `--save` writes the final world as a scenario to start from.
- `--frame` writes the last frame: what a viewer draws.

Without `--until` the command runs until an event of the scenario pauses the run, and stops
there: nobody is there to look and act. The example pauses when the B–N bond has held for
100 fs; with `--until settled` it goes on for 300 fs more.

## Give it to an agent

```sh
claude mcp add chemsim -- "$PWD/target/release/chemsim" mcp
```

`chemsim mcp` is a Model Context Protocol server on its standard input and output. The
agent is shown thirteen tools, and little about each: `start`, `query`, `act`, `run`,
`resume`, `retry`, `watch`, `stop_watching`, `journal`, `save_world`, `frame`, `describe`,
`help`. The world is asked about with `query` and acted on with `act`. Each takes one of
several kinds, written whole as a scenario writes it and handed over as one argument
(`{ "ask": { "query": "distance", ... } }`, `{ "do": { "action": "push", ... } }`); the
kinds are listed in the description of the tool, a line each. What a kind takes and answers the agent loads with `describe`, for the kinds it
names, when it needs them. The server is connected without a scenario: it begins with no world, and the
agent loads one with the tool `start`.

## One description of everything that can be written

Every object a host writes (an action, a query, an event, a model, the settings of a
calculator, a scenario) has one table of its fields: the name of each, what it takes,
whether it must be written, what it means (`src/shape.rs`). Three things come from each
table and so cannot disagree:

- the engine **reads** the object by it (`src/fields.rs`): a field that is not in the table
  is refused, and code that reads a field as another kind than the table says stops in the
  tests;
- an agent is **shown** it as a JSON Schema, in the list of tools: what a method takes, and
  what it answers;
- `API.md` is **written** from it.

The answers are described the same way as what is written: every method has a table of its
reply, a condition of an event reads the value it compares by that table, and in a build
for testing every reply is checked against it as it is given.

`src/api.rs` is the list of methods and the one way to call them; `src/mcp.rs` puts the
protocol around it. A test holds `API.md` to what the engine prints, and every example in
the list of methods is called in the tests.

## Checks

```sh
cd engine/core
cargo test                        # everything: the engine on springs, then on GFN2-xTB and on g-xTB
cargo test --no-default-features  # the engine alone, without the quantum chemistry
cargo +stable fmt --check         # the formatting
```

The unit tests are at the end of each file and use a calculator made of springs, so they are
exact and quick. `tests/borane_and_ammonia.rs` runs the example scenario on GFN2-xTB;
`tests/gxtb.rs` has what g-xTB is checked by: the library's own number for a world, its
levels beside those of GFN2-xTB, the two spins of a radical, a run whose energy follows its
forces.

## How it is laid out

`src/lib.rs` lists the pieces from the top down. Two things are worth knowing first.

**What is written is read once, into types.** A scenario, an action, a query, a selector such
as `{ "bonded_to": "N1", "element": "H" }`: each is read into a type when it arrives, and
refused there if it is not one of the forms. Nothing downstream looks at what was written
again. What can only be told against a world (whether `N7` is an atom of it) is told when
it is used.

**A host comes in through one door.**

- `src/api.rs` lists the methods and calls them by name, with JSON in and JSON out. Every
  refusal has one shape there: `{ at, error, consequence, kind, candidates? }`.
- `src/session.rs` is beneath it: one world and the run around it, in types.
  `Session::observe` takes a `Query`, `Session::intervene` takes an `Action`, and whatever
  is refused comes back as an `Error`. A host that takes every step itself, as a page that
  draws each frame, uses `Session::next_boundary`.

## Every amount comes with its unit

Nothing that is measured is a bare number, in what the engine reads and in what it writes
alike: scenarios, actions, queries, answers, reports, frames, saved worlds, journals.

```json
{ "action": "push", "what": { "fragment_of": "N1" }, "toward": { "fragment_of": "B1" },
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
- In a condition, the limit of `below` and `above` is a quantity of the kind the answer is:
  `{ "ask": { "query": "distance", "from": "N1", "to": "B1" }, "below": { "unit": "A", "amount": 2 } }`. A limit of
  another kind is refused when the event is read.

## The states of a run

`Session::next_boundary` gives the next boundary, or `None` when the run does not go on.
`Session::state` says why:

| State | Meaning |
|---|---|
| `Ready` | nothing stops the run: the next boundary can be taken |
| `Paused` | events that pause the run happened; `on` names them. `Session::resume` lets it go on |
| `Stalled` | the calculator failed on a step; the world stands at its last boundary |
| `Failed` | an action of a replayed journal does not fit the world, or an event asks what cannot be asked of it |

A paused run stays paused until it is resumed, whatever is asked or done meanwhile. A
stalled run stays stalled. Trying the same step again is asked for explicitly, with
`Session::retry_after_stall`, usually after something was changed (a higher electronic
temperature, say).

## What differs from the JavaScript engine

- **The scenario names its calculator.** `model.engine` with its fixed fields is
  `model.calculator`: a `name`, looked up among the kinds of calculator registered with the
  engine, and `settings`, which belong to that calculator and are read and checked by it.
  The host does not choose what a scenario is computed with. See "Calculators" in
  [API.md](API.md).
- **There is no program.** The JavaScript engine has steps that act on the world at a time,
  after a mark or on a condition, and an end. Here a scenario has events, which only tell
  and pause (see above), and whoever looks at the pause acts. There are no marks: a moment
  is named by the event that happened at it.
- **Unknown fields are refused.** A misspelled field of the model, of an action or of an
  event is an error, not something silently ignored.
- **Selectors, points and axes are objects, not texts.** `"H bonded to N1"` is
  `{ "bonded_to": "N1", "element": "H" }`, `"nh3.lp"` is `{ "lone_pair_of": "N1" }`,
  `"mid N1 B1"` is `{ "middle_of": ["N1", "B1"] }`. The id of an atom (`"N1"`) stays a text.
  So a schema says how each is written, a misspelled one is refused as any unknown field,
  and nesting is what is written rather than what a text is taken to mean.
- **A query is an object with named arguments,** `{ "query": "distance", "from": "N1", "to":
  "B1" }`, not a list. The query for the state of the run is `status`.
- **What is no selector is refused when it is read.** `{ "bonded_too": "H1" }` in an event
  stops the scenario from starting. In the JavaScript engine a wrong text stopped the run
  when the step's time came.
- **`set` is checked when it is read.** `{ "action": "set", "dynamics": { "dt": "fast" } }` is
  refused at the start, and `set` takes only the fields the format names.
- **A list as the direction of `place` is refused.** `along: ["Cl1", "C1"]` used to be read as
  "towards the middle of the two", whatever their order. Write
  `{ "from": "Cl1", "to": "C1" }` for a direction from one atom to another.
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
  of those the world has. Removing takes away the `unpaired` the action says, or the fewest
  the leaving atoms can have if it does not say; an oxygen molecule takes two, and the query
  `part` tells that. The report says what the world has then. Where two radicals should pair
  up, `set` with `world_unpaired` says so. So each of the two actions speaks of the part
  only, never of the world after.
- **`part` reads the spin of a part from the world.** The unpaired electrons it answers are
  the spin the whole world has on the atoms of the part, to the nearest number the part's
  electron count allows. `interaction` and `shake` take their parts the same way. Where the
  world has no unpaired electrons this is none or one by the parity, as before, and costs
  nothing more.
- **The engine names atoms, and nothing else has a name.** `add` has no `ids`: a new atom is
  called by the symbol of its element and the next number no atom of that element has had
  (`H7`). The report of `add` lists the ids it gave. `add` has no `as`: what it brings gets
  no name of its own.
- **The world keeps no groups of atoms.** What molecules it is in is read from its bonds
  each time. A fragment is the atoms that bonds join now: a molecule, an ion, a radical or
  a lone atom. `{ "fragment_of": "N1" }` is the fragment `N1` is in, with `"element": "H"`
  its hydrogens, and the query `fragments` lists them all with their formulas. After a
  reaction the same words mean what is there then. Atoms that must stay the same atoms
  whatever happens are written as a list of ids, `["N1", "H1", "H2", "H3"]`.
- **A lone pair belongs to an atom.** `{ "lone_pair_of": "N1" }` goes from that atom away
  from the bonds it has now. `{ "normal_of": atoms }` takes any atoms that lie in a plane.
- **No two ids differ only by case.** An id that is right but for its case is refused with
  the right one: `"n1" is not an atom of this world; it has N1`.
- **A composition is compared by what it says.** In a condition, `"is": "NH3 + BH3"` holds
  for the composition the engine writes `H3N + BH3`: the order of the elements and of the
  fragments does not matter. What is not a composition is refused when the event is read.
- **A condition is checked against what its query answers when the event is read.** A
  `field` the answer does not have and a limit of another kind are refused at the start:
  `the answer to "energy" has no field "kinetik"; it has: potential, kinetic, total`.
- **Every boundary taken is one step.** The events that hold already at time zero happen
  when the session starts, and are in `Session::boundary_at_start`. In the JavaScript engine the first
  boundary taken was the start itself, so three calls made two steps.
- **A molecule's own bonds are not events.** `add` reports the change of composition, not a
  "bond formed" for every bond the molecule came with.
- **The query for the angle of an axis is `axis_angle`,** not `axis`: it answers an angle.
  `axis_direction` answers the axis itself: where it starts, which way it points, and
  whether its two ends are equal. A viewer turns its camera by it. `axis` alone is the name
  of how an axis is written, and no query has it.
- **A refusal says what to do about it.** It has a `consequence`: `mistake` (what was asked
  is wrong: change it), `not_now` (it cannot be done as the world is now: the atom has left,
  the placement would bond) or `engine_failed` (the same request may be answered the next
  time). `kind` says where it came from. Every refusal of an action begins with the name of
  the action.
- **What depends on where the atoms are is `not_now`, by where it is refused.** A selector
  that matches no atom, an axis that is not there, a placement that would bond, an atom that
  has left: these are refused where the world is read, and all of them say `not_now`. A name
  the world never had, a selector that is not exact enough, a charge that does not fit are
  mistakes.
- **A journal is exact.** A resolved action that does not fit the world means the world is
  not the one it was resolved for, and the run stops: a replay that went on without an
  action would be another run.
- **The names in an event are checked against the world.** Every atom its condition names
  must be in the world when the run starts (or, for an event given
  later, when it is given). A slip of the pen is refused there, and not found out by an
  event that never happens.
- **`is` is read against what it compares,** as `below` and `above` are: `true` or `false`
  for a yes or no, a number for a number, a composition for a composition. Two amounts are
  compared with `below` and `above`. A text for a yes or no is refused when the event is
  read.
- **An answer is a type, not a document.** Each query has an answer of its own type; what a
  condition may name in it and how it is read come from one list. A value that is not there
  now (no impact parameter at rest, no thermal energy without a thermostat) is no mistake,
  and a test of it is neither passed nor failed.
- **`molecules`** answers the names an `add` may use; an unknown name is refused with
  the known ones.
- **What costs calculations:** `interaction`, and the report of a placement, take four (the
  whole world for the charges of the parts, the two together, each alone); `shake` without
  `charges` takes one more than with them.
- **The command fails when the run does.** `chemsim run` exits with a failure when the run
  stalled or failed, after writing what it was asked to write.
- **A world always knows its bonds.** They are judged when the world is made and whenever
  its atoms move, and a saved world always has `state.bonds`. Asking never changes a world.
- **What there is can be asked for.** `world` answers the charge, the unpaired electrons
  and the atoms; `fragments` what the bonds join them into now; `model` the model as it stands; `calculator` the calculator,
  its settings and what each means; `status` the state of the run, when it started, the
  events that happened and those waited for.
- **Time passes by `run`, for a time that is always said** (`Session::run_for`). A run that
  no event pauses comes back when the time is up, so a host cannot be left waiting.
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
  and a molecule lists `elements` and
  `positions` instead of atoms with a position each.
- **The wall is kept as written:** `center`, `radius` and `k`, in the model and in `set`
  alike, in whatever units they were given.
- **`position`** answers where atoms are:
  `{ "unit": "A", "amount": { "N1": [x, y, z] } }`.
- **A refusal names the field,** with the path to it, in every action:
  `set: dynamics.dt: a time is written with its unit...`,
  `orient: unknown field `roll.towards`; it may have: atom, toward`.
- **The word for a force has its own field.** `interaction` answers `force` (a quantity) and
  `force_in_words` (`pushes apart`, `pulls together`, `about zero`).
- **Every time of an event is counted from the start of the run** (`elapsed`), or from
  another event (`after`); so are the times of a journal. What the clock of the world shows
  at the start (a world may be loaded with hours behind it) does not matter. In the
  JavaScript engine `at_fs` and the end went by the clock of the world, so a program run on
  a world saved at 500 fs did its early steps at once.
- **A condition that cannot be asked is a mistake, not a "no".** A condition that names an
  atom the world does not have is refused at the start; one that names a field the
  answer does not have, or a limit of another kind, is refused when the event is read. In
  the JavaScript engine it counted as not holding, and `not` made a "yes" of it.
- **A condition has a third answer: it cannot be told.** When the calculator fails on a
  question, or the question has no answer in the world as it is (an atom it asks about has
  left, a value it compares is not there), the condition is neither true nor false. The
  event does not happen, `not` of it cannot be told either, and it is asked again at the
  next boundary. It is reported once, when it begins.
- **`collision` and `interaction` refuse sets they cannot compare:** an empty one, two that
  share atoms, the whole world against nothing.
- **Parts of a charged world keep their charge.** `interaction` and `part` read the charges
  of the parts from the whole world. Two parts that are not all of it are computed together
  with the charge the world gives them, not as a neutral pair.
- **A replayed run keeps its authors.** Every entry of a journal says who did it (`by`), and
  replaying the journal writes the same authors again.
- **An entry of a journal is one thing done: what was asked for and what it came to.**
  `asked` is the action as `act` was given it, as it was written; `do` is the list of
  resolved actions it came to. A replay does `do` and carries `asked` on without reading it,
  so a journal still replays without interpretation. The building of a world by the `setup`
  of its scenario is written resolved, without `asked`: the scenario has it as it was written.
- **A saved world keeps the number of its step,** so a world that is loaded goes on counting.
- **`shake` takes `molecules`, a list, and each item is one molecule.** The field is not
  `what`, because everywhere else a list of selectors is all their atoms together. An item
  may itself be a list of atoms that make one molecule.
- **`shake` knows the charges of its molecules.** It runs each molecule on its own and
  needs its charge and spin. Not told, it takes the charge each has in the world, read from
  the charges of its atoms, and the fewest unpaired electrons that allows; the report says
  what it took. `"charges": [1, -1]` and `"unpaired": [0, 0]` say otherwise, one number for
  each molecule. Nothing remembers the charge of the molecule an atom came with.
- **A frame is complete, and has no orbitals.** It says the charge of the world, its
  unpaired electrons and the calculator with its settings, beside the atoms. A viewer that
  draws orbitals computes them from the frame itself. What the orbitals are like is asked of
  the engine: `levels`, `orbital`, `bond_order`, `bond_orders`, `spins`, `dipole`.
- **The questions about the electrons share one calculation.** Those six are read from one
  calculation of the whole world with its orbitals, made from scratch and kept while the
  world stands. `charges` has its own, without the orbitals, so that its answer does not
  depend on what was asked before.
- **Levels can be asked of some atoms on their own.** `levels` and `orbital` take `of`: the
  atoms are computed without the rest of the world, with the charge and the unpaired
  electrons `part` says they would leave with. Which atoms is for whoever asks: a fragment
  as the bonds stand now (`{ "fragment_of": "N1" }`), a list of atoms that were a molecule
  before they bonded, one atom. The engine does not divide the world into molecules.
- **Electrons that went astray are started again.** A calculator that starts each step from
  the electrons of the step before can go over to another solution for them, and nothing
  fails when it does: GFN2-xTB has unphysical ones of lower energy. The engine checks every
  step that the energy changed by what the forces did. Where it did not (by more than twice
  the work that was done, and more than 1e-4 hartree), the step is computed again from
  scratch, the run goes on with that, and the run has an event `electrons-restarted` with
  how far off the energy was. Whoever reads it knows that what ran before may have run on
  the wrong solution.
- **What was computed is not part of the world.** The forces and the energy at the current
  positions are kept by the session beside the world, and let go of when an action changes
  the world in a way that changes them. The world itself holds only what is saved.
- **Electrons are carried over a step, and over nothing else.** After an action that changes
  the forces and the energy (atoms moved, added or removed, another charge, calculator or
  wall) the run computes the world from scratch, not from the electrons of the world as it
  was.
- **A calculation made for a question is kept while it holds.** It holds as long as the
  atoms it was made for are in the world, where they were, and the calculator has the same
  settings. A step ends all of them; moving one molecule ends those that had its atoms.
  An answer is the same to the last digit whether its calculation was kept or made for it:
  asking twice costs once.

## What a scenario cannot be checked for at the start

An event is checked when the run starts: its shape, and that the atoms it names are in
the world. What cannot be known then is whether they will still be there
later. If an atom an event asks about leaves the world, the event cannot be told any more:
it does not happen, and the boundary where that begins says so in its `errors`.
