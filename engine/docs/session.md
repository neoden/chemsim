# The session protocol

Status: proposed, partly implemented. The page still talks to its worker in messages of its own (`md init/run/set/shift/turn/drop`, `md-frame`; see [`engine.md`](engine.md), "In the page"). Its first client in these terms is an agent in the page itself: `window.chemsim` offers `observe`, `intervene`, `run` (with `for_fs` and an event to stop on, in place of `until`), `pause`, `step`, `status`, `events` (in place of `catch_up`), `journal` and `save_world`, as functions rather than messages (see `docs/features.md`, "Agents").

A **session** is one world being simulated and the run around it, kept by a **host**, with any number of **clients** connected to it: the page a person watches, an AI, a video pipeline. The session protocol is the set of messages between a client and the host. It is the API of the engine ([`engine.md`](engine.md)) carried across a process boundary, plus what that API does not have: requests and their answers, who did what, the loop that sets the pace, and a stream of what happens.

## Why

The engine's API is functions in one process: `observe(world_state, query)`, `intervene(world_state, action, by, { run })`. Whoever calls them holds the world. Clients do not: the world is in a worker of the page, or later in a node process with a native calculator, and a client can only send it a message. So a few things have to be agreed on that functions do not need:

- **which world**: the host keeps one; a client does not name it;
- **which answer belongs to which request**: requests carry an `id`, answers echo it;
- **who did it**: the host writes the author into the journal from the connection the action came by, not from what the client says about itself;
- **when it applies**: an action waits for the next boundary between steps, and the answer says which boundary it was (`at`);
- **the pace**: run, pause, step and speed are not functions of the engine but how the host drives `iterate`;
- **what happens**: clients need a stream of frames, events and journal entries, not only answers, and a way to catch up on what they missed;
- **several clients at once**: an action of one is seen by the others the way it is seen by the one that did it: as an entry in the journal and a new frame.

The page and an AI are clients of the same protocol, with the same requests. What the person can do in the page, an AI can do through a bridge, and the other way round; their abilities cannot drift apart, because there is only one way to reach the world.

## Pieces

```
        host (a worker of the page; later, a node process)
  world_state + run_state, the loop around iterate(), a queue of actions,
  the stream: frames, events, journal, status
        ▲                         ▲                          ▲
        │ postMessage             │ WebSocket (the bridge)   │ ...
      page                       AI                        video
  a viewer: camera,        a client in a terminal,     a viewer with a
  origin, mode, orbital,   own snapshots               camera track
  plane, selection
```

- **The host** owns the world and the run. It is the only place where the world changes. The world exists for as long as the session does: a molecule shown at rest is a run that is paused, not a calculation on the side.
- **Clients** hold no world. A viewer holds its view (camera, the point it looks at, what it draws, the selected atom) and draws the frames it receives. Views are not part of the session; a change of view is not an action.
- **Transports** carry the same JSON messages: `postMessage` between the page and its worker; for an AI, the page's own JavaScript API (`window.chemsim`), reached by whatever browser the AI drives. There is no server of ours in between: the page is a static site (see `ideas/02-scenes.md`, 2g). A transport adds nothing but the connection's identity.

## Messages

There are three kinds:

- **requests** from a client, with an `id` chosen by the client; each gets exactly one **answer** with the same `id`;
- **stream** messages from the host, with a sequence number `seq`, to every client subscribed to their kind;
- nothing else. A client never receives a request.

Field names follow the scenario format: units in the names (`_A`, `_bohr`, `_fs`, `_K`, `_Eh`, `_kcal_mol`), atoms by id (`N1`, `H3`), never by index.

### Answers

```jsonc
{ "id": 7, "at": { "step": 354, "time_fs": 177 }, ... }     // done; at: the boundary it was done at
{ "id": 7, "at": { ... }, "error": "...", "candidates": [...] }   // not done; nothing changed
```

An answer that fails changes nothing in the world, the run or the journal. `candidates` comes with selectors that match more than one atom where one is needed.

### Connecting

```jsonc
→ { "id": 1, "do": "hello", "client": "ai", "name": "claude", "subscribe": ["event", "journal", "status"] }
← { "id": 1, "at": {...}, "session": { "scenario": { "meta": {...} }, "running": false, "seq": 480 },
    "by": "ai" }
```

`client` is one of `page`, `ai`, `scenario`, `video`, or another name; with `name` it gives the author the host writes for this connection's actions (`by`). The answer tells what is loaded, whether the run goes, and the last `seq`, from which the client may catch up.

### The world

| Request | | Answer |
|---|---|---|
| `{ do: "observe", query }` | A query of the engine (`["distance", "N1", "B1"]`, `["summary"]`, ...). Answered at a boundary, so the answer describes one state of the world. | `{ at, answer, rule? }` |
| `{ do: "intervene", action }` | An action of the scenario format (`orient`, `place`, `push`, `set`, `mark`, ...), or one already resolved. Queued and applied at the next boundary, in the order received; while the run is paused, at the boundary it stands at. | `{ at, resolved, report }` |
| `{ do: "load", scenario, params? }` | Starts a new run from a scenario or a saved world. The previous run ends; its journal can be asked for before. | `{ at, warnings }` |
| `{ do: "save_world" }` | | a scenario with the world and an empty program |
| `{ do: "journal" }` | | the run's history as a scenario |
| `{ do: "frame", orbitals? }` | One frame now, for a client that does not subscribe to frames. | a frame (below) |

`intervene` goes into the journal under the connection's `by`. `observe`, `save_world`, `journal` and `frame` change nothing.

### The loop

