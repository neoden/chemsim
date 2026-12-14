# The chemsim engine

The host of one simulated world: it takes a scenario or a saved world, steps it (Born–Oppenheimer dynamics on GFN2-xTB forces), answers questions about it, applies actions to it and keeps a journal of them, so that a run replays to the bit. No DOM: it runs in a browser worker and in Node, with nothing installed beyond Node.

It knows nothing of the page in `../app/`, which is one of its clients; `tests/boundary.test.mjs` keeps it that way.

- [`docs/engine.md`](docs/engine.md) — why it exists, its principles, how it is built, the API.
- [`docs/scenario-format.md`](docs/scenario-format.md) and [`docs/scenario.schema.json`](docs/scenario.schema.json) — what it reads and writes.
- [`docs/session.md`](docs/session.md) — the protocol between a host of a world and its clients (proposed).

## Layout

- `src/` — the engine (`engine.js` and what it is made of), the tables of the elements (`units.js`) and the calculator (`xtb.js`, `xtb-binding.js`).
- `xtb_wasm.wasm` — GFN2-xTB from [axtb](https://github.com/atomsforhumanity/axtb) compiled to WebAssembly, committed; `build.sh` rebuilds it from `xtb-wasm/` and `third_party/axtb` (a git submodule), the same file wherever it is built; `xtb_wasm.json` records from what, and `tests/module.test.mjs` checks that the record still holds.
- `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml` — the cargo workspace around the wrapper and axtb, and the Rust version the module is built with.
- `cli/scene.mjs` — runs a scenario or a study and prints what happened; `examples/` — scenarios. `cli/module-info.mjs` — what the module was built from.
- `tests/` — the checks; `md-reference.js` is the earlier integrator of the page that the engine's is checked against.
- `cases/`, `probe/` — stage-0 geometries and measurements (WebAssembly against native, the cost of a dynamics step).

## Use

```sh
node engine/cli/scene.mjs engine/examples/bh3-nh3.json                       # run a scenario
node engine/cli/scene.mjs engine/examples/bh3-nh3.json --study "how often"   # a study: 12 runs, the share that bonded
node engine/tests/core.test.mjs
node engine/tests/schema.test.mjs        # needs python3 with jsonschema
node engine/tests/boundary.test.mjs
node engine/tests/module.test.mjs        # the module is the one built from the sources here
engine/build.sh                          # rustup; the Rust version is pinned in rust-toolchain.toml
```

```js
import { readFileSync } from 'node:fs';
import { createEngine } from './engine/src/engine.js';
import { createXtbEngine } from './engine/src/xtb.js';

const wasm = readFileSync('engine/xtb_wasm.wasm');
const engine = createEngine({ calculator: () => createXtbEngine(wasm) });
const { world_state, run_state } = await engine.start(scenario);
for await (const b of engine.iterate(world_state, run_state)) if (b.done) break;
```

The code is under the MIT license (`../LICENSE`); axtb inside the module is under the LGPL-3.0 (`../app/licenses/`).
