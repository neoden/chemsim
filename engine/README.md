# The chemsim engine

Everything of chemsim that computes, in Rust. One cargo workspace with three libraries and
the two programs built from them.

| Library | What it does | What it knows about |
|---|---|---|
| `third_party/axtb` (a git submodule) | quantum chemistry: atoms → energy, forces, charges, orbitals (GFN2-xTB and g-xTB) | a molecule |
| `core/` (`chemsim-engine`) | the experiment: world, scenario, run, events, queries, actions, journal | the world; takes forces from axtb |
| `relax/` (`chemsim-relax`) | takes a molecule to the nearest minimum of its energy, step by step | the axtb calculator of a molecule, which it is given |

| Program | Built from | For |
|---|---|---|
| `chemsim` (`core/src/bin/`) | axtb and the engine | the command line, and an agent over MCP |
| `chemsim_page.wasm` (`page/`) | axtb, the engine and relaxation | the page in the browser (`../app/`) |

The engine is a framework for experiments on a simulated world, and it is meant to be useful
on its own. It answers what its calculator can tell of the electrons: the levels and what
each is made of, bond orders, spins. Drawing an orbital and relaxing a geometry are not part
of an experiment: they live beside the engine, and it does not depend on them.

The engine has two calculators, and a scenario names the one its world is computed with:
`GFN2-xTB` (`core/src/axtb_calculator.rs`) and `g-xTB` (`core/src/gxtb_calculator.rs`), which
is about twice as slow, knows spin, and has the energies of ions and of empty levels about
right; what each is good and bad at is at the head of its file. Both read what the library
found the same way (`core/src/axtb_electrons.rs`). The `chemsim` program and the page's
module have both: the module computes its pictures and relaxes molecules by the method of the
frame it is given (`page/src/settings.rs`).

The settings of the GFN2-xTB calculator (accuracy, electronic temperature, solvent) become an
axtb calculator in one place, `AxtbSettings::calculator_of` in `core/src/axtb_calculator.rs`,
and those of g-xTB in `GxtbSettings::calculator_of` in `core/src/gxtb_calculator.rs`. The
run, the pictures of the page and its relaxation all make their calculators there, so a
setting reaches all three or none.

- [`docs/engine.md`](docs/engine.md) — why the engine exists, its principles, how the page uses it.
- [`core/API.md`](core/API.md) — what a host can do with the engine, method by method, and the
  format of what it reads and writes. The engine writes this document itself.
- [`core/README.md`](core/README.md) — how the engine is built, checked and laid out.

## Layout

- `core/` — the engine and the `chemsim` program. `core/examples/` has a scenario.
- `relax/` — relaxation. `relax/tests/reference.json` is what the page's earlier JavaScript
  relaxation gave, which this one is held to.
- `page/` — the page's module: the engine, relaxation and axtb behind a flat interface that
  JavaScript calls without a binding generator (`page/src/interface.rs`). It computes on the
  thread that calls it, or, for pictures and relaxations, on two threads it starts itself
  (`page/src/threads.rs`).
- `chemsim_page.wasm` — the module, committed. `build.sh` rebuilds it, the same file wherever
  it is built; `chemsim_page.json` records what from, and `tests/module.test.mjs` checks that
  the record still holds.
- `src/page-module.js` — the JavaScript half of the module's interface: text and numbers in
  and out of its memory, the memory its threads share, and the WASI calls it needs.
  `src/page-module-thread.js` — what a worker runs to become a thread of the module.
  `src/units.js` — the tables of the elements the page uses.
- `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml` — the workspace, and the Rust version the
  module is built with.
- `cli/module-info.mjs` — what the module was built from.

## Use

```sh
cd engine
cargo build --release                                   # the libraries and the chemsim program
./target/release/chemsim run core/examples/bh3-nh3.json # run a scenario
./target/release/chemsim mcp                            # serve the engine to an agent (see core/README.md)
cargo test                                              # the engine, relaxation and the module's own code
./build.sh                                              # rebuild chemsim_page.wasm (rustup; the Rust version is pinned)
node tests/module.test.mjs                              # the module is the one built from the sources here
node tests/page-module.test.mjs                         # the built file, called from JavaScript as the page calls it, its threads too
```

The code is under the MIT license (`../LICENSE`); axtb inside the module is under the
LGPL-3.0 (`../app/licenses/`).
