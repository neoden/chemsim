# Checks

Everything the checks save goes to `tests/out/`. The engine's own checks are `cargo test` in `engine/` and the two in `engine/tests/` (see `engine/README.md`).

## Node

```sh
node tests/engines.test.mjs        # the calculator through the page's orbital code: d functions, the character of xTB orbitals
node tests/editor.test.mjs         # editor model: building by hydrogens, bonds, erasing, ring closure; relaxed energies match the library
node tests/editor-pick.test.mjs    # what the editor's pointer is on: an atom by its disc, a bond by its middle, also a short one or one seen from its end
node tests/smiles.test.mjs         # SMILES in and out, geometries built from it, PubChem answers (played back, no network)
node tests/esp.test.mjs            # potential: charge sites against the engine's multipoles, surface potential against the integrated density
node tests/methods.test.mjs        # a scenario put on another method: the calculator, the solvent a method has not, what was done in it
node tests/levels-layout.test.mjs  # the diagram of levels: where a line stands, the window, the columns, what is kept still while the nuclei move
node tests/film.test.mjs           # the film: the moments in their order, the last ten picoseconds of a long run kept
node tests/chart.test.mjs          # the plot of the energies: a long run is drawn whole, a short event in it is not lost
node tests/spectrum.test.mjs       # the spectrum of the vibrations: a vibration at its frequency, weighed by the mass, flying left out, too few moments, what is kept
node tests/records-layout.test.mjs # how the charts of the records are arranged: shown, hidden, put at a side of another, read back from the storage
node tests/journal.test.mjs        # the journal of the page: the words of a row, what is one row, the order, the counts, the label of a mark
node tests/share.test.mjs          # shared links: a scenario packed into a link and read back, links that cannot be read, the scenario of a view, the view a link comes with
node tests/actions.test.mjs        # what can be done with what is selected: how the engine's description of an action is read, what is offered, the form and the action written from it; the names of the pieces
```

The calculator in these is the page's module (`engine/chemsim_page.wasm`), through `tools/calculator.mjs`.

## Browser

Headless Chromium, on the machine's GPU:

```sh
node tests/run-browser.mjs render-check.html       # grid-sampled frames against exact evaluation, still frames, frame time
node tests/run-browser.mjs cut-check.html          # the cut: field accuracy on flat cuts through atoms, the cut of the view and its controls
node tests/run-browser.mjs esp-check.html          # potential: shader against CPU, colours, both scales, equipotentials
node tests/run-browser.mjs gxtb-check.html         # the method: chosen in the settings, the world begun again on another with its actions ahead, the two spins of a radical on g-xTB, a saved experiment
node tests/run-browser.mjs frame-check.html        # the frame: the top bar, the film strip, the left panel and its tabs, the panels of the top bar, the layers, the tools of the scene, the records folding
node tests/run-browser.mjs spectrum-check.html     # the charts of the records: on and off, side by side and in rows, the height, what the browser remembers; the spectrum of water, a run too fast for one, how many steps the film has at each speed
node tests/run-browser.mjs film-check.html         # the film: every step kept, a past moment with its own numbers, the world changes only at now, an agent's run goes on meanwhile, back to now
node tests/run-browser.mjs selection-check.html    # the selection: an atom, two atoms, a piece, in the scene and in the tree of the world; the Selected block now and in the past; the layers at the atoms; bond orders only while shown
node tests/run-browser.mjs levels-check.html       # the diagram of levels: heights, colours by the selection, the shape of a line by the pair, the block of the level drawn against the engine's own answer, a run, a past moment, many levels, zoom
node tests/run-browser.mjs journal-check.html      # the journal and the notes: what was done as it was asked for, with its author; the marks of the strip; folding; a row looks at its moment; a note remembers the screen and brings it back
node tests/run-browser.mjs save-check.html         # saved experiments: saving, opening, the run done again to the same end with its actions and notes at their times, Start again and Reset, a copy, the file out and in, a scenario of the engine
node tests/run-browser.mjs share-check.html        # shared links: the panel, what each of the three links holds, the world each opens to (a view at zero, a moment going on, an experiment run again to the same end), a link put into the open page, links that cannot be read, a view of the past
node tests/save-headless.mjs                       # after save-check: the saved file run by the engine without the page (engine/target/release/chemsim) comes to the same end
node tests/run-browser.mjs actions-check.html     # what the person does to the world: the list "Do…", the card of an action, the sliders of two atoms, face to face, a molecule added, a new world, reset to time zero as it was set up, the names of the pieces
node tests/run-browser.mjs md-check.html           # dynamics: start, pause, step, reset, speed, no orbital flicker, the wall
node tests/run-browser.mjs solvent-check.html      # the solvent: chosen at rest and in a run, by a person and by an agent; the picture is in it
node tests/run-browser.mjs agent-check.html        # the API for agents (window.chemsim): the engine's methods through the page, building and relaxing molecules (SMILES, PubChem played back), batches, pace, approval, the camera, loading a scenario
node tests/run-browser.mjs webmcp-check.html --enable-features=WebMCP   # the page's tools as a browser with WebMCP holds them, and calls through the browser
node tests/run-browser.mjs hands-check.html        # second molecule: moving, rotating, clock stops while held, BH3 + NH3 adduct
node tests/run-browser.mjs editor-check.html       # editor by mouse: build, undo, relax; the mode outside time with the world behind it; keep, reload, delete; new world, add to world; coming apart on relaxing; SMILES, PubChem
node tests/run-browser.mjs large-check.html        # large molecules: build, draw, relax, run, cost per step
node tests/run-browser.mjs library-check.html      # every library molecule opens and runs
node tests/run-browser.mjs speed-check.html        # frame time per molecule
node tests/run-browser.mjs site-check.html         # the built dist/: works from a subfolder, no external requests, licences in place
node tests/run-browser.mjs ../not-isolated/tests/isolation-check.html   # served without the two headers, the page says why it does not compute
node tests/screenshot.mjs "mol=bh3nh3&wobble=0" tests/out/app.png 1100x720
node tests/screenshot.mjs "mol=bh3nh3&wobble=0" tests/out/layers.png 1100x720 --do="document.getElementById('layers-open').click()"
```

