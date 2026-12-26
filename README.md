# chemsim

A chemistry simulator in the browser, at the level of electrons and nuclei. Molecules are computed with GFN2-xTB or g-xTB compiled to WebAssembly: you see their orbitals, electron density and electrostatic potential, run molecular dynamics, push molecules into each other and watch bonds form and break.

**Live:** https://chemsim.neoden.dev/

- All 86 elements GFN2-xTB covers (H to Rn), with s, p and d orbitals.
- A second method, g-xTB, for any world: it knows spin and has the energies of ions and of empty levels about right.
- Orbitals and density drawn by ray marching in WebGL2, with a cutting plane.
- Electrostatic potential on the molecular surface, and equipotential surfaces.
- Born–Oppenheimer dynamics with a thermostat; molecules can be dragged and rotated during a run.
- A molecule editor, SMILES input and output, and import from PubChem.
- A library of molecules; a world can be saved as an experiment with everything done in it, opened and run again, and written to a file the engine runs without the page.
- A world can be shared as a link that holds all of it: just the atoms on the screen, the moment as it stands, or the whole experiment. Nothing is uploaded.

Everything runs on the client; the page has no server side. See [docs/features.md](docs/features.md) for how each feature works and what its limits are.

## Running locally

```sh
git clone --recurse-submodules https://github.com/neoden/chemsim
cd chemsim
node tools/serve.mjs 8080          # open http://127.0.0.1:8080/app/
```

No dependencies besides Node. The WebAssembly module is committed, so Rust is only needed to rebuild it.

## Layout

- `engine/` — everything that computes, in Rust: the simulation engine (scenarios, events, queries, actions and a journal that replays a run to the bit), relaxation of molecules, and GFN2-xTB ([axtb](https://github.com/atomsforhumanity/axtb)) behind both. It builds to a command-line program, which is also an MCP server for agents, and to the WebAssembly module the page loads. See [engine/README.md](engine/README.md).
- `app/` — the page: static ES modules, no bundler. `app/engine` links to `../engine`. No calculation is done in JavaScript: the module runs in a worker that holds the world and lets time pass in it, and starts two threads of its own, one that computes what is drawn and one that relaxes molecules.
- `tools/` — local server, library build, site build.
- `tests/` — checks of the page, see [tests/README.md](tests/README.md).

## Building

```sh
node tools/build-site.mjs              # the site in dist/
node tools/build-site.mjs --dist-only  # the same, from committed licences and sources (no cargo, no axtb)
engine/build.sh                        # rebuild the WebAssembly module (needs rustup)
node tools/build-library.mjs           # re-optimize the molecule library into app/src/library.json
```

`dist/` is plain static files with relative links and can be hosted at the root or in a subfolder of any server that sends the two headers of `app/_headers` (`Cross-Origin-Opener-Policy: same-origin`, `Cross-Origin-Embedder-Policy: require-corp`). They make the page cross-origin isolated, which a browser asks for before WebAssembly may share memory between threads, and the page computes on three: without them it says so and computes nothing. GitHub Actions uploads `dist/` to Cloudflare on every push to `master` (`.github/workflows/deploy.yml`, `cloudflare.config.ts`); by hand it is `cf deploy ./dist`. Cloudflare reads the headers from `app/_headers`; `tools/serve.mjs` sends the same two. The old address, neoden.github.io/chemsim/, holds one page that sends the browser on (`old-address/`).

The module is built for `wasm32-wasip1-threads` with the Rust version pinned in `engine/rust-toolchain.toml`: a different compiler can change the last bits of the arithmetic, and recorded runs would stop replaying exactly. `engine/chemsim_page.json` records what the module was built from, and `engine/tests/module.test.mjs` fails if it no longer matches. After rebuilding, run `node tools/build-site.mjs` and commit the module, `chemsim_page.json`, `app/licenses/` and `app/source/`.

To add a molecule to the library, add a line to the `molecules` list in `tools/build-library.mjs` and run it.

## Status

The viewer, cutting plane, dynamics, interaction and editor are done. The page runs on the Rust engine (see [engine/docs/engine.md](engine/docs/engine.md)); the same engine serves agents over MCP (`chemsim mcp`, see [engine/core/README.md](engine/core/README.md)). The page has no ready-made experiments: the ones it had were taken out, to be written anew.

## Licence

The project is MIT, see [LICENSE](LICENSE).

The WebAssembly module statically links `axtb`, `axtb-d4` and `axtb-solvation`, which are **LGPL-3.0-or-later**. (`axtb-gxtb` is GPL-3.0-only and must never be linked in.) The published site meets the LGPL like this:

- the "About the model" window says that `axtb` is used and that it is LGPL;
- `licenses/` contains the GPL and LGPL texts, axtb's `NOTICE`, and the licences of every Rust crate in the module (`faer`, `rayon` and their dependencies, under MIT, Apache-2.0 and similar);
- `axtb` is unmodified, and the licences page links to the exact commit;
- `source/` contains the source the module is built from (the engine, relaxation and the module's interface) and instructions to rebuild it with a modified `axtb`.

The JavaScript and shaders talk to the module only through its interface and are not covered by the LGPL. If `axtb` is ever modified, the changes must be published under the LGPL.
