# The engine

The engine is the host of one simulated world: it takes a world, steps it, answers questions
about it and applies actions to it. It is the Rust crate in `engine/core/`, and needs neither
a browser nor Node. What a host can do with it, method by method, and the format of what it
reads and writes are in [`../core/API.md`](../core/API.md), which the engine writes itself.
This document says why it exists, what it holds to, and how the page uses it.

## Why

The engine exists so that several clients can work on the same simulation: the page a person
watches, an AI connected to it, a script running a scenario, a pipeline rendering video. They
need the same two things from it:

- a serialized way to act on the world: actions, and scenarios made of them;
- a way to observe it that does not depend on looking at a picture: queries, events, frames.

The shape of the observation interface follows from a test of how a language model handles
molecular geometry. Given raw coordinates it derived distances and angles correctly but
expensively, and predicted the outcome of the dynamics poorly. So the engine answers what a
chemist would ask (distances, contacts against van der Waals radii, interaction energies,
whether a bond has formed) rather than handing out coordinates to be worked on.

It is a framework for experiments, and it is meant to be useful on its own. The test for
anything new is whether it belongs to setting up and running an experiment. Asking what the
electrons of the world are like does: the engine answers everything its calculator can tell,
the levels and what each is made of, bond orders, spins, the dipole moment. Drawing an
orbital and relaxing a geometry do not: they live beside the engine (`engine/page/`,
`engine/relax/`), and the engine does not depend on them.

## Principles

**One world, own views.** The world (atoms, their stable names, positions, velocities, the
model, charge, unpaired electrons, the wall) exists once, in the engine, and is the source of
truth. Everything about looking at it — the camera, the point it follows, the orbital shown,
the cutting plane — belongs to each viewer. Changing a view is not an action on the world.

**One door.** A host calls methods by name, with JSON in and JSON out (`api::Host::call`).
The MCP server, the command line and the page all come in through it, so an agent over MCP
and an agent in the page write the same thing. The engine describes itself through the same
door: `help` leads in (an introduction and topics to read), and `describe` is the reference
(how exactly each thing is written).

**The step is indivisible.** Everything happens at the boundary between two steps: actions,
queries, the conditions of events, taking a frame. A boundary is named by the step number and
the world's time.

**Time passes only when asked.** `run` says for how long, and always comes back. A scenario
does nothing to the world after its start: its events only tell, and may pause the run for
whoever drives it to look and act.

