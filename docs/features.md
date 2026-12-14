# What the page does

## Elements and electrons

All 86 elements GFN2-xTB has parameters for, H to Rn. The basis has s, p and d functions, and all three are drawn. There are no f functions: the 4f electrons of the lanthanides count as core, so each lanthanide is a metal with three valence electrons. Masses, radii and valence counts are in `engine/src/units.js`.

The number of unpaired electrons (two for O₂, one for a radical) comes with the scene and can be changed under Settings in the dynamics panel. It only decides how electrons fill the orbitals: GFN2-xTB has no energy difference between up and down spin. The engine refuses an unpaired count of the wrong parity.

## Electrostatic potential

**Potential** in the top bar replaces the orbital with the surface of the electron cloud (valence density 0.002 e/bohr³, roughly where molecules touch), coloured by the potential there: red attracts a positive charge (lone pairs, π clouds, anions), blue repels it (acidic hydrogens, the empty orbital of boron, cations).

The colour scale is either fixed at 3 V, so molecules can be compared with each other, or, with **This molecule**, set to the largest value in the scene when it is created.

The potential is computed from point charges, dipoles and quadrupoles on the nuclei and bond midpoints, corrected for the size of the clouds. On the surface it is within about 0.002 Eh (0.05 V) of the potential of the density itself; errors of the minimal-basis density carry over.

**Equipotentials** (the third view) draw the cloud in grey and two surfaces at ± the slider value (0.1–10 V): red for minus, blue for plus. A surface is not drawn inside the cloud, is cut off 10 bohr from it, and is missing where the potential never reaches the value.

## Dynamics

**The wall.** An invisible sphere around the centre of the scene pushes back any nucleus that leaves it (a spring of 0.1 Eh/bohr² that takes no energy away), so fragments stay in view. It is drawn as a dashed circle while a run exists or the settings are open. Its radius defaults to 1.3 Å beyond the farthest nucleus and can be changed under Settings.

With the wall off, fragments fly away. The view follows the centre of what remains, without zooming, and a fragment 10 Å from everything else is dropped from the run, carrying the charge and unpaired electrons found on it. **Reset** brings everything back.

**Moving molecules.** With two molecules in the scene, or fragments of one, dragging a nucleus moves its molecule and Shift-drag rotates it. A single intact molecule is not pulled apart: dragging it rotates the view. During a run, the clock stops while a molecule is held and resumes with the old velocities when it is released. During a step, only the forces of the calculation, the thermostat and the wall act on the nuclei.

## Molecule editor

**Edit** opens the current scene in the editor; **New** starts from methane.

- Every atom arrives with its hydrogens; click a hydrogen to replace it with the selected element.
- Drag from atom to atom to draw a bond; click a bond to make it double or triple.
- The eraser removes atoms, bonds or single hydrogens (leaving a radical).
- **Relax** moves the nuclei to the nearest energy minimum.
- **Done** relaxes and saves the molecule under **My molecules** (in `localStorage`); from there it works like any library molecule.
- **XYZ…** shows the coordinates as text and accepts pasted geometry.

The toolbar has H, C, N, O, F, P, S and Cl; **…** opens the periodic table, and the last three elements picked there stay on the toolbar. B, C, N, O, F, Si, P, S, Cl, Br and I arrive with hydrogens; everything else (metals, noble gases) arrives bare, and its bonds are drawn by hand.

## Molecules from PubChem and SMILES

**Find…** fetches a compound from [PubChem](https://pubchem.ncbi.nlm.nih.gov/) by name or CID, or builds one from SMILES, and opens it in the editor. PubChem's computed 3D structure is used when it exists; otherwise (salts, metal compounds) the geometry is built from PubChem's SMILES. Pressing Enter builds input that parses as SMILES and searches for anything else. **SMILES…** in the editor shows the current molecule as SMILES and accepts a replacement.

The search is the only request the page makes outside its own folder, and nothing is sent until the button is pressed.

SMILES support: stereo marks (`@`, `/`, `\`) and isotopes are ignored, so one of two mirror images comes out, either one. Output uses explicit bond orders (benzene is `C1=CC=CC=C1`), and the charge of an ion goes on the atom its bonds point to.

## Agents

The page has an API for AI agents in `window.chemsim`. Any agent that can run JavaScript in the page can use it: Claude in Chrome, or a coding agent (Claude Code, Codex, Gemini CLI, Cursor) with [chrome-devtools-mcp](https://github.com/ChromeDevTools/chrome-devtools-mcp) or Playwright MCP. There is no server and no account: the agent works in the page the person opened, on the same world, and the calculation runs in that tab. `chemsim.help()` describes the API to the agent itself.

- `status()`, `observe(query | queries)`, `events(since)`, `journal()`, `save_world()`: what is in the world, the engine's queries (distances, axes, interaction energies, contacts, charges…), what it noticed (bonds formed and broken), what was done and by whom.
- `intervene(action | actions)`: the actions of the scenario format (`place`, `orient`, `push`, `thermalize`, `shake`, `set`…), applied at the next step boundary and journalled as `ai`. The status line says what the agent did, and settings it changed (`set`) show in the controls. `add` and `remove` are refused for now: the page cannot yet follow a change in which atoms there are.
- `run({ for_fs, until_event, speed, wait_s })`, `pause()`, `step(n)`: the clock. A run with a limit answers when it stops, with the events on the way; one without answers at once.

The first question starts a paused run if there is none, as **Start** would. Every answer is JSON; a failure is `{ error }` and leaves the world as it was.