`--do` runs in the page once it is ready, before the picture is taken.

Flags for `run-browser.mjs`:

- `--angle=vulkan` — Vulkan instead of the default ANGLE/OpenGL. Worth running both: a driver bug that crashed the GPU process showed up only on OpenGL.
- `--scale=1.875` — display scale.
- `--log` — browser and GPU process log in `tests/out/browser.log`.
- `--software` — software renderer (very slow).
- `--enable-features=A,B` — Chromium features to switch on for the run.

For a lost WebGL context:

```sh
node tests/run-browser.mjs context-check.html --scale=1.875   # the context survives a large canvas
node tests/run-browser.mjs gl-bisect.html --log               # after which GL call the context is lost
```

## URL parameters

The page reads these, which is how the checks set it up:

| Parameter | Values |
|---|---|
| `mol`, `second` | molecule key; `second` adds a second molecule |
| `experiment` | experiment key |
| `orb` | `homo`, `lumo`, or an orbital number |
| `body`, `wobble`, `yaw`, `pitch` | view |
| `tool` | `select` or `carry`: that tool is pressed from the start (`look` without it) |
| `view` | the picture of the electrons: `esp`, `equi`, `none` (the cloud of a level without it) |
| `canvas` | `WxH` |
| `bodygrid=0`, `orbgrid=0` | evaluate the body / the orbital exactly at every ray step instead of from the grid |
| `cut=1` | cut the cloud open |
| `cutfield` | `psi`, `rho`: what the face of the cut shows |
| `cutdepth` | distance of the cut from the middle of the view, Å, plus towards the camera |
| `edit` | `1` (editor on the molecule of the scene), `new` (editor on a new molecule) |
| `md=run` | start the dynamics |
| `temp`, `thermostat=0`, `speed`, `dt`, `seed` | dynamics: K, thermostat off, fs/s (0 = max), fs, RNG seed |
| `method` | what the scene is computed with: `g-xTB` (`GFN2-xTB` without it) |
| `solvent` | the medium of the scene, as the engine names it: `water`, `hexane`, … (`app/src/solvents.js`); vacuum without it |