**Interpretation versus resolution.** Selectors ("the H bonded to N1"), axes ("the lone pair
of `N1`") and conditions rely on how the engine reads the world. Every action is first
resolved into a form with explicit atoms and numbers, the world changes only by applying that
form, and the journal keeps it. A journal therefore replays without interpretation. Beside
that form an entry of the journal has the action as it was asked for (a push with an energy,
where the resolved form has a velocity for every atom): it says what was meant, a replay
carries it on and never reads it.

**Nothing hidden.** Every number that changes a result is in the scenario, and every amount
is written with its unit. When the engine interprets, it names its rule.

**Determinism.** The same scenario, the same parameters, the same journal of live actions and
the same build give the same run, to the bit. The pace (pause, speed, steps per frame) and
the viewers do not touch it: a step of a run never computes orbitals, a question that needs
them is answered by the side calculator, and whatever a viewer computes, it computes with a
calculator of its own. The page computes every picture from scratch, from
its frame alone, so that a picture does not depend on the pictures before it either.

**The energy must agree with the forces.** Over a step the energy changes by the work the
forces do. A calculator can go over to another solution for the electrons without failing,
and this is where it shows. The engine checks it on every step, starts the electrons again
from scratch where it does not hold, and says so with an event.

**Electrons are carried over a step, and over nothing else.** A step starts the electrons
from those of the step before, which is quicker. After an action that changes the energy of
the world (atoms moved, added or removed, another charge, calculator or wall) the first
calculation starts from scratch: the electrons of the world as it was are no start for the
world as it is.

**What was computed is kept while it holds, and keeping is not seen.** A question about the
electrons is answered from a calculation of some atoms of the world, made from scratch. It
is kept with what it was made for, and the next question that needs the same calculation
takes it: the charges of two atoms, asked one after the other, cost one calculation of the
world. It holds as long as the atoms it was made for are in the world, where they were. An
answer is the same to the last digit whether its calculation was kept or made for it.

**The electrons are asked about as one solution.** The levels, what a level is made of, the
bond orders, the spins and the dipole moment are all read from one calculation of the whole
world with its orbitals, made from scratch: an answer about the electrons never mixes two
solutions, and never depends on the road the run took. The charges of the atoms have a
calculation of their own, without the orbitals, which is cheaper and comes to the same
charges with other last digits. They are the levels of the calculator's model: with GFN2-xTB
their order and what they are made of mean something, their energies are rough, most of all
those of the empty levels (some 8 eV too low) and of the deep ones, and sharing a level out
among atoms (Mulliken) is a way of counting, not something that can be measured. With g-xTB,
in the one scene the two were compared on (ammonia and borane), the empty and the deep
levels are about where a DFT calculation has them, and two levels that lie close come in
the wrong order.

**A level says which electrons it is for.** Where the two spins share their levels, a level
is for both and holds up to two electrons. With g-xTB, in a world that has unpaired
electrons, each spin has levels of its own, with their own energies and shapes: a level is
then for spin up or for spin down and holds up to one. They are listed together, the lowest
first.

**How many electrons are unpaired is said, not found.** The world has a number of unpaired
electrons, and whoever builds it gives that number. With GFN2-xTB the energy does not depend
on spin at all, so the calculator cannot tell which spin state is the lower one and never
objects to a wrong number. Given the number, it finds where those electrons sit. With g-xTB
the energy does depend on spin, and two worlds that differ in that number alone can be
compared by their energies; the engine still does not choose the number itself.

The levels can also be asked of some atoms on their own, without the rest of the world: of
one molecule beside another, to see which gives electrons and which takes them, and then of
the two together, to see how their levels have mixed. Which atoms make a part is said by
whoever asks. The world keeps no division into molecules, and a part that has bonded to
another is still asked about by naming its atoms.

**A frame is complete.** It says the atoms, the charge of the world, its unpaired electrons
and the calculator with its settings. A viewer can compute what it draws from a frame alone,
without asking the world.

**A world says what it is in.** The solvent is a setting of the calculator and is always
written: one of the names the calculator has, or `null` for vacuum. It is a continuous
medium around the molecules, with no molecules of its own: it screens charges, which is
what steadies ions, and the electrons are solved in it. It makes no hydrogen bonds and
passes no protons on; for that the molecules of the solvent are put into the world
themselves. It is changed in a run as any setting is, with `set`, and a saved world and a
journal carry it. Whatever is computed for a world (its run, its pictures, a relaxation in
the page) is computed in its solvent.

## In the page

The page loads one WebAssembly file, `engine/chemsim_page.wasm` (`engine/page/`), once.
The file has three groups of functions, independent of one another: the door of the engine,
the electronic structure of a molecule straight from axtb, and relaxation.

- **The run's worker** (`app/src/workers/worker.js`) holds the page's copy of the module and
  uses the door of the engine. It holds the world, lets time pass at the page's pace,
  applies what the person and the agent do, and gives frames. The page keeps its pace with
  `run`: asked to run for one time step, the engine takes exactly one step.
- **Two threads of the module** (`app/src/workers/thread-worker.js`) do the other two
  groups: one computes the orbitals of the run's frames and of a molecule at rest, the
  other runs relaxations. The module starts them itself, with the first order for each.
  They are further instances of the same file over the same memory, each in a worker of
  its own.

The run's worker hands a thread an order and goes on: the atoms of a frame, its charge, its
unpaired electrons and its calculator, which is all a picture is computed from. What a
thread computes goes from it straight to the page. When the picture falls behind, only the
newest frame waits for the thread and the frames between are not pictured; the run never
waits. Relaxation does not stop the run or the pictures either: it has its own thread.

The threads read nothing of the world and share no calculation with it: each has
calculators of its own, and a picture is the one the module would compute on the thread
that asks, to the bit. What they share with the run is memory, and each thread keeps the
pieces of memory it gives back (`engine/page/src/memory.rs`): with one allocator for all,
a thread that computes pictures without a pause made a step of the run a third longer.

Threads in one memory are what a browser allows only to a page that is cross-origin
isolated: the site sends the two headers for that (`app/_headers`), and without them the
page says so and computes nothing. If a thread fails, the run goes on: what the thread had
in hand is told of as failed, and a new thread takes up the orders that wait.

Everything the page does to the world goes through ordinary methods of the engine. What a
person asked for is journalled as `user`, what the page does by a rule of its own as `auto`:

| What the page does | How | Journalled as |
|---|---|---|
| thermal velocities at the start | the action `thermalize` | `auto` |
| thermostat, wall, time step, electronic temperature, solvent, spin | the action `set` | `user` |
| a molecule moved or turned by hand | the resolved action `translate` or `rotate`, once, when it is let go | `user` |
| the wall fitted around a molecule that was moved by hand or added by an agent | the action `set` | `auto` |
| a fragment that flew 10 Å away from everything else | the query `part` for the charge and the unpaired electrons it takes along, then the action `remove` | `auto` |
| energies and temperature to show | the queries `energy`, `temperature` | not journalled |

The page lists what was done in its own journal, in words (`app/src/journal.js`). It takes
each action as it was asked for, where it passes through the run's worker: the engine's
journal keeps what an action came to.

The world's coordinates never move. The page looks at a point of its own — the middle of the
nuclei, approached gradually so that a jump becomes a glide — and converts at one place:
world minus that point for drawing, plus it for what the hand does. While a molecule is
dragged the point stays, so that the picture does not slide away under the cursor; and the
run's clock stops until the molecule is let go. While it is held the page moves it by
itself and computes the scene where the hand has it; the engine is told once, when it is
let go, with one `translate` or one `rotate` that is everything done to it. So one carrying
is one entry of the journal, not one for every movement of the pointer; the same goes for
a slider, whose value the world is told when it is let go.

An agent in the page (`window.chemsim`, `app/src/agent.js`) calls the methods of the engine
as they are, journalled as `ai`. What the page adds is its own: time passes at a pace the
person can watch, what changes the world can wait for their approval, and the camera, which
asks the engine where things are with the queries `position` and `axis_direction`.

## Reproducibility

- Same scenario, parameters, live actions and build → the same run, to the bit. The tests of
  `engine/core` run a scenario twice and replay its journal.
- The page's module is built reproducibly (`engine/build.sh`): the same sources, axtb commit
  and toolchain give the same file. Two instances of it run the same scenario the same to the
  bit, and a run goes the same way while its frames are pictured on another thread
  (`engine/tests/page-module.test.mjs`).
- Another build or another machine: differences in the last bits, and trajectories part
  within picoseconds. The energy in `meta.check` of a scenario shows it at the start.

## Not yet

- Snapshots for an AI from its own camera, with atom labels; publishing a view and "show me".
- Templates in selectors (SMARTS), parameters that are not numbers (a molecule, an axis, a
  solvent), a second degree of freedom for `orient` beyond `roll`, relaxing contacts when
  placing.
- Relaxation for an agent over MCP: it is reachable from the page alone, and an agent over
  MCP brings a ready molecule for `add`.
- Video: a trajectory recorded by the engine, rendered frame by frame with a camera track.
