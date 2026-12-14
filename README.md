# chemsim

A chemistry simulator in the browser, at the level of electrons and nuclei. Molecules are computed with GFN2-xTB compiled to WebAssembly: you see their orbitals, electron density and electrostatic potential, run molecular dynamics, push molecules into each other and watch bonds form and break.

**Live:** https://neoden.github.io/chemsim/

- All 86 elements GFN2-xTB covers (H to Rn), with s, p and d orbitals.
- Orbitals and density drawn by ray marching in WebGL2, with a cutting plane.
- Electrostatic potential on the molecular surface, and equipotential surfaces.
- Born–Oppenheimer dynamics with a thermostat; molecules can be dragged and rotated during a run.
- A molecule editor, SMILES input and output, and import from PubChem.
- A library of molecules and ready-made experiments.

Everything runs on the client; the page has no server side. See [docs/features.md](docs/features.md) for how each feature works and what its limits are.

## Running locally

```sh
git clone --recurse-submodules https://github.com/neoden/chemsim
cd chemsim
node tools/serve.mjs 8080          # open http://127.0.0.1:8080/app/
```

No dependencies besides Node. The WebAssembly module is committed, so Rust is only needed to rebuild it.

## Layout

- `engine/` — the simulation engine: scenarios, actions, dynamics and a journal that replays a run to the bit, with GFN2-xTB ([axtb](https://github.com/atomsforhumanity/axtb)) behind it. No DOM; it runs in a worker and in Node. See [engine/README.md](engine/README.md).
- `app/` — the page: static ES modules, no bundler. `app/engine` links to `../engine`. The calculations run in two workers, one for the dynamics and one for the orbitals of the frames being drawn.
- `tools/` — local server, library build, site build.
- `tests/` — checks of the page, see [tests/README.md](tests/README.md).

`engine/tests/boundary.test.mjs` checks that the engine never imports from the page or touches the DOM.

## Building

```sh
node tools/build-site.mjs              # the site in dist/
node tools/build-site.mjs --dist-only  # the same, from committed licences and sources (no cargo, no axtb)
engine/build.sh                        # rebuild the WebAssembly module (needs rustup)
node tools/build-library.mjs           # re-optimize the molecule library into app/src/library.json
```

`dist/` is plain static files with relative links and can be hosted anywhere, at the root or in a subfolder, with no special headers. GitHub Actions publishes it on every push to `master`.

The module is built for `wasm32-wasip1` with the Rust version pinned in `engine/rust-toolchain.toml`: a different compiler can change the last bits of the arithmetic, and recorded runs would stop replaying exactly. `engine/xtb_wasm.json` records what the module was built from, and `engine/tests/module.test.mjs` fails if it no longer matches. After rebuilding, commit the module, `xtb_wasm.json`, `app/licenses/` and `app/source/`.

To add a molecule to the library, add a line to the `molecules` list in `tools/build-library.mjs` and run it.

## Status

The viewer, cutting plane, dynamics, interaction and editor are done. The dynamics now runs on the engine core (see [engine/docs/engine.md](engine/docs/engine.md)). The spring for pulling a single nucleus was removed in the move to the engine; the experiments that relied on it still mention it in their hints and need rewriting.

## Licence

The project is MIT, see [LICENSE](LICENSE).

The WebAssembly module statically links `axtb`, `axtb-d4` and `axtb-solvation`, which are **LGPL-3.0-or-later**. (`axtb-gxtb` is GPL-3.0-only and must never be linked in.) The published site meets the LGPL like this:

- the "About the model" window says that `axtb` is used and that it is LGPL;
- `licenses/` contains the GPL and LGPL texts, axtb's `NOTICE`, and the licences of every Rust crate in the module (`faer`, `rayon` and their dependencies, under MIT, Apache-2.0 and similar);
- `axtb` is unmodified, and the licences page links to the exact commit;
- `source/` contains the wrapper source and instructions to rebuild the module with a modified `axtb`.

The JavaScript and shaders talk to the module only through its interface and are not covered by the LGPL. If `axtb` is ever modified, the changes must be published under the LGPL.
