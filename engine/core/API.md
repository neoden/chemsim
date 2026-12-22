# The API of the engine

What a host of the engine can do, and what it gets back. A host is whatever drives a run: an
agent, a page, the command line.

**This file is written by the engine** (`chemsim reference > API.md`) from the tables it
reads its input by. Do not edit it: change the description where the thing is defined.

There is one way in: thirteen tools, each with a description and the schema of its
arguments, called by name. The world is asked about with the tool `query` and acted on with
the tool `act`. Each takes one of several kinds, written whole as a scenario writes it and
handed over as one argument: `{ "ask": { "query": "distance", ... } }`,
`{ "do": { "action": "push", ... } }`. The kinds are listed below under [the kinds of
query](#the-kinds-of-query) and [the actions](#the-actions).

- **An agent** connects to `chemsim mcp`, a Model Context Protocol server, and sees the
  thirteen tools. It is not shown this whole document: the descriptions of `query` and `act`
  list their kinds, a line each, and the tool `describe` gives what a kind takes and answers
  when the agent asks about it (see [the command line](#the-command-line)).
- **A program in Rust** calls `api::methods()` for the tools and
  `host.call(caller, name, &arguments)` to call one (see [from Rust](#from-rust)).

Every answer is JSON and says the boundary it was given at, `at: { step, time }`.

## Before you begin

### How a run goes

The engine holds one world: atoms that move by quantum-chemical forces. It does not run by
itself. Time passes only when `run` is called, and `run` says for how long.

Everything happens at a boundary between two steps: asking, acting, pausing. Every answer
says the boundary it was given at, `at: { step, time }`.

A run is in one of four states (the query `status` says which):

- `ready`: nothing stops it, and `run` lets it go on. This is also what a run that came
  back because its time was up says: ready does not mean that time is passing.
- `paused`, with `on`: events that pause the run have happened. The world stands where they
  happened. Look at it, act on it if you want, then `resume` and `run`.
- `stalled`, with `failure`: the calculator failed on a step. The world stands at its last
  boundary. Change a setting of the calculator with the action `set` (the query `calculator`
  says which there are), then `retry` and `run`.
- `failed`, with `failure`: the run cannot go on.

To be told when something happens, `watch` for it: an event is a name and a condition on
the world. When the condition comes true the event has happened, is in the `events` of the
run with its moment, and pauses the run if it says so. Nothing is done to the world when an
event happens: you look and you decide.

The usual way: the query `world` to learn the names; `watch` for what you are after, with
`"pause": true`; `run` for a while; read why it came back.

### How atoms are named

An atom has an id: the symbol of its element and a number, `N1`, `H3`. An id always means
the same atom. An atom that was removed stays listed as gone and its id is never given
again.

Nothing else in the world has a name: no molecule, no group of atoms. What the atoms are
gathered into is read from the bonds as they are now. A fragment is the atoms that bonds
join together: a molecule, an ion, a radical, or an atom on its own. The fragment an atom is
in now is `{ "fragment_of": "N1" }`, and after a reaction the same words mean what the
atom is in then. The query `fragments` lists them all, each with its formula and its atoms.

`add` reports the ids it gave the new atoms. Keep one of them: it is how you name what you
added, as `{ "fragment_of": that atom }`.

Where atoms are wanted, a selector is written: the id of an atom, or an object that picks
atoms by what they are now, or a list of these. Where a place is wanted, a point; where a
direction, an axis. `describe` says which a query or an action takes, and how each is
written.

The query `world` lists the atoms there are.

### How amounts are written

Every amount is written with its unit: `{ "unit": "A", "amount": 3.2 }`. A bare
number where an amount is wanted is refused.

- length: `A` (angstrom), `bohr`
- energy: `kcal_mol`, `kJ_mol`, `eV`, `Eh` (hartree)
- time: `fs`, `ps`
- temperature: `K`
- angle: `deg`, `rad`
- velocity: `A_fs`, `A_ps`, `au`
- force: `kcal_mol_A`, `Eh_bohr`
- stiffness: `kcal_mol_A2`, `Eh_bohr2`
- dipole moment: `D`, `e_bohr`

A position is a length whose amount is `[x, y, z]`.

Counts are plain numbers: charges, unpaired electrons, seeds, step numbers.

The engine answers in `A`, `deg`, `kcal_mol`, `K` and `A_ps`, and the energy of the world
in `Eh`.

## The tools

### Begin

#### `start`

Loads a scenario: builds the world it describes and begins a run of it, at its first boundary, before any step. The world that was loaded before, if any, is let go of. A scenario is started again, with other values for its parameters, the same way.

| Field | | Takes | Meaning |
|---|---|---|---|
| `scenario` |  | [scenario](#scenario) | the scenario itself. Exactly one of `scenario` and `path` is written |
| `path` |  | text | the path of a file with a scenario, on the machine the engine runs on |
| `parameters` |  | by name: number | values for parameters of the scenario, by name, each in the unit the scenario declares for it; the others keep their own. The answer lists the parameters there are, with their limits: start once to see them, and again with other values |

Example: `{ "path": "examples/bh3-nh3.json", "parameters": { "distance": 2.8, "energy": 5 } }`

Answers what there is to work with: the world, the state of the run, the parameters:

| Field | | Takes | Meaning |
|---|---|---|---|
| `at` | required | [moment](#moment) | the boundary the world stood at when this was answered |
| `started` | required | `true` | the world is loaded and its run has begun |
| `warnings` | required | list of: text | what was noticed and is no error: an energy that differs from what the scenario records |
| `parameters` | required | by name: `{ value, unit?, range?, kind?, about? }` | the parameters of the scenario, by name, each as declared and with the value this run was started with |
| `parameters.value` | required | number | the value it has unless a run is given another |
| `parameters.unit` |  | text | the unit of the value, for a parameter that is a quantity: { "$param": name } then stands for the whole quantity |
| `parameters.range` |  | list of 2: number | [low, high]: a value outside is refused |
| `parameters.kind` |  | `"seed"` | "seed": a whole number from 0 to 2^32 - 1, the start of a stream of random numbers |
| `parameters.about` |  | text | what the parameter is |
| `world` | required | `{ charge, unpaired, atoms, gone }` | what the world has, as the query `world` answers |
| `world.charge` | required | whole number | the charge of the whole world |
| `world.unpaired` | required | whole number | its unpaired electrons |
| `world.atoms` | required | list of: `{ id, element }` | the atoms that are in the world |
| `world.atoms.id` | required | text | the id of the atom |
| `world.atoms.element` | required | the symbol of an element | its element |
| `world.gone` | required | list of: text | the ids of the atoms that have left |
| `status` | required | `{ state, on?, failure?, started, happened, waiting_for }` | the state of the run, as the query `status` answers |
| `status.state` | required | `"ready"` or `"paused"` or `"stalled"` or `"failed"` | ready: nothing stops the run, and `run` lets it go on. paused: events that pause the run happened; `resume`, then `run`. stalled: the calculator failed on a step; `set` a setting of the calculator, `retry`, then `run`. failed: the run cannot go on |
| `status.on` |  | list of: text | with paused: the names of the events the run paused on |
| `status.failure` |  | text | with stalled and failed: what went wrong |
| `status.started` | required | [moment](#moment) | the boundary the run started at |
| `status.happened` | required | by name: [moment](#moment) | the events that have happened, by name, each with its moment |
| `status.waiting_for` | required | list of: text | the names of the events still looked for |

### Ask about the world

#### `query`

Asks about the world as it stands. It changes nothing, and costs nothing or a calculation. What is asked is one of the kinds of query.

| Field | | Takes | Meaning |
|---|---|---|---|
| `ask` | required | [query](#query) | the query, written whole: { "query": kind, ...the arguments of that kind }. `describe` says what a kind takes. It is written the same way as `ask` in the condition of an event |

Example: `{ "ask": { "query": "distance", "from": "N1", "to": "B1" } }`

Answers the answer, and the boundary it was given at:

| Field | | Takes | Meaning |
|---|---|---|---|
| `answer` | required | as described | what was asked for; each kind of query says what its answer is |
| `rule` |  | text | the rule the engine read the world by, where it had to: what counts as a bond, where a lone pair points |
| `distance` |  | a length (`A`, `bohr`) | with the query `bond`: how far apart the two atoms are |
| `warning` |  | text | what the engine thinks you should know |
| `at` | required | [moment](#moment) | the boundary the world stood at when this was answered |

### Act on the world

#### `act`

Does something to the world as it stands, at once. It goes into the journal. What is done is one of the actions. An action that is refused changes nothing.

| Field | | Takes | Meaning |
|---|---|---|---|
| `do` | required | [action](#action) | the action, written whole: { "action": name, ...the fields of that action }. `describe` says what an action takes. It is written the same way in the setup of a scenario |
| `report` |  | `true` or `false` | false: do not work out what the action left behind. Not written, the answer has a report; for an action that moves atoms into place it costs up to four calculations |

Example: `{ "do": { "action": "push", "what": { "fragment_of": "N1" }, "toward": { "fragment_of": "B1" }, "energy": { "unit": "kcal_mol", "amount": 3 } } }`

Answers what the action came to, what the engine noticed, and what it left behind:

| Field | | Takes | Meaning |
|---|---|---|---|
| `at` | required | [moment](#moment) | the boundary the world stood at when this was answered |
| `resolved` | required | list of: [action](#action) | what the action came to: resolved actions with explicit atoms and amounts, which is what changed the world and what the journal keeps |
| `events` | required | list of: [event](#event) | the bonds the action made or broke and the change of composition |
| `report` | required | as described | what the action left behind; each action says what its report is. null: no report was asked for, or the action has none |

### Let the run go

#### `run`

Lets the run go on for a time, or until it stops by itself, whichever comes first. This is how time passes. It always comes back: a run that no event pauses stops when the time is up.

| Field | | Takes | Meaning |
|---|---|---|---|
| `for` | required | a time (`fs`, `ps`) | how long to run at most, in time of the world, counted from now. The run comes back sooner if an event pauses it or the calculator fails |

Example: `{ "for": { "unit": "fs", "amount": 20 } }`

Answers where the world stands now, what was noticed on the way, and why the run came back:

| Field | | Takes | Meaning |
|---|---|---|---|
| `from` | required | [moment](#moment) | where the world stood before |
| `at` | required | [moment](#moment) | where it stands now |
| `steps` | required | whole number, not negative | how many steps were taken |
| `events` | required | list of: [event](#event) | everything the engine noticed on the way, in order |
| `applied` |  | list of: `{ at, by, asked?, do }` | what a replayed journal did on the way |
| `applied.at` | required | [moment](#moment) | the boundary it was done at |
| `applied.by` | required | text | who did it |
| `applied.asked` |  | as described | the action as it was asked for, as it was written: a push with an energy, where `do` has the velocity of every atom. It tells what was meant; it is not done again |
| `applied.do` | required | list of: [action](#action) | what it came to: resolved actions, with explicit atoms and amounts, in their order |
| `errors` |  | list of: text | what could not be told on the way |
| `state` | required | `"ready"` or `"paused"` or `"stalled"` or `"failed"` | ready: nothing stops the run, and `run` lets it go on. paused: events that pause the run happened; `resume`, then `run`. stalled: the calculator failed on a step; `set` a setting of the calculator, `retry`, then `run`. failed: the run cannot go on |
| `on` |  | list of: text | with paused: the names of the events the run paused on |
| `failure` |  | text | with stalled and failed: what went wrong |

#### `resume`

Lets a run that is paused on an event go on. The events it paused on have happened and do not happen again. Then `run`.

It takes no arguments.

Example: `{}`

Answers the state of the run: ready:

| Field | | Takes | Meaning |
|---|---|---|---|
| `state` | required | `"ready"` or `"paused"` or `"stalled"` or `"failed"` | ready: nothing stops the run, and `run` lets it go on. paused: events that pause the run happened; `resume`, then `run`. stalled: the calculator failed on a step; `set` a setting of the calculator, `retry`, then `run`. failed: the run cannot go on |
| `on` |  | list of: text | with paused: the names of the events the run paused on |
| `failure` |  | text | with stalled and failed: what went wrong |
| `at` | required | [moment](#moment) | the boundary the world stood at when this was answered |

#### `retry`

Lets a run that stalled on the calculator try the same step again: after a setting of the calculator was changed with the action `set`, usually. Then `run`.

It takes no arguments.

Example: `{}`

Answers the state of the run: ready:

| Field | | Takes | Meaning |
|---|---|---|---|
| `state` | required | `"ready"` or `"paused"` or `"stalled"` or `"failed"` | ready: nothing stops the run, and `run` lets it go on. paused: events that pause the run happened; `resume`, then `run`. stalled: the calculator failed on a step; `set` a setting of the calculator, `retry`, then `run`. failed: the run cannot go on |
| `on` |  | list of: text | with paused: the names of the events the run paused on |
| `failure` |  | text | with stalled and failed: what went wrong |
| `at` | required | [moment](#moment) | the boundary the world stood at when this was answered |

### Say what to look for

#### `watch`

Begins to look for an event: a condition on the world that is recorded when it comes true and, if the event says so, pauses the run there. It is first looked at at the next step taken. An event happens once.

| Field | | Takes | Meaning |
|---|---|---|---|
| `name` | required | text | what the event is called. No two events of a run have one name |
| `when` | required | [condition](#condition) | the condition it happens on |
| `pause` | required | `true` or `false` | whether the run pauses when the event happens. Always written: there is no default |

Example: `{ "name": "close", "when": { "ask": { "query": "distance", "from": "N1", "to": "B1" }, "below": { "unit": "A", "amount": 2 } }, "pause": true }`

Answers the events looked for now:

| Field | | Takes | Meaning |
|---|---|---|---|
| `waiting_for` | required | list of: text | the names of the events looked for now |
| `at` | required | [moment](#moment) | the boundary the world stood at when this was answered |

#### `stop_watching`

Stops looking for an event that has not happened.

| Field | | Takes | Meaning |
|---|---|---|---|
| `name` | required | text | the name of an event that has not happened |

Example: `{ "name": "close" }`

Answers the events looked for now:

| Field | | Takes | Meaning |
|---|---|---|---|
| `waiting_for` | required | list of: text | the names of the events looked for now |
| `at` | required | [moment](#moment) | the boundary the world stood at when this was answered |

### Take a document

#### `journal`

The run so far as a scenario that replays it to the bit: what it began with and everything done since, at its time and with its author, as it was asked for (`asked`) and resolved (`do`).

It takes no arguments.

Example: `{}`

Answers the journal, as a scenario with a `replay` section:

| Field | | Takes | Meaning |
|---|---|---|---|
| `scenario` | required | [scenario](#scenario) | the document: a scenario, to save and to `start` from |
| `at` | required | [moment](#moment) | the boundary the world stood at when this was answered |

#### `save_world`

The world as it stands, as a scenario to start from again.

It takes no arguments.

Example: `{}`

Answers the world, as a scenario with a `world` section:

| Field | | Takes | Meaning |
|---|---|---|---|
| `scenario` | required | [scenario](#scenario) | the document: a scenario, to save and to `start` from |
| `at` | required | [moment](#moment) | the boundary the world stood at when this was answered |

#### `frame`

What a viewer draws: every atom the world has had, where each is, and which are in the world now. With the charge, the unpaired electrons and the calculator, so that a viewer can compute what it draws by itself.

It takes no arguments.

Example: `{}`

Answers the frame:

| Field | | Takes | Meaning |
|---|---|---|---|
| `at` | required | [moment](#moment) | the boundary the world stands at |
| `ids` | required | list of: text | the id of every atom the world has had |
| `numbers` | required | list of: whole number, not negative | the atomic number of each |
| `present` | required | list of: `true` or `false` | which of them are in the world now |
| `positions` | required | a length with `[x, y, z]` for each atom (`A`, `bohr`) | where each is, in the order of `ids` |
| `potential_energy` | required | an energy (`kcal_mol`, `kJ_mol`, `eV`, `Eh`), or `null` | the energy at these positions; null: the world was changed since it was computed |
| `charge` | required | whole number | the charge of the whole world |
| `unpaired` | required | whole number | its unpaired electrons |
| `calculator` | required | `{ name, settings }` | the calculator the world is computed with, and its settings as they stand |
| `calculator.name` | required | text | the name of a calculator the engine has; the query `calculator` lists them |
| `calculator.settings` | required | as described | the settings of that calculator, all of them. Which there are depends on the calculator; write {} for one that has none |

### Find out how

#### `describe`

Describes what is named: a kind of query, an action, a tool. For each: what it does, how it is written, an example, and what it answers. Ask about the few you are about to use. A whole family is described by its name ("query", "action", "condition", "scenario"); "query" is also a tool, and is described as both. With nothing named, it lists the names there are.

| Field | | Takes | Meaning |
|---|---|---|---|
| `names` |  | list of: text | what to describe, a list of names (a name alone is taken as a list of one): kinds of query ("distance"), actions ("push"), tools ("run"), or a family by its name, which is then written out whole: "selector", "point", "axis", "condition", "event", "moment", "query", "action", "scenario". Not written: the names there are |
| `reply` |  | `true` or `false` | true: with the JSON Schema of what each answers. Not written: how each is written, and what it answers in a sentence |

Example: `{ "names": ["distance", "push"] }`

Answers the description and the schemas of what was named:

| Field | | Takes | Meaning |
|---|---|---|---|
| `described` | required | list of: `{ name, is, about, written, example, answers, reply? }` | what was asked about, in the order it was named |
| `described.name` | required | text | what it is called |
| `described.is` | required | text | what it is: a kind of query, an action, or a tool |
| `described.about` | required | text | what it does |
| `described.written` | required | as described | the JSON Schema of how it is written: for a kind of query, the `ask` of the tool `query`; for an action, the `do` of the tool `act`; for a tool, its arguments. A `$ref` in it points into `$defs` of this reply; a family is named there and written out when `describe` is asked about it by its name |
| `described.example` | required | as described | arguments of the right form, written for a world of ammonia (`N1` and three hydrogens) and borane (`B1` and three more). The ids of the atoms of your world are in the query `world` |
| `described.answers` | required | text | what it answers, in a sentence |
| `described.reply` |  | as described | the JSON Schema of what it answers, when `describe` was asked with `reply` |
| `names` |  | `{ queries, actions, tools, families }` | when nothing was named: the names there are to ask about |
| `names.queries` | required | list of: text | the kinds of query, for the tool `query` |
| `names.actions` | required | list of: text | the actions, for the tool `act` |
| `names.tools` | required | list of: text | the tools |
| `names.families` | required | list of: text | the kinds of value that have a name, each of which is described whole |
| `scenario` |  | as described | the JSON Schema of a scenario, when `scenario` was asked about |
| `$defs` | required | by name: as described | the kinds the schemas refer to, each once. The families (a selector, a point, an axis, an event) are only named, with where to find them, unless asked about by name |

#### `help`

The help, to find your way: with nothing asked for, what this is and the topics there are; with a topic, its text: how a run goes, how atoms are named, how amounts are written. For how exactly something is written, `describe` it.

| Field | | Takes | Meaning |
|---|---|---|---|
| `topic` |  | `"run"` or `"names"` or `"quantities"` | which topic to read. Not written: the introduction, and the topics there are |

Example: `{ "topic": "run" }`

Answers the introduction and the topics, or the text of a topic:

| Field | | Takes | Meaning |
|---|---|---|---|
| `topic` |  | text | the topic that was asked for |
| `title` |  | text | what the topic is about |
| `text` | required | text | the text of the topic; with no topic asked for, the introduction |
| `topics` |  | list of: `{ topic, title }` | with no topic asked for: the topics there are |
| `topics.topic` | required | text | the name to ask `help` for |
| `topics.title` | required | text | what it is about |

## The kinds of query

Each is the `ask` of the tool `query`, and of the condition of an event: `query` says which it is. The reply to every query is `{ answer, rule?, warning?, at }`; below, `answer` is what each kind answers.

### `world`

What the world has: read this first, to learn the names before using them.

| Field | | Takes | Meaning |
|---|---|---|---|
| `query` | required | `"world"` | which question this is |

Example: `query { "ask": {"query":"world"} }`

Answers what the world has:

| Field | | Takes | Meaning |
|---|---|---|---|
| `answer` | required | `{ charge, unpaired, atoms, gone }` | what the world has |
| `answer.charge` | required | whole number | the charge of the whole world |
| `answer.unpaired` | required | whole number | its unpaired electrons |
| `answer.atoms` | required | list of: `{ id, element }` | the atoms that are in the world |
| `answer.atoms.id` | required | text | the id of the atom |
| `answer.atoms.element` | required | the symbol of an element | its element |
| `answer.gone` | required | list of: text | the ids of the atoms that have left |

### `position`

Where atoms are.

| Field | | Takes | Meaning |
|---|---|---|---|
| `query` | required | `"position"` | which question this is |
| `of` | required | [selector](#selector) | the atoms |

Example: `query { "ask": {"query":"position","of":{"fragment_of":"N1"}} }`

Answers where each atom is, by its id, in A:

| Field | | Takes | Meaning |
|---|---|---|---|
| `answer` | required | a length with `{ id: [x, y, z] }` (`A`, `bohr`) | where each atom is, by its id, in A |

### `distance`

The distance between two points.

| Field | | Takes | Meaning |
|---|---|---|---|
| `query` | required | `"distance"` | which question this is |
| `from` | required | [point](#point) | one point |
| `to` | required | [point](#point) | the other point |

Example: `query { "ask": {"query":"distance","from":"N1","to":"B1"} }`

Answers the distance, in A:

| Field | | Takes | Meaning |
|---|---|---|---|
| `answer` | required | a length (`A`, `bohr`) | the distance, in A |

### `angle`

The angle at a point between the directions to two others.

| Field | | Takes | Meaning |
|---|---|---|---|
| `query` | required | `"angle"` | which question this is |
| `from` | required | [point](#point) | the point one side goes to |
| `at` | required | [point](#point) | the point the angle is at |
| `to` | required | [point](#point) | the point the other side goes to |

Example: `query { "ask": {"query":"angle","from":"H1","at":"N1","to":"H2"} }`

Answers the angle, in deg:

| Field | | Takes | Meaning |
|---|---|---|---|
| `answer` | required | an angle (`deg`, `rad`) | the angle, in deg |

### `dihedral`

The dihedral angle of four points: the turn about the line from the second to the third.

| Field | | Takes | Meaning |
|---|---|---|---|
| `query` | required | `"dihedral"` | which question this is |
| `points` | required | list of 4: [point](#point) | the four points, in order |

Example: `query { "ask": {"query":"dihedral","points":["H1","N1","B1","H4"]} }`

Answers the angle, in deg:

| Field | | Takes | Meaning |
|---|---|---|---|
| `answer` | required | an angle (`deg`, `rad`) | the angle, in deg |

### `axis_angle`

The angle between an axis and the direction from where it starts to a point: zero when the axis points at it.

| Field | | Takes | Meaning |
|---|---|---|---|
| `query` | required | `"axis_angle"` | which question this is |
| `axis` | required | [axis](#axis) | the axis |
| `to` | required | [point](#point) | the point |

Example: `query { "ask": {"query":"axis_angle","axis":{"lone_pair_of":"N1"},"to":"B1"} }`

Answers the angle, in deg:

| Field | | Takes | Meaning |
|---|---|---|---|
| `answer` | required | an angle (`deg`, `rad`) | the angle, in deg |

### `axis_direction`

Where an axis starts and which way it points: the axis itself, as `orient` and `axis_angle` take it.

| Field | | Takes | Meaning |
|---|---|---|---|
| `query` | required | `"axis_direction"` | which question this is |
| `axis` | required | [axis](#axis) | the axis |

Example: `query { "ask": {"query":"axis_direction","axis":{"lone_pair_of":"N1"}} }`

Answers the point it starts from (in A), its direction and whether its two ends are equal:

| Field | | Takes | Meaning |
|---|---|---|---|
| `answer` | required | `{ from, direction, two_sided }` | the point it starts from (in A), its direction and whether its two ends are equal |
| `answer.from` | required | a length with `[x, y, z]` (`A`, `bohr`) | the point the axis starts from |
| `answer.direction` | required | list of 3: number | which way it points: a vector of length one |
| `answer.two_sided` | required | `true` or `false` | true: the axis has no preferred end (the normal of a plane), and the opposite direction is as good |

### `bond`

Whether two atoms are bonded, by the engine's rule of distances.

| Field | | Takes | Meaning |
|---|---|---|---|
| `query` | required | `"bond"` | which question this is |
| `between` | required | list of 2: [selector](#selector) | the two atoms: each of the two selectors must name exactly one atom |

Example: `query { "ask": {"query":"bond","between":["N1","B1"]} }`

Answers whether they are bonded:

| Field | | Takes | Meaning |
|---|---|---|---|
| `answer` | required | `true` or `false` | whether they are bonded |

### `bonds`

The bonded pairs of atoms.

| Field | | Takes | Meaning |
|---|---|---|---|
| `query` | required | `"bonds"` | which question this is |
| `of` |  | [selector](#selector) | only the bonds that touch these atoms; not written: all bonds |

Example: `query { "ask": {"query":"bonds","of":"N1"} }`

Answers the bonded pairs, each as the ids of its two atoms:

| Field | | Takes | Meaning |
|---|---|---|---|
| `answer` | required | list of: list of 2: text | the bonded pairs, each as the ids of its two atoms |

### `composition`

The formulas of the fragments the world is in now.

| Field | | Takes | Meaning |
|---|---|---|---|
| `query` | required | `"composition"` | which question this is |

Example: `query { "ask": {"query":"composition"} }`

Answers the formulas, like "H3N + BH3":

| Field | | Takes | Meaning |
|---|---|---|---|
| `answer` | required | text | the formulas, like "H3N + BH3" |

### `fragments`

The fragments the world is in now, each with its formula and its atoms. A fragment is the atoms that bonds join together: a molecule, an ion, a radical, or an atom on its own. It is read from the bonds each time and has no name: name it by one of its atoms, { fragment_of: "N1" }.

| Field | | Takes | Meaning |
|---|---|---|---|
| `query` | required | `"fragments"` | which question this is |

Example: `query { "ask": {"query":"fragments"} }`

Answers the fragments:

| Field | | Takes | Meaning |
|---|---|---|---|
| `answer` | required | list of: `{ formula, atoms }` | the fragments |
| `answer.formula` | required | text | the formula of the fragment |
| `answer.atoms` | required | list of: text | the ids of its atoms |

### `near`

The atoms within a radius of a point.

| Field | | Takes | Meaning |
|---|---|---|---|
| `query` | required | `"near"` | which question this is |
| `point` | required | [point](#point) | the centre |
| `within` | required | a length (`A`, `bohr`) | the radius |

Example: `query { "ask": {"query":"near","point":"B1","within":{"unit":"A","amount":2.5}} }`

Answers the atoms, the nearest first:

| Field | | Takes | Meaning |
|---|---|---|---|
| `answer` | required | list of: `{ id, distance }` | the atoms, the nearest first |
| `answer.id` | required | text | the id of the atom |
| `answer.distance` | required | a length (`A`, `bohr`) | how far it is from the point |

### `contacts`

The closest pairs of atoms that are not bonded, with how far they overlap: between the molecules of the world, or between two sets.

| Field | | Takes | Meaning |
|---|---|---|---|
| `query` | required | `"contacts"` | which question this is |
| `of` |  | [selector](#selector) | one set of atoms; not written: between the molecules of the world |
| `with` |  | [selector](#selector) | the other set; not written: every atom that is not in `of` |

Example: `query { "ask": {"query":"contacts","of":{"fragment_of":"N1"},"with":{"fragment_of":"B1"}} }`

Answers the pairs, the most overlapping first:

| Field | | Takes | Meaning |
|---|---|---|---|
| `answer` | required | list of: `{ atoms, distance, vdw_sum, overlap }` | the pairs, the most overlapping first |
| `answer.atoms` | required | list of 2: text | the ids of the two atoms |
| `answer.distance` | required | a length (`A`, `bohr`) | how far apart they are |
| `answer.vdw_sum` | required | a length (`A`, `bohr`) | the sum of their van der Waals radii |
| `answer.overlap` | required | a length (`A`, `bohr`) | how far the two spheres overlap: above zero is a clash, below zero a gap |

### `interaction`

How two sets of atoms interact: the energy of the two together less that of each alone, and the force between them. It costs up to four calculations: one made already for atoms that have not moved since is not made again.

| Field | | Takes | Meaning |
|---|---|---|---|
| `query` | required | `"interaction"` | which question this is |
| `of` | required | [selector](#selector) | one set of atoms |
| `with` |  | [selector](#selector) | the other set; not written: every atom that is not in `of` |

Example: `query { "ask": {"query":"interaction","of":{"fragment_of":"N1"},"with":{"fragment_of":"B1"}} }`

Answers how the two interact:

| Field | | Takes | Meaning |
|---|---|---|---|
| `answer` | required | `{ energy, force, force_in_words, charges, unpaired }` | how the two interact |
| `answer.energy` | required | an energy (`kcal_mol`, `kJ_mol`, `eV`, `Eh`) | the energy of the two together less that of each alone: negative when they hold together |
| `answer.force` | required | a force (`kcal_mol_A`, `Eh_bohr`) | the force between them along the line of their centres: positive pushes them apart |
| `answer.force_in_words` | required | `"pushes apart"` or `"pulls together"` or `"about zero"` | what the force does |
| `answer.charges` | required | list of 2: whole number | the charge each of the two sets was computed with on its own |
| `answer.unpaired` | required | list of 2: whole number | the unpaired electrons each was computed with on its own |

### `collision`

How two sets of atoms move relative to each other.

| Field | | Takes | Meaning |
|---|---|---|---|
| `query` | required | `"collision"` | which question this is |
| `of` | required | [selector](#selector) | one set of atoms |
| `with` |  | [selector](#selector) | the other set; not written: every atom that is not in `of` |

Example: `query { "ask": {"query":"collision","of":{"fragment_of":"N1"},"with":{"fragment_of":"B1"}} }`

Answers how the two move:

| Field | | Takes | Meaning |
|---|---|---|---|
| `answer` | required | `{ distance, closing_speed, kinetic, kinetic_along_line, impact, thermal? }` | how the two move |
| `answer.distance` | required | a length (`A`, `bohr`) | how far apart the centres of mass are |
| `answer.closing_speed` | required | a velocity (`A_fs`, `A_ps`, `au`) | how quickly they approach; negative: they recede |
| `answer.kinetic` | required | an energy (`kcal_mol`, `kJ_mol`, `eV`, `Eh`) | the kinetic energy of the relative motion of the centres of mass |
| `answer.kinetic_along_line` | required | an energy (`kcal_mol`, `kJ_mol`, `eV`, `Eh`) | the part of it along the line of the centres; negative: they recede |
| `answer.impact` | required | a length (`A`, `bohr`), or `null` | how far from the other's centre the motion aims; null: they do not move relative to each other |
| `answer.thermal` |  | an energy (`kcal_mol`, `kJ_mol`, `eV`, `Eh`) | 3/2 kT at the thermostat's temperature, for scale; not there without a thermostat |

### `charges`

The charges of atoms (Mulliken), from a calculation of the whole world.

| Field | | Takes | Meaning |
|---|---|---|---|
| `query` | required | `"charges"` | which question this is |
| `of` |  | [selector](#selector) | the atoms; not written: all of them |

Example: `query { "ask": {"query":"charges","of":{"fragment_of":"N1"}} }`

Answers the charge of each atom, by its id:

| Field | | Takes | Meaning |
|---|---|---|---|
| `answer` | required | by name: number | the charge of each atom, by its id |

### `part`

The charge and the unpaired electrons a part of the world would leave with: what `remove` should be told.

| Field | | Takes | Meaning |
|---|---|---|---|
| `query` | required | `"part"` | which question this is |
| `of` | required | [selector](#selector) | the atoms of the part |

Example: `query { "ask": {"query":"part","of":{"fragment_of":"B1"}} }`

Answers what the part would leave with:

| Field | | Takes | Meaning |
|---|---|---|---|
| `answer` | required | `{ charge, unpaired }` | what the part would leave with |
| `answer.charge` | required | whole number | the charge the part would leave with |
| `answer.unpaired` | required | whole number | the unpaired electrons it would leave with: the spin the world has on its atoms, to the nearest number its electron count allows |

### `levels`

The energy levels of the electrons of the world, and the two between which it gives and takes electrons. It costs one calculation with the orbitals, which `orbital`, `bond_order`, `bond_orders`, `spins` and `dipole` share.

| Field | | Takes | Meaning |
|---|---|---|---|
| `query` | required | `"levels"` | which question this is |
| `of` |  | [selector](#selector) | the atoms whose levels these are, computed on their own without the rest of the world: a molecule, a part of one, an atom; not written: the whole world |

Example: `query { "ask": {"query":"levels","of":{"fragment_of":"N1"}} }`

Answers the levels, the lowest first, with their energies in eV:

| Field | | Takes | Meaning |
|---|---|---|---|
| `answer` | required | `{ homo, lumo, gap, levels }` | the levels, the lowest first, with their energies in eV |
| `answer.homo` | required | whole number, not negative, or `null` | the number of the highest level that holds at least half an electron: where the world gives electrons from; null: it has no electrons |
| `answer.lumo` | required | whole number, not negative, or `null` | the number of the lowest level with room for at least half an electron more: where the world takes electrons into; null: every level is full. A level for both spins with one electron is both `homo` and `lumo` |
| `answer.gap` | required | an energy (`kcal_mol`, `kJ_mol`, `eV`, `Eh`), or `null` | the energy of `lumo` less that of `homo`; null: one of the two is not there |
| `answer.levels` | required | list of: `{ number, energy, spin, electrons, unpaired }` | every level, the lowest first |
| `answer.levels.number` | required | whole number, not negative | the number of the level: 1 is the lowest |
| `answer.levels.energy` | required | an energy (`kcal_mol`, `kJ_mol`, `eV`, `Eh`) | its energy |
| `answer.levels.spin` | required | `"both"` or `"up"` or `"down"` | which electrons the level is for. `both`: the two spins share their levels, and the level holds up to two electrons. `up` or `down`: each spin has levels of its own, with their own energies and shapes, and the level holds up to one; so it is in a world with unpaired electrons computed with g-xTB |
| `answer.levels.electrons` | required | number | the electrons in it: 0 to 2 in a level for both spins, 0 to 1 in a level for one |
| `answer.levels.unpaired` | required | number | how many more of them have spin up than spin down |

### `orbital`

What one level is made of: its share on each atom and shell, the atoms it holds together or pushes apart, and whether that makes it bonding.

| Field | | Takes | Meaning |
|---|---|---|---|
| `query` | required | `"orbital"` | which question this is |
| `level` | required | whole number, not negative, or `"homo"` or `"lumo"` | which level: its number as `levels` gives it (1 is the lowest), or `homo` or `lumo` |
| `of` |  | [selector](#selector) | the atoms whose levels these are, computed on their own without the rest of the world: a molecule, a part of one, an atom; not written: the whole world |

Example: `query { "ask": {"query":"orbital","level":"homo"} }`

Answers what the level is made of:

| Field | | Takes | Meaning |
|---|---|---|---|
| `answer` | required | `{ number, energy, spin, electrons, unpaired, character, on_atoms, between_atoms }` | what the level is made of |
| `answer.number` | required | whole number, not negative | the number of the level: 1 is the lowest |
| `answer.energy` | required | an energy (`kcal_mol`, `kJ_mol`, `eV`, `Eh`) | its energy |
| `answer.spin` | required | `"both"` or `"up"` or `"down"` | which electrons the level is for. `both`: the two spins share their levels, and the level holds up to two electrons. `up` or `down`: each spin has levels of its own, with their own energies and shapes, and the level holds up to one; so it is in a world with unpaired electrons computed with g-xTB |
| `answer.electrons` | required | number | the electrons in it: 0 to 2 in a level for both spins, 0 to 1 in a level for one |
| `answer.unpaired` | required | number | how many more of them have spin up than spin down |
| `answer.character` | required | `"bonding"` or `"antibonding"` or `"bonding and antibonding"` or `"nonbonding"` | what the level does between atoms |
| `answer.on_atoms` | required | list of: `{ atom, share, shells }` | the atoms the level is on, the one with the largest share first |
| `answer.on_atoms.atom` | required | text | the id of the atom |
| `answer.on_atoms.share` | required | number | how much of the level is on the atom: the shares of all atoms add up to 1 |
| `answer.on_atoms.shells` | required | by name: number | that share by the shells of the atom that have some of it: `2s`, `2p` |
| `answer.between_atoms` | required | list of: `{ atoms, overlap }` | the pairs of atoms the level holds together or pushes apart, the strongest first |
| `answer.between_atoms.atoms` | required | list of 2: text | the ids of the two atoms |
| `answer.between_atoms.overlap` | required | number | what the two have in common in the level: above zero an electron of the level holds them together, below zero it pushes them apart |

### `bond_order`

The bond order of two atoms, from the electrons: about 1 for a single bond, near 0 for none. `bond` goes by the distance instead.

| Field | | Takes | Meaning |
|---|---|---|---|
| `query` | required | `"bond_order"` | which question this is |
| `between` | required | list of 2: [selector](#selector) | the two atoms: each of the two selectors must name exactly one atom |

Example: `query { "ask": {"query":"bond_order","between":["N1","B1"]} }`

Answers the bond order:

| Field | | Takes | Meaning |
|---|---|---|---|
| `answer` | required | number | the bond order |

### `bond_orders`

The bond orders of the pairs of atoms that share electrons.

| Field | | Takes | Meaning |
|---|---|---|---|
| `query` | required | `"bond_orders"` | which question this is |
| `of` |  | [selector](#selector) | only the pairs that have one of these atoms; not written: all pairs |

Example: `query { "ask": {"query":"bond_orders","of":"N1"} }`

Answers the pairs, each with the ids of its two atoms and their bond order:

| Field | | Takes | Meaning |
|---|---|---|---|
| `answer` | required | list of: `{ atoms, order }` | the pairs, each with the ids of its two atoms and their bond order |
| `answer.atoms` | required | list of 2: text | the ids of the two atoms |
| `answer.order` | required | number | their bond order |

### `spins`

The spin on atoms: where the unpaired electrons of the world sit.

| Field | | Takes | Meaning |
|---|---|---|---|
| `query` | required | `"spins"` | which question this is |
| `of` |  | [selector](#selector) | the atoms; not written: all of them |

Example: `query { "ask": {"query":"spins","of":{"fragment_of":"N1"}} }`

Answers the spin on each atom, by its id:

| Field | | Takes | Meaning |
|---|---|---|---|
| `answer` | required | by name: number | the spin on each atom, by its id |

### `dipole`

The dipole moment of the whole world.

| Field | | Takes | Meaning |
|---|---|---|---|
| `query` | required | `"dipole"` | which question this is |

Example: `query { "ask": {"query":"dipole"} }`

Answers the dipole moment and its size, in D:

| Field | | Takes | Meaning |
|---|---|---|---|
| `answer` | required | `{ moment, size }` | the dipole moment and its size, in D |
| `answer.moment` | required | a dipole moment with `[x, y, z]` (`D`, `e_bohr`) | the dipole moment: its three components |
| `answer.size` | required | a dipole moment (`D`, `e_bohr`) | how large it is |

### `energy`

The energy of the world.

| Field | | Takes | Meaning |
|---|---|---|---|
| `query` | required | `"energy"` | which question this is |

Example: `query { "ask": {"query":"energy"} }`

Answers the energies, in Eh:

| Field | | Takes | Meaning |
|---|---|---|---|
| `answer` | required | `{ potential, kinetic, total }` | the energies, in Eh |
| `answer.potential` | required | an energy (`kcal_mol`, `kJ_mol`, `eV`, `Eh`) | the calculator's energy plus the wall's |
| `answer.kinetic` | required | an energy (`kcal_mol`, `kJ_mol`, `eV`, `Eh`) | the energy of the motion of the atoms |
| `answer.total` | required | an energy (`kcal_mol`, `kJ_mol`, `eV`, `Eh`) | the two together |

### `temperature`

The temperature of the world, from the motion of its atoms.

| Field | | Takes | Meaning |
|---|---|---|---|
| `query` | required | `"temperature"` | which question this is |

Example: `query { "ask": {"query":"temperature"} }`

Answers the temperature, in K:

| Field | | Takes | Meaning |
|---|---|---|---|
| `answer` | required | a temperature (`K`) | the temperature, in K |

### `model`

How the world is computed, as it stands now: the calculator and its settings, the time step, the thermostat, the wall.

| Field | | Takes | Meaning |
|---|---|---|---|
| `query` | required | `"model"` | which question this is |

Example: `query { "ask": {"query":"model"} }`

Answers the model, as a scenario writes it:

| Field | | Takes | Meaning |
|---|---|---|---|
| `answer` | required | `{ calculator, dynamics, wall?, rng }` | the model, as a scenario writes it |
| `answer.calculator` | required | `{ name, settings }` | what gives the energy of the atoms and the forces on them |
| `answer.calculator.name` | required | text | the name of a calculator the engine has; the query `calculator` lists them |
| `answer.calculator.settings` | required | as described | the settings of that calculator, all of them. Which there are depends on the calculator; write {} for one that has none |
| `answer.dynamics` | required | `{ integrator, dt, thermostat? }` | how the atoms are moved |
| `answer.dynamics.integrator` | required | `"BAOAB"` | the scheme of a time step |
| `answer.dynamics.dt` | required | a time (`fs`, `ps`) | the time step |
| `answer.dynamics.thermostat` |  | `{ type, temperature, tau, remove_drift, seed }`, or `null` | what holds the temperature, or null for none: the energy is then conserved |
| `answer.dynamics.thermostat.type` | required | `"langevin"` | the kind of thermostat |
| `answer.dynamics.thermostat.temperature` | required | a temperature (`K`) | the temperature it holds |
| `answer.dynamics.thermostat.tau` | required | a time (`fs`, `ps`) | how quickly it acts: the time over which a velocity is forgotten |
| `answer.dynamics.thermostat.remove_drift` | required | `true` or `false` | take away the drift of the whole after the kicks, which do not conserve momentum |
| `answer.dynamics.thermostat.seed` | required | whole number, not negative | what the stream of random kicks begins from |
| `answer.wall` |  | `{ center, radius, k }`, or `null` | a soft spherical wall that keeps the atoms together, or null for none |
| `answer.wall.center` | required | a length with `[x, y, z]` (`A`, `bohr`) | the centre of the wall |
| `answer.wall.radius` | required | a length (`A`, `bohr`) | the radius beyond which a nucleus is pulled back |
| `answer.wall.k` | required | a stiffness (`kcal_mol_A2`, `Eh_bohr2`) | how hard it pulls back for every unit of length squared beyond the radius |
| `answer.rng` | required | `{ algorithm }` | where the random numbers come from |
| `answer.rng.algorithm` | required | `"mulberry32"` | the algorithm of the random streams |

### `calculator`

The calculator of this world: which it is, its settings as they stand, and what each setting takes and means. Read this before changing a setting with `set`.

| Field | | Takes | Meaning |
|---|---|---|---|
| `query` | required | `"calculator"` | which question this is |

Example: `query { "ask": {"query":"calculator"} }`

Answers the calculator and what can be set:

| Field | | Takes | Meaning |
|---|---|---|---|
| `answer` | required | `{ name, about, settings, may_be_set, engine_has }` | the calculator and what can be set |
| `answer.name` | required | text | which calculator it is |
| `answer.about` | required | text | what it is |
| `answer.settings` | required | as described | its settings as they stand |
| `answer.may_be_set` | required | as described | the settings there are, as a JSON Schema: what each takes and means |
| `answer.engine_has` | required | list of: text | the names of the calculators the engine has, one of which a scenario names |

### `status`

The state of the run: whether it goes on, when it started, which events have happened and which are still waited for.

| Field | | Takes | Meaning |
|---|---|---|---|
| `query` | required | `"status"` | which question this is |

Example: `query { "ask": {"query":"status"} }`

Answers the state of the run and its events:

| Field | | Takes | Meaning |
|---|---|---|---|
| `answer` | required | `{ state, on?, failure?, started, happened, waiting_for }` | the state of the run and its events |
| `answer.state` | required | `"ready"` or `"paused"` or `"stalled"` or `"failed"` | ready: nothing stops the run, and `run` lets it go on. paused: events that pause the run happened; `resume`, then `run`. stalled: the calculator failed on a step; `set` a setting of the calculator, `retry`, then `run`. failed: the run cannot go on |
| `answer.on` |  | list of: text | with paused: the names of the events the run paused on |
| `answer.failure` |  | text | with stalled and failed: what went wrong |
| `answer.started` | required | [moment](#moment) | the boundary the run started at |
| `answer.happened` | required | by name: [moment](#moment) | the events that have happened, by name, each with its moment |
| `answer.waiting_for` | required | list of: text | the names of the events still looked for |

### `molecules`

The molecules of the scenario, which `add` may name.

| Field | | Takes | Meaning |
|---|---|---|---|
| `query` | required | `"molecules"` | which question this is |

Example: `query { "ask": {"query":"molecules"} }`

Answers the names:

| Field | | Takes | Meaning |
|---|---|---|---|
| `answer` | required | list of: text | the names |

## The actions

Each is the `do` of the tool `act`, and an item of the setup of a scenario: `action` says which it is. Beside `do`, `report: false` leaves out the report. The reply to every action is `{ at, resolved, events, report }`; below, `report` is what each action reports.

### `add`

Brings a molecule into the world. The engine names the new atoms: the symbol of the element and the next number no atom of that element has had (H7, H8). The report says which ids they got: they are how the new atoms are named afterwards.

| Field | | Takes | Meaning |
|---|---|---|---|
| `action` | required | `"add"` | which action this is |
| `molecule` | required | text, or `{ charge, elements, positions, name?, source?, about? }` | the molecule to bring: the name of one of the scenario's molecules (the query `molecules` lists them), or the molecule itself |
| `molecule.charge` | required | whole number | the charge of the molecule; adding it changes the charge of the world by this much |
| `molecule.elements` | required | list of: the symbol of an element | the elements of its atoms |
| `molecule.positions` | required | a length with `[x, y, z]` for each atom (`A`, `bohr`) | where its atoms are, one position for each, in any place and orientation: the action moves the molecule to where it should be |
| `molecule.name` |  | text | what the molecule is called |
| `molecule.source` |  | text | where the geometry came from: a note |
| `molecule.about` |  | text | a note |
| `center` | required | a length with `[x, y, z]` (`A`, `bohr`) | where the centroid of the molecule goes |
| `may_bond` |  | `true` or `false` | true: the atoms may end so close to others that they bond to them. Not written, an action that would bond a moved atom to one it was not bonded to is refused, with the pairs and their distances |

Example: `act { "do": {"action":"add","molecule":{"charge":0,"elements":["H","H"],"positions":{"unit":"A","amount":[[0,0,0],[0.74,0,0]]}},"center":{"unit":"A","amount":[0,6,0]}} }`

Reports the new atoms, and what placing them left behind:

| Field | | Takes | Meaning |
|---|---|---|---|
| `report` | required | `{ atoms, world_charge, world_unpaired, bonds_changed?, contacts?, interaction? }`, or `null` | the new atoms, and what placing them left behind |
| `report.atoms` | required | list of: text | the ids the engine gave the new atoms |
| `report.world_charge` | required | whole number | the charge the whole world has now |
| `report.world_unpaired` | required | whole number | the unpaired electrons the whole world has now |
| `report.bonds_changed` |  | list of: `{ type, atoms }` | the bonds the action made or broke |
| `report.bonds_changed.type` | required | `"bond-formed"` or `"bond-broken"` | whether the bond formed or broke |
| `report.bonds_changed.atoms` | required | list of 2: text | the ids of the two atoms |
| `report.contacts` |  | list of: `{ atoms, distance, vdw_sum, overlap }` | the closest pairs between the moved atoms and the rest, the most overlapping first |
| `report.contacts.atoms` | required | list of 2: text | the ids of the two atoms |
| `report.contacts.distance` | required | a length (`A`, `bohr`) | how far apart they are |
| `report.contacts.vdw_sum` | required | a length (`A`, `bohr`) | the sum of their van der Waals radii |
| `report.contacts.overlap` | required | a length (`A`, `bohr`) | how far the two spheres overlap: above zero is a clash, below zero a gap |
| `report.interaction` |  | `{ energy, force, force_in_words, charges, unpaired }`, or `{ error }` | how the moved atoms and the rest interact now, as the query `interaction` answers |
| `report.interaction.energy` | required | an energy (`kcal_mol`, `kJ_mol`, `eV`, `Eh`) | the energy of the two together less that of each alone: negative when they hold together |
| `report.interaction.force` | required | a force (`kcal_mol_A`, `Eh_bohr`) | the force between them along the line of their centres: positive pushes them apart |
| `report.interaction.force_in_words` | required | `"pushes apart"` or `"pulls together"` or `"about zero"` | what the force does |
| `report.interaction.charges` | required | list of 2: whole number | the charge each of the two sets was computed with on its own |
| `report.interaction.unpaired` | required | list of 2: whole number | the unpaired electrons each was computed with on its own |
| `report.interaction.error` | required | text | why the interaction could not be worked out |

### `remove`

Takes atoms out of the world. They stay listed, as gone, and their ids are never given again.

| Field | | Takes | Meaning |
|---|---|---|---|
| `action` | required | `"remove"` | which action this is |
| `what` | required | [selector](#selector) | the atoms to take out; they stay listed, as gone, and keep their ids |
| `charge` | required | whole number | the charge the atoms take with them: the charge of the world falls by this much. The engine cannot know it; the query `part` gives an estimate |
| `unpaired` |  | whole number | the unpaired electrons the atoms take with them; not written: the fewest their electron count allows (none, or one if it is odd). Write it where more leave: an oxygen molecule takes two. The query `part` gives an estimate |

Example: `act { "do": {"action":"remove","what":{"fragment_of":"B1"},"charge":0} }`

Reports the atoms that left, and the charge and spin of the world now:

| Field | | Takes | Meaning |
|---|---|---|---|
| `report` | required | `{ removed, world_charge, world_unpaired }`, or `null` | the atoms that left, and the charge and spin of the world now |
| `report.removed` | required | list of: text | the ids of the atoms that left |
| `report.world_charge` | required | whole number | the charge the whole world has now |
| `report.world_unpaired` | required | whole number | the unpaired electrons the whole world has now |

### `place`

Moves atoms, without turning them, so that a point of theirs lands at a target.

| Field | | Takes | Meaning |
|---|---|---|---|
| `action` | required | `"place"` | which action this is |
| `what` | required | [selector](#selector) | the atoms to move; they are shifted together, without turning |
| `at` | required | a length with `[x, y, z]` (`A`, `bohr`), or `{ from, distance, along? }` | where the anchor lands: a position, or a distance from a point |
| `at.from` | required | [point](#point) | the point the distance is measured from |
| `at.distance` | required | a length (`A`, `bohr`) | how far from that point |
| `at.along` |  | [axis](#axis), or [point](#point) | which way from that point: along an axis, or towards a point; not written: the direction the anchor is in already |
| `anchor` |  | [point](#point) | the point of the moved atoms that lands at the target; not written: their centroid |
| `may_bond` |  | `true` or `false` | true: the atoms may end so close to others that they bond to them. Not written, an action that would bond a moved atom to one it was not bonded to is refused, with the pairs and their distances |

Example: `act { "do": {"action":"place","what":{"fragment_of":"B1"},"at":{"from":"N1","distance":{"unit":"A","amount":4},"along":{"lone_pair_of":"N1"}}} }`

Reports what placing the atoms left behind:

| Field | | Takes | Meaning |
|---|---|---|---|
| `report` | required | `{ bonds_changed?, contacts?, interaction? }`, or `null` | what placing the atoms left behind |
| `report.bonds_changed` |  | list of: `{ type, atoms }` | the bonds the action made or broke |
| `report.bonds_changed.type` | required | `"bond-formed"` or `"bond-broken"` | whether the bond formed or broke |
| `report.bonds_changed.atoms` | required | list of 2: text | the ids of the two atoms |
| `report.contacts` |  | list of: `{ atoms, distance, vdw_sum, overlap }` | the closest pairs between the moved atoms and the rest, the most overlapping first |
| `report.contacts.atoms` | required | list of 2: text | the ids of the two atoms |
| `report.contacts.distance` | required | a length (`A`, `bohr`) | how far apart they are |
| `report.contacts.vdw_sum` | required | a length (`A`, `bohr`) | the sum of their van der Waals radii |
| `report.contacts.overlap` | required | a length (`A`, `bohr`) | how far the two spheres overlap: above zero is a clash, below zero a gap |
| `report.interaction` |  | `{ energy, force, force_in_words, charges, unpaired }`, or `{ error }` | how the moved atoms and the rest interact now, as the query `interaction` answers |
| `report.interaction.energy` | required | an energy (`kcal_mol`, `kJ_mol`, `eV`, `Eh`) | the energy of the two together less that of each alone: negative when they hold together |
| `report.interaction.force` | required | a force (`kcal_mol_A`, `Eh_bohr`) | the force between them along the line of their centres: positive pushes them apart |
| `report.interaction.force_in_words` | required | `"pushes apart"` or `"pulls together"` or `"about zero"` | what the force does |
| `report.interaction.charges` | required | list of 2: whole number | the charge each of the two sets was computed with on its own |
| `report.interaction.unpaired` | required | list of 2: whole number | the unpaired electrons each was computed with on its own |
| `report.interaction.error` | required | text | why the interaction could not be worked out |

### `orient`

Turns atoms about the point an axis starts from, so that the axis points at a target. That point stays where it is, and every other atom that is turned moves: a lone pair starts at its atom, the normal of planar atoms at their centroid, { from, to } at `from`. So what was aimed earlier at one of the atoms turned now may be a little off afterwards. Aim at what the turn leaves in place (for a normal, the planar atoms as a whole and not one of them), or do that aiming last.

| Field | | Takes | Meaning |
|---|---|---|---|
| `action` | required | `"orient"` | which action this is |
| `what` | required | [selector](#selector) | the atoms to turn, about the point the axis starts from: that point stays, the other atoms move |
| `axis` | required | [axis](#axis) | the axis that is to point at the target |
| `toward` | required | [point](#point) | the point the axis is turned to |
| `roll` |  | `{ atom, toward }` | then turn about that line until an atom faces a point as well as it can |
| `roll.atom` | required | [selector](#selector) | a selector that names exactly one atom |
| `roll.toward` | required | [point](#point) | the point that atom is to face |
| `may_bond` |  | `true` or `false` | true: the atoms may end so close to others that they bond to them. Not written, an action that would bond a moved atom to one it was not bonded to is refused, with the pairs and their distances |

Example: `act { "do": {"action":"orient","what":{"fragment_of":"B1"},"axis":{"normal_of":{"fragment_of":"B1"}},"toward":"N1"} }`

Reports how far the atoms were turned, and what that left behind:

| Field | | Takes | Meaning |
|---|---|---|---|
| `report` | required | `{ turned, rolled, axis_to_target, bonds_changed?, contacts?, interaction? }`, or `null` | how far the atoms were turned, and what that left behind |
| `report.turned` | required | an angle (`deg`, `rad`) | how far the atoms were turned |
| `report.rolled` | required | an angle (`deg`, `rad`) | how far they were then rolled about the axis |
| `report.axis_to_target` | required | an angle (`deg`, `rad`) | how far the axis is from pointing at the target after all: zero when it could |
| `report.bonds_changed` |  | list of: `{ type, atoms }` | the bonds the action made or broke |
| `report.bonds_changed.type` | required | `"bond-formed"` or `"bond-broken"` | whether the bond formed or broke |
| `report.bonds_changed.atoms` | required | list of 2: text | the ids of the two atoms |
| `report.contacts` |  | list of: `{ atoms, distance, vdw_sum, overlap }` | the closest pairs between the moved atoms and the rest, the most overlapping first |
| `report.contacts.atoms` | required | list of 2: text | the ids of the two atoms |
| `report.contacts.distance` | required | a length (`A`, `bohr`) | how far apart they are |
| `report.contacts.vdw_sum` | required | a length (`A`, `bohr`) | the sum of their van der Waals radii |
| `report.contacts.overlap` | required | a length (`A`, `bohr`) | how far the two spheres overlap: above zero is a clash, below zero a gap |
| `report.interaction` |  | `{ energy, force, force_in_words, charges, unpaired }`, or `{ error }` | how the moved atoms and the rest interact now, as the query `interaction` answers |
| `report.interaction.energy` | required | an energy (`kcal_mol`, `kJ_mol`, `eV`, `Eh`) | the energy of the two together less that of each alone: negative when they hold together |
| `report.interaction.force` | required | a force (`kcal_mol_A`, `Eh_bohr`) | the force between them along the line of their centres: positive pushes them apart |
| `report.interaction.force_in_words` | required | `"pushes apart"` or `"pulls together"` or `"about zero"` | what the force does |
| `report.interaction.charges` | required | list of 2: whole number | the charge each of the two sets was computed with on its own |
| `report.interaction.unpaired` | required | list of 2: whole number | the unpaired electrons each was computed with on its own |
| `report.interaction.error` | required | text | why the interaction could not be worked out |

### `push`

Sends atoms at a target with a collision energy. Only the pushed atoms change: their centre of mass gets the velocity that carries it at the target.

| Field | | Takes | Meaning |
|---|---|---|---|
| `action` | required | `"push"` | which action this is |
| `what` | required | [selector](#selector) | the atoms to send; only they change, and the motion inside them is kept |
| `toward` | required | [selector](#selector) | the target they are sent at; it is left as it was |
| `energy` | required | an energy (`kcal_mol`, `kJ_mol`, `eV`, `Eh`) | the collision energy: the kinetic energy of the motion relative to the target, as the target moves now. Zero: they move along with the target |
| `impact` |  | a length (`A`, `bohr`) | how far from the centre of the target the motion aims; not written: head on |
| `side` |  | [point](#point) | which way the aim is off centre: towards this point. It needs `impact` |

Example: `act { "do": {"action":"push","what":{"fragment_of":"N1"},"toward":{"fragment_of":"B1"},"energy":{"unit":"kcal_mol","amount":3}} }`

Reports how the two move now:

| Field | | Takes | Meaning |
|---|---|---|---|
| `report` | required | `{ collision }`, or `null` | how the two move now |
| `report.collision` | required | `{ distance, closing_speed, kinetic, kinetic_along_line, impact, thermal? }` | how the two move now, as the query `collision` answers |
| `report.collision.distance` | required | a length (`A`, `bohr`) | how far apart the centres of mass are |
| `report.collision.closing_speed` | required | a velocity (`A_fs`, `A_ps`, `au`) | how quickly they approach; negative: they recede |
| `report.collision.kinetic` | required | an energy (`kcal_mol`, `kJ_mol`, `eV`, `Eh`) | the kinetic energy of the relative motion of the centres of mass |
| `report.collision.kinetic_along_line` | required | an energy (`kcal_mol`, `kJ_mol`, `eV`, `Eh`) | the part of it along the line of the centres; negative: they recede |
| `report.collision.impact` | required | a length (`A`, `bohr`), or `null` | how far from the other's centre the motion aims; null: they do not move relative to each other |
| `report.collision.thermal` |  | an energy (`kcal_mol`, `kJ_mol`, `eV`, `Eh`) | 3/2 kT at the thermostat's temperature, for scale; not there without a thermostat |

### `thermalize`

Gives atoms thermal velocities at exactly a temperature, without drift.

| Field | | Takes | Meaning |
|---|---|---|---|
| `action` | required | `"thermalize"` | which action this is |
| `temperature` | required | a temperature (`K`) | the temperature the velocities are given at, exactly, without drift |
| `seed` | required | whole number, not negative | the same seed gives the same velocities |
| `what` |  | [selector](#selector) | the atoms that get velocities; not written: all of them |

Example: `act { "do": {"action":"thermalize","temperature":{"unit":"K","amount":300},"seed":7} }`

Reports the temperature that was given:

| Field | | Takes | Meaning |
|---|---|---|---|
| `report` | required | `{ temperature }`, or `null` | the temperature that was given |
| `report.temperature` | required | a temperature (`K`) | the temperature of the atoms that were given velocities |

### `shake`

Shakes molecules, each on its own, at a temperature for a while, and lays each back onto its place: they get a thermal inner geometry and motion and keep their arrangement.

| Field | | Takes | Meaning |
|---|---|---|---|
| `action` | required | `"shake"` | which action this is |
| `molecules` | required | list of: [selector](#selector) | the molecules to shake: a list, and each item is one molecule, shaken on its own and laid back onto its place |
| `temperature` | required | a temperature (`K`) | the temperature they are shaken at |
| `duration` | required | a time (`fs`, `ps`) | how long each molecule is shaken; zero: nothing happens |
| `seed` | required | whole number, not negative | the same seed gives the same shaking |
| `tau` |  | a time (`fs`, `ps`) | how quickly the thermostat acts while shaking; not written: as the model's |
| `charges` |  | list of: whole number | the charge of each molecule on its own, in the order of `molecules`; not written: the charge each has in the world, which costs up to one calculation |
| `unpaired` |  | list of: whole number | the unpaired electrons of each molecule on its own; not written: the fewest its electrons allow |

Example: `act { "do": {"action":"shake","molecules":[{"fragment_of":"N1"},{"fragment_of":"B1"}],"temperature":{"unit":"K","amount":300},"duration":{"unit":"fs","amount":20},"seed":1} }`

Reports what was shaken and what was not:

| Field | | Takes | Meaning |
|---|---|---|---|
| `report` | required | `{ shaken, notes? }`, or `null` | what was shaken and what was not |
| `report.shaken` | required | list of: `{ formula, atoms, charge, unpaired }` | the molecules that were shaken |
| `report.shaken.formula` | required | text | the formula of the molecule |
| `report.shaken.atoms` | required | list of: text | the ids of its atoms |
| `report.shaken.charge` | required | whole number | the charge it was taken to have on its own |
| `report.shaken.unpaired` | required | whole number | the unpaired electrons it was taken to have |
| `report.notes` |  | list of: text | what was not shaken, and why |

### `set`

Changes how the world is computed: the settings of the calculator, the time step, the thermostat, the wall, or the charge and spin of the whole world. Only what is to change is written.

| Field | | Takes | Meaning |
|---|---|---|---|
| `action` | required | `"set"` | which action this is |
| `calculator` |  | `{ settings }` | new settings of the calculator. The calculators are made anew with them, and begin the electrons from scratch |
| `calculator.settings` | required | as described | the settings to change, by their names; the others stay. Which settings there are depends on the calculator: the query `calculator` describes them |
| `dynamics` |  | `{ dt?, thermostat? }` | how the atoms are moved |
| `dynamics.dt` |  | a time (`fs`, `ps`) | the time step |
| `dynamics.thermostat` |  | `{ type?, temperature?, tau?, remove_drift?, seed? }`, or `null` | the fields of the thermostat to change, or null to take it away |
| `dynamics.thermostat.type` |  | `"langevin"` | the kind of thermostat |
| `dynamics.thermostat.temperature` |  | a temperature (`K`) | the temperature it holds |
| `dynamics.thermostat.tau` |  | a time (`fs`, `ps`) | how quickly it acts: the time over which a velocity is forgotten |
| `dynamics.thermostat.remove_drift` |  | `true` or `false` | take away the drift of the whole after the kicks |
| `dynamics.thermostat.seed` |  | whole number, not negative | start a new stream of random kicks from this seed |
| `thermostat` |  | `{ type?, temperature?, tau?, remove_drift?, seed? }`, or `null` | short for dynamics.thermostat: the fields to change, or null to take it away |
| `thermostat.type` |  | `"langevin"` | the kind of thermostat |
| `thermostat.temperature` |  | a temperature (`K`) | the temperature it holds |
| `thermostat.tau` |  | a time (`fs`, `ps`) | how quickly it acts: the time over which a velocity is forgotten |
| `thermostat.remove_drift` |  | `true` or `false` | take away the drift of the whole after the kicks |
| `thermostat.seed` |  | whole number, not negative | start a new stream of random kicks from this seed |
| `wall` |  | `{ center?, radius?, k? }`, or `null` | the soft spherical wall: the fields to change, or null to take it away |
| `wall.center` |  | a length with `[x, y, z]` (`A`, `bohr`) | the centre of the wall |
| `wall.radius` |  | a length (`A`, `bohr`) | the radius beyond which it pushes back |
| `wall.k` |  | a stiffness (`kcal_mol_A2`, `Eh_bohr2`) | how hard it pushes back for every unit of length squared beyond the radius |
| `world_charge` |  | whole number | the charge of the whole world |
| `world_unpaired` |  | whole number | the number of unpaired electrons of the whole world |

Example: `act { "do": {"action":"set","thermostat":{"temperature":{"unit":"K","amount":350}}} }`

Reports nothing:

| Field | | Takes | Meaning |
|---|---|---|---|
| `report` | required | `null`, or `null` | nothing |

## How things are written

### selector

Atoms. A text is the id of an atom ("N1"). An object picks atoms by what they are now. A list is the atoms of all its items together. Groups of atoms have no names: a whole molecule is { fragment_of: one of its atoms }.

| Written | |
|---|---|
| text | |
| `{ bonded_to, element? }` | `bonded_to`: the atoms bonded now to these, and not among them; `element`: only the atoms of this element; not written: of any element |
| `{ nearest_to, element? }` | `nearest_to`: the one atom nearest to the centroid of these, and not among them; `element`: only the atoms of this element; not written: of any element |
| `{ fragment_of, element? }` | `fragment_of`: the whole fragments these atoms are in now: every atom joined to one of them by bonds as they are, these atoms included. A fragment is a molecule, an ion, a radical or a lone atom; `element`: only the atoms of this element; not written: of any element |
| `{ all }` | `all`: every atom in the world |
| list of: [selector](#selector) | |

### point

A place. A selector is the centroid of its atoms; { middle_of: [a, b] } is halfway between two; a length with [x, y, z] for its amount is a position.

| Written | |
|---|---|
| [selector](#selector) | |
| `{ middle_of }` | `middle_of`: two sets of atoms: the point halfway between their centroids |
| a length with `[x, y, z]` (`A`, `bohr`) | |

### axis

A direction with the point it starts from: the lone pair of an atom, the normal of planar atoms, or from one point to another.

| Written | |
|---|---|
| `{ lone_pair_of }` | `lone_pair_of`: one atom: the axis from it, away from the bonds it has now |
| `{ normal_of }` | `normal_of`: atoms that lie in a plane, three or more: the axis through their centroid, at right angles to the plane; it has no preferred end |
| `{ from, to }` | `from`: where the axis starts; `to`: the point it goes towards |

### condition

What an event waits for. It is looked at at every boundary of the run.

| Written | |
|---|---|
| `{ ask, field?, is?, below?, above?, hold? }` | `ask`: the query whose answer is compared; `field`: compare this field of an answer that has several: `potential` of `energy`; for `charges`, the id of an atom; `is`: the answer is this: true or false, a number, a text, a composition like "NH3 + BH3". Exactly one of is, below, above is written; `below`: the answer is less than this: a quantity of the kind the answer is, in any unit of that kind, or a plain number where the answer is one; `above`: the answer is more than this; as `below`; `hold`: the test must hold this long without a break |
| `{ elapsed }` | `elapsed`: the run has gone on for this long, counted from its start |
| `{ after, plus }` | `after`: the name of another event of the run, given before this one; `plus`: this long has passed since that event happened |
| `{ all }` | `all`: every one of these holds |
| `{ any }` | `any`: one of these holds |
| `{ not }` | `not`: this does not hold |

### event

Something the engine noticed on a step or after an action: `type` says what.

| Written | |
|---|---|
| `{ at, type, atoms }` | `at`: the boundary it was noticed at; `type`: a bond formed; `atoms`: the ids of the two atoms |
| `{ at, type, atoms }` | `at`: the boundary it was noticed at; `type`: a bond broke; `atoms`: the ids of the two atoms |
| `{ at, type, from, to }` | `at`: the boundary it was noticed at; `type`: the molecules of the world are not what they were; `from`: the composition before, like "H3N + BH3"; `to`: the composition now |
| `{ at, type, name, held_since? }` | `at`: the boundary it was noticed at; `type`: an event that was watched for happened: its condition came true; `name`: the name of the event; `held_since`: for a condition that had to hold for a while: since when it had held |
| `{ at, type, jump, agrees_now }` | `at`: the boundary it was noticed at; `type`: the energy of a step changed by more than the forces explain: the calculator had gone over to another solution for the electrons. The step was computed again from scratch and the run goes on with that; what was run before it may have been run on the wrong solution; `jump`: how far the change of the energy was from what the forces say; `agrees_now`: whether the energy computed from scratch agrees with the forces. false: it was the solution before this step that was the odd one, or the energy itself jumps here |
| `{ at, type, error, converged }` | `at`: the boundary it was noticed at; `type`: the calculator failed and the world stayed at its last boundary; `error`: what the calculator said; `converged`: false: the electrons did not converge, and other settings of the calculator may help |

### moment

A boundary between two steps of the run: its number, and the time of the world there.

| Field | | Takes | Meaning |
|---|---|---|---|
| `step` | required | whole number, not negative | the number of the step the world stands at |
| `time` | required | a time (`fs`, `ps`) | what the clock of the world shows there |

## The scenario

The document a world is started from.

| Field | | Takes | Meaning |
|---|---|---|---|
| `format` | required | `"chemsim-scenario/1"` | the format of the document |
| `parameters` |  | by name: `{ value, unit?, range?, kind?, about? }` | named numbers of the scenario, each with its value and limits. Anywhere in the model, the setup and the events an amount may be written { "$param": name } |
| `parameters.value` | required | number | the value it has unless a run is given another |
| `parameters.unit` |  | text | the unit of the value, for a parameter that is a quantity: { "$param": name } then stands for the whole quantity |
| `parameters.range` |  | list of 2: number | [low, high]: a value outside is refused |
| `parameters.kind` |  | `"seed"` | "seed": a whole number from 0 to 2^32 - 1, the start of a stream of random numbers |
| `parameters.about` |  | text | what the parameter is |
| `model` | required | `{ calculator, dynamics, wall?, rng }` | how the world is computed |
| `model.calculator` | required | `{ name, settings }` | what gives the energy of the atoms and the forces on them |
| `model.calculator.name` | required | text | the name of a calculator the engine has; the query `calculator` lists them |
| `model.calculator.settings` | required | as described | the settings of that calculator, all of them. Which there are depends on the calculator; write {} for one that has none |
| `model.dynamics` | required | `{ integrator, dt, thermostat? }` | how the atoms are moved |
| `model.dynamics.integrator` | required | `"BAOAB"` | the scheme of a time step |
| `model.dynamics.dt` | required | a time (`fs`, `ps`) | the time step |
| `model.dynamics.thermostat` |  | `{ type, temperature, tau, remove_drift, seed }`, or `null` | what holds the temperature, or null for none: the energy is then conserved |
| `model.dynamics.thermostat.type` | required | `"langevin"` | the kind of thermostat |
| `model.dynamics.thermostat.temperature` | required | a temperature (`K`) | the temperature it holds |
| `model.dynamics.thermostat.tau` | required | a time (`fs`, `ps`) | how quickly it acts: the time over which a velocity is forgotten |
| `model.dynamics.thermostat.remove_drift` | required | `true` or `false` | take away the drift of the whole after the kicks, which do not conserve momentum |
| `model.dynamics.thermostat.seed` | required | whole number, not negative | what the stream of random kicks begins from |
| `model.wall` |  | `{ center, radius, k }`, or `null` | a soft spherical wall that keeps the atoms together, or null for none |
| `model.wall.center` | required | a length with `[x, y, z]` (`A`, `bohr`) | the centre of the wall |
| `model.wall.radius` | required | a length (`A`, `bohr`) | the radius beyond which a nucleus is pulled back |
| `model.wall.k` | required | a stiffness (`kcal_mol_A2`, `Eh_bohr2`) | how hard it pulls back for every unit of length squared beyond the radius |
| `model.rng` | required | `{ algorithm }` | where the random numbers come from |
| `model.rng.algorithm` | required | `"mulberry32"` | the algorithm of the random streams |
| `molecules` |  | by name: `{ charge, elements, positions, name?, source?, about? }` | molecules by name, which an `add` may name instead of giving a geometry |
| `molecules.charge` | required | whole number | the charge of the molecule; adding it changes the charge of the world by this much |
| `molecules.elements` | required | list of: the symbol of an element | the elements of its atoms |
| `molecules.positions` | required | a length with `[x, y, z]` for each atom (`A`, `bohr`) | where its atoms are, one position for each, in any place and orientation: the action moves the molecule to where it should be |
| `molecules.name` |  | text | what the molecule is called |
| `molecules.source` |  | text | where the geometry came from: a note |
| `molecules.about` |  | text | a note |
| `setup` |  | list of: [action](#action) | the actions that build the world from nothing, in order. A scenario has `setup` or `world`, not both |
| `world` |  | as described | a ready world, as `save_world` writes it, instead of `setup` |
| `events` |  | list of: `{ name, when, pause }` | what the run looks for. A scenario does nothing to the world after its start: it looks, and may pause the run for whoever drives it to act |
| `events.name` | required | text | what the event is called. No two events of a run have one name |
| `events.when` | required | [condition](#condition) | the condition it happens on |
| `events.pause` | required | `true` or `false` | whether the run pauses when the event happens. Always written: there is no default |
| `replay` |  | list of: `{ at, do, by, asked? }` | a journal to do again, as `journal` writes it: what was done at its times, resolved, each with the action it was asked for as |
| `replay.at` | required | a time (`fs`, `ps`) | when it was done, counted from the start of the run |
| `replay.do` | required | list of: [action](#action) | what is done: the resolved actions that were applied, in their order |
| `replay.by` | required | text | who did it |
| `replay.asked` |  | as described | the action these came from, as it was asked for (a push with an energy, where `do` has the velocity of every atom). It tells what was meant; the replay does `do` and never reads it |
| `studies` |  | as described | sets of runs to compare; the engine runs one scenario at a time and does not read them |
| `meta` |  | as described | notes; `meta.check` records the energy of the world, to be compared at the start |

### model

| Field | | Takes | Meaning |
|---|---|---|---|
| `calculator` | required | `{ name, settings }` | what gives the energy of the atoms and the forces on them |
| `calculator.name` | required | text | the name of a calculator the engine has; the query `calculator` lists them |
| `calculator.settings` | required | as described | the settings of that calculator, all of them. Which there are depends on the calculator; write {} for one that has none |
| `dynamics` | required | `{ integrator, dt, thermostat? }` | how the atoms are moved |
| `dynamics.integrator` | required | `"BAOAB"` | the scheme of a time step |
| `dynamics.dt` | required | a time (`fs`, `ps`) | the time step |
| `dynamics.thermostat` |  | `{ type, temperature, tau, remove_drift, seed }`, or `null` | what holds the temperature, or null for none: the energy is then conserved |
| `dynamics.thermostat.type` | required | `"langevin"` | the kind of thermostat |
| `dynamics.thermostat.temperature` | required | a temperature (`K`) | the temperature it holds |
| `dynamics.thermostat.tau` | required | a time (`fs`, `ps`) | how quickly it acts: the time over which a velocity is forgotten |
| `dynamics.thermostat.remove_drift` | required | `true` or `false` | take away the drift of the whole after the kicks, which do not conserve momentum |
| `dynamics.thermostat.seed` | required | whole number, not negative | what the stream of random kicks begins from |
| `wall` |  | `{ center, radius, k }`, or `null` | a soft spherical wall that keeps the atoms together, or null for none |
| `wall.center` | required | a length with `[x, y, z]` (`A`, `bohr`) | the centre of the wall |
| `wall.radius` | required | a length (`A`, `bohr`) | the radius beyond which a nucleus is pulled back |
| `wall.k` | required | a stiffness (`kcal_mol_A2`, `Eh_bohr2`) | how hard it pulls back for every unit of length squared beyond the radius |
| `rng` | required | `{ algorithm }` | where the random numbers come from |
| `rng.algorithm` | required | `"mulberry32"` | the algorithm of the random streams |

### An event

| Field | | Takes | Meaning |
|---|---|---|---|
| `name` | required | text | what the event is called. No two events of a run have one name |
| `when` | required | [condition](#condition) | the condition it happens on |
| `pause` | required | `true` or `false` | whether the run pauses when the event happens. Always written: there is no default |

### An entry of `replay`

| Field | | Takes | Meaning |
|---|---|---|---|
| `at` | required | a time (`fs`, `ps`) | when it was done, counted from the start of the run |
| `do` | required | list of: [action](#action) | what is done: the resolved actions that were applied, in their order |
| `by` | required | text | who did it |
| `asked` |  | as described | the action these came from, as it was asked for (a push with an energy, where `do` has the velocity of every atom). It tells what was meant; the replay does `do` and never reads it |

## Calculators

A scenario names its calculator in `model.calculator.name` and gives it all its settings in `model.calculator.settings`. In a run the settings are changed with `set`, and the method `calculator` says how they stand.

### GFN2-xTB

GFN2-xTB: a semiempirical quantum-chemical method for the elements H to Rn. It gives energies, forces, atomic charges and, asked for the orbitals, the levels with what they are made of, the bond orders and the dipole moment. Its energy does not depend on spin. The number of unpaired electrons is taken as it is given and only says how the levels are filled: the calculator cannot tell which spin state is the lower one, and does not object to a wrong number.

| Field | | Takes | Meaning |
|---|---|---|---|
| `scf_accuracy` | required | number | a multiplier of the thresholds the electrons are solved to: 1 is the method's default, smaller is tighter. Positive |
| `electronic_temperature` | required | a temperature (`K`) | the temperature the electrons are smeared at. Not negative. Raising it helps when the electrons do not converge |
| `solvent` | required | `"acetone"` or `"acetonitrile"` or `"aniline"` or `"benzaldehyde"` or `"benzene"` or `"carbon_disulfide"` or `"chloroform"` or `"dichloromethane"` or `"diethyl_ether"` or `"dioxane"` or `"dmf"` or `"dmso"` or `"ethanol"` or `"ethyl_acetate"` or `"furan"` or `"hexadecane"` or `"hexane"` or `"methanol"` or `"nitromethane"` or `"octanol"` or `"phenol"` or `"thf"` or `"toluene"` or `"water"` or `"wet_octanol"`, or `null` | the medium the molecules are in, or null: vacuum. A solvent is a continuous medium around the molecules, with no molecules of its own: it screens charges, which steadies ions, and it changes the energy, the forces, the charges of the atoms and the orbitals. It makes no hydrogen bonds and passes no protons on. It is the solvent at room temperature, whatever the thermostat is set to |

### g-xTB

g-xTB 2.0.1: a semiempirical quantum-chemical method for the elements H to Lr, about twice as slow as GFN2-xTB. It gives energies, forces, atomic charges and, asked for the orbitals, the levels with what they are made of, the bond orders and the dipole moment. Its energy depends on spin: the number of unpaired electrons must be the right one, and in a world that has some the two spins have levels of their own. The energies of ions and of empty levels are about right, which those of GFN2-xTB are not. A bond that breaks into two radicals comes out several eV too high while the world is said to have no unpaired electrons. It has no solvent.

| Field | | Takes | Meaning |
|---|---|---|---|
| `scf_accuracy` | required | number | a multiplier of the thresholds the electrons are solved to: 1 is the method's default, smaller is tighter. Positive |
| `electronic_temperature` | required | a temperature (`K`) | the temperature the electrons are smeared at. Not negative; the method's own is 0. Raising it helps when the electrons do not converge |

## Refusals

Whatever is refused has one shape:

```json
{ "at": { "step": 2, "time": { "unit": "fs", "amount": 1.0 } },
  "error": "{\"bonded_to\":\"N1\",\"element\":\"H\"} is ambiguous: H1, H2, H3",
  "kind": "selector",
  "consequence": "mistake",
  "candidates": ["H1", "H2", "H3"] }
```

`consequence` says what to do next:

| `consequence` | Meaning | Do |
|---|---|---|
| `mistake` | what was asked is wrong and will be as wrong the next time: a name the world never had, a field that does not exist, a unit of another kind | change the request |
| `not_now` | well formed, and cannot be done as the world is now: the atom has left, the selector matches nothing, the placement would bond, the run is paused | look at the world and ask for something else |
| `engine_failed` | the calculator could not compute | the same request may be answered the next time |

`kind` says where it came from: `scenario`, `action`, `selector`, `calculator`. `candidates`
is there when a selector matched several atoms where one was needed. An unknown field is
always refused, with the fields there are.

## The command line

```sh
chemsim mcp [--as NAME]
chemsim run scenario.json [name=value ...] [--for FS] [--until EVENT]
            [--ask '<query>'] [--journal FILE] [--save FILE] [--frame FILE]
chemsim reference
chemsim schema
```

**`chemsim mcp`** is a Model Context Protocol server on its standard input and output. Its
tools are the thirteen above. An agent sees what there is in a few lines, with the kinds of
query and the actions listed by name, and loads what a kind takes and answers with
`describe` when it is about to use it. It is connected without a scenario: it begins with no world,
and the agent loads one with the tool `start`, from a file or written out, as often as it
likes. `--as NAME` is the name the agent's actions go into the journal under (default `ai`).
To connect Claude Code:

```sh
claude mcp add chemsim -- /path/to/chemsim mcp
```

**`chemsim run`** runs a scenario and prints what happened.

| | |
|---|---|
| `name=value` | sets a parameter, in the unit the scenario declares |
| `--for FS` | stops after this many femtoseconds of the world |
| `--until EVENT` | goes on through the pauses before this event, and stops when it has happened |
| `--ask` | asks a query where the run stopped, written whole: `{ "query": kind, ... }`; may be repeated |
| `--journal`, `--save`, `--frame` | write the journal, the world, the last frame |

Without `--until` the run stops at the first event that pauses it. The command refuses to
start a run that nothing is sure to stop: such a scenario needs `--for`, or an event with
`elapsed` that pauses. It fails when the run stalled or failed, after writing what it was
asked to write.

**`chemsim reference`** prints this document. **`chemsim schema`** prints the JSON Schema of
a scenario.

## From Rust

```rust
let engine = Engine::new();
let scenario = Scenario::from_json(&written, &ParameterValues::new())?;
let mut session = engine.start(scenario)?;

let asked = json!({ "ask": { "query": "distance", "from": "N1", "to": "B1" } });
let answer = api::call(&mut session, "ai", "query", &asked);
let ran = api::call(&mut session, "ai", "run", &json!({ "for": { "unit": "fs", "amount": 100 } }));
```

A host that begins with no world holds an `api::Host` instead, and loads one with the tool
`start`:

```rust
let mut host = api::Host::new(Engine::new());
host.call("ai", "start", &json!({ "path": "scenario.json" }));
host.call("ai", "query", &json!({ "ask": { "query": "world" } }));
```

`api::methods()` gives every tool with its name, description, arguments and `schema()`;
`query::QUERIES` and `action::ACTIONS` are the kinds of query and the actions. Beneath `api` is `Session`, which takes and gives types: `session.observe`,
`session.intervene`, `session.run_for`, and `session.next_boundary()` for a host that takes
every step itself, as a page that draws each frame does.

A calculator of your own is a `CalculatorKind`: its name, the table of its settings, and
how one is made with them. `engine.register_calculator(kind)` lets scenarios name it.