| Request | |
|---|---|
| `{ do: "run", speed_fs_per_s?, for_fs?, until? }` | Takes boundaries at the given pace (0: as fast as it can). `for_fs`: stops after this much simulated time. `until`: a condition of the scenario format (`{ "ask": ["bond", "N1", "B1"], "is": true, "hold_fs": 50 }`); stops on the boundary where it holds. |
| `{ do: "pause" }` | Stops taking boundaries. |
| `{ do: "step", n? }` | Takes `n` steps (1 by default) and stops. |
| `{ do: "speed", speed_fs_per_s }` | Changes the pace without starting or stopping. |

The loop is not the world: these requests change neither the journal nor the run's results. A run paused for five minutes and then turned is journalled as "at 1240 fs: rotate". The answer to `run` comes when the run starts, not when it stops; that it stopped, and why, comes as `status`.

`for_fs` and `until` make "run a picosecond and tell me" or "run until the bond forms, at most 2 ps" one request. They are the client's wish, not the program's: they are not in the journal, and a scenario that should stop on a condition says so in its `end`.

### The stream

```jsonc
{ "seq": 501, "frame":   { "at": {...}, "ids": [...], "positions_bohr": [...], "epot_Eh": ..., "ekin_Eh": ...,
                           "temperature_K": ..., "running": true, "steps_per_s": 85 } }
{ "seq": 502, "event":   { "at": {...}, "type": "bond-formed", "atoms": ["N1", "B1"] } }
{ "seq": 503, "journal": { "at": {...}, "by": "ai", "do": { "op": "rotate", ... } } }
{ "seq": 504, "journal": { "at": {...}, "by": "scenario", "mark": "bonded" } }
{ "seq": 505, "status":  { "at": {...}, "running": false, "why": "until", "by": "ai" } }
{ "seq": 506, "status":  { "at": {...}, "loaded": { "meta": {...} }, "by": "page" } }
```

- `frame`: what a viewer needs to draw. Frames may be dropped: a viewer that falls behind takes the newest, and catching up never returns them.
- `event`: what the engine noticed on a step (`bond-formed`, `bond-broken`, `composition`, `engine-failed`).
- `journal`: an action applied to the world, resolved, with its author; and marks.
- `status`: the run started, stopped (with `why`: `pause`, `step`, `for_fs`, `until`, `done`, `failed`), or a new one was loaded; with who caused it.

Events, journal entries and statuses are never dropped. A client that missed some asks:

```jsonc
→ { "id": 15, "do": "catch_up", "since": 480, "kinds": ["event", "journal"] }
← { "id": 15, "messages": [ { "seq": 482, "event": {...} }, ... ] }
```

The host keeps them for the current run; a new `load` starts a new history.

| Request | |
|---|---|
| `{ do: "subscribe", kinds, frames? }` | Which kinds this connection receives. `frames: { every_ms?, orbitals? }`: how often, and whether with orbitals. |
| `{ do: "catch_up", since, kinds? }` | Stream messages after `seq` `since`, frames excepted. |

## Rules

**Order.** Requests of one connection are handled in the order they were sent. Actions from several connections that reach the same boundary are applied in the order the host received them, and the journal records that order. Since the journal is the history, the run replays the same whatever the timing was.

**Authorship.** `by` comes from the connection (`user` for the page, `ai`, `scenario`), never from the message. The host's own actions are journalled as `auto` (below). Everything that changes the world is in the journal; nothing that does not is.

**The host's own actions.** Some decisions about the world are taken by the host rather than by a client, so that they are the same whoever watches: a piece that has flown 10 Å away from everything without a wall is removed (tried first on a copy of the world, as the page does now). Such actions are journalled as `auto`, and they are on by a setting of the session, not hidden.

**Views are not here.** Camera, the point a viewer follows, the orbital shown, the cutting plane, the selected atom belong to each viewer. Two of them concern other clients and travel through the host only as relays, later: a viewer may *publish* its view and selection (so that an AI can ask "what are you looking at" and see `selected: H3`), and a client may *ask* a viewer to show a view ("AI has the camera", with a way back). Neither is an action on the world nor goes into the journal.

**Confirmations.** Requests that replace what the person is looking at (`load` by a client other than the page) may need the page to agree. How, is open (below).

## What the page sends today, in these terms

| Now | In the protocol |
|---|---|
| `md init` with the scene's atoms, fragments, settings, seed | `load` of a scenario: molecules, `add` + `place`, `thermalize` with the seed |
| `md run` / `pause` / `step`, numbered | `run` / `pause` / `step`; the answer's `id` replaces the numbering |
| `md set` (thermostat, `dt`, wall, electronic temperature, spin, speed) | `intervene` with `set`; the speed is `speed` |
| `md shift` / `turn` (indices, a vector, axes and angles) | `intervene` with `translate` / `rotate` of atoms by id |
| `md drop` decided by the page | the host's own `remove`, journalled as `auto` |
| `compute` for the scene at rest | a paused run and its `frame` |
| `md-frame` | `frame`, `event`, `status` in the stream |

The editor stays outside: it is a tool that makes a molecule, with its own preview, and hands it to the world by `add` (or `load`).

## Not decided

- Confirmations: which requests of an AI the page must approve (`load`, at least), and how the host asks the page.
- History over time: a buffer of the trajectory in the host and queries over a window ("the shortest B–N in the last picosecond, and when"), to look at what happened before something went wrong.
- Forks and studies: whether a session offers them (`fork` → a new session from `save_world`) or they are always separate hosts that a client starts.
- Undo: taking back a journal entry by loading the world saved before it and applying the rest.
- Several sessions in one host, and how a client chooses one.
- Binary frames: positions as `Float64Array` over `postMessage` (transferable) but as JSON over WebSocket.
