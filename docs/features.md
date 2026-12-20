# What the page does

## Elements and electrons

All 86 elements GFN2-xTB has parameters for, H to Rn. The basis has s, p and d functions, and all three are drawn. There are no f functions: the 4f electrons of the lanthanides count as core, so each lanthanide is a metal with three valence electrons. The radii and valence counts the page uses are in `engine/src/units.js`; the masses are the engine's.

The number of unpaired electrons (two for O₂, one for a radical) comes with the scene and can be changed under Settings in the dynamics panel. It only decides how electrons fill the orbitals: GFN2-xTB has no energy difference between up and down spin. The engine refuses an unpaired count of the wrong parity.

## Electrostatic potential

**Potential** in the top bar replaces the orbital with the surface of the electron cloud (valence density 0.002 e/bohr³, roughly where molecules touch), coloured by the potential there: red attracts a positive charge (lone pairs, π clouds, anions), blue repels it (acidic hydrogens, the empty orbital of boron, cations).

The colour scale is either fixed at 3 V, so molecules can be compared with each other, or, with **This molecule**, set to the largest value in the scene when it is created.

The potential is computed from point charges, dipoles and quadrupoles on the nuclei and bond midpoints, corrected for the size of the clouds. On the surface it is within about 0.002 Eh (0.05 V) of the potential of the density itself; errors of the minimal-basis density carry over.

**Equipotentials** (the third view) draw the cloud in grey and two surfaces at ± the slider value (0.1–10 V): red for minus, blue for plus. A surface is not drawn inside the cloud, is cut off 10 bohr from it, and is missing where the potential never reaches the value.

## Dynamics

**The wall.** An invisible sphere around the centre of the scene pushes back any nucleus that leaves it (a spring of 0.1 Eh/bohr² that takes no energy away), so fragments stay in view. It is drawn as a dashed circle while a run exists or the settings are open. Its radius defaults to 1.3 Å beyond the farthest nucleus and can be changed under Settings.

With the wall off, fragments fly away. The view follows the centre of what remains, without zooming, and a fragment 10 Å from everything else is dropped from the run, carrying the charge and unpaired electrons found on it. **Reset** brings everything back.

**Moving molecules.** When the scene is in more than one fragment (two molecules, or the parts of one that fell apart), dragging a nucleus moves the fragment it is in now and Shift-drag rotates it. What the fragments are is read from the bonds as they are, not from which molecule an atom came with. A single intact molecule is not pulled apart: dragging it rotates the view. During a run, the clock stops while a molecule is held and resumes with the old velocities when it is released. During a step, only the forces of the calculation, the thermostat and the wall act on the nuclei.

## Molecule editor

**Edit** opens the current scene in the editor; **New** starts from methane.

- Every atom arrives with its hydrogens; click a hydrogen to replace it with the selected element.
- Drag from atom to atom to draw a bond; click a bond to make it double or triple.
- The eraser removes atoms, bonds or single hydrogens (leaving a radical).
- **Relax** moves the nuclei to the nearest energy minimum. On the way only the skeleton is shown: the steps are those of a search, not a motion of the molecule. The cloud returns where it stops.
- **Done** relaxes and saves the molecule under **My molecules** (in `localStorage`); from there it works like any library molecule.
- **XYZ…** shows the coordinates as text and accepts pasted geometry.

The toolbar has H, C, N, O, F, P, S and Cl; **…** opens the periodic table, and the last three elements picked there stay on the toolbar. B, C, N, O, F, Si, P, S, Cl, Br and I arrive with hydrogens; everything else (metals, noble gases) arrives bare, and its bonds are drawn by hand.

## Molecules from PubChem and SMILES

**Find…** fetches a compound from [PubChem](https://pubchem.ncbi.nlm.nih.gov/) by name or CID, or builds one from SMILES, and opens it in the editor. PubChem's computed 3D structure is used when it exists; otherwise (salts, metal compounds) the geometry is built from PubChem's SMILES. Pressing Enter builds input that parses as SMILES and searches for anything else. **SMILES…** in the editor shows the current molecule as SMILES and accepts a replacement.

The search is the only request the page makes outside its own folder, and nothing is sent until the button is pressed.

SMILES support: stereo marks (`@`, `/`, `\`) and isotopes are ignored, so one of two mirror images comes out, either one. Output uses explicit bond orders (benzene is `C1=CC=CC=C1`), and the charge of an ion goes on the atom its bonds point to.

## Agents

The page has an API for AI agents in `window.chemsim`. Any agent that can run JavaScript in the page can use it: Claude in Chrome, or a coding agent (Claude Code, Codex, Gemini CLI, Cursor) with [chrome-devtools-mcp](https://github.com/ChromeDevTools/chrome-devtools-mcp) or Playwright MCP. There is no server and no account: the agent works in the page the person opened, on the same world, and the calculation runs in that tab. `chemsim.help()` is where an agent begins.

It has three parts.

- **The methods of the engine**, as its MCP server has them: `start`, `query`, `act`, `run`, `resume`, `retry`, `watch`, `stop_watching`, `journal`, `save_world`, `frame`, `describe`, `help`, with the same arguments and the same replies (`engine/core/API.md`). An agent in the page and an agent over MCP write the same thing, and the engine explains itself to both: `help()` leads in (an introduction and topics to read), `describe` is the reference (how exactly each thing is written). The page adds to each what only it has: a topic about the page, and the descriptions of its own functions. What an agent does is journalled as `ai`; settings it changes (`set`) show in the controls; after `add`, `remove` or `start` the page rebuilds its scene from the world, so that its atoms are numbered as the world's. A molecule put beyond the wall makes the wall grow (journalled as `auto`).
- **Molecules.** `build(what)` gives a molecule as the engine's `add` takes it, from a key of the library (`molecules()`), from SMILES (`{ smiles }`) or from PubChem (`{ pubchem: name or CID }`); one built from SMILES or taken from PubChem is relaxed first. `relax(molecule)` takes any molecule to the nearest minimum of its energy. Both run on a thread of their own, apart from the run and from the pictures, and neither touches the world: the agent writes `add` itself. A built molecule is kept while the page is open, not under **My molecules**.
- **The page's own.** `page()` says how the person watches; `pause()` stops the clock; `wait()` gives the answer of a request that has not finished; `batch(requests, { name })` makes several requests one call, each seeing what the ones before it did, the first refusal ending it. `look({ at, along | side | from | yaw, pitch, fit | distance, follow })`, `view()` and `release()` are the person's camera: the agent names what to show as the engine writes points, axes and selectors (the middle of a bond, seen from its side, with both molecules in the frame); the page asks the engine where those are, moves there by itself and follows the atoms while the run goes. Nothing of it goes into the journal.

The same functions are also registered with the browser as tools (WebMCP), each with its description and the schema of its arguments, so that an agent whose browser takes tools from a page is shown them before it calls anything, as over MCP. WebMCP is a draft: late in 2026 Chromium has it behind a flag or an origin trial, Playwright MCP and chrome-devtools-mcp read it, and Claude in Chrome does not yet. In a browser without it nothing is registered and `window.chemsim` is as it was.

In the page, time passes at a pace the person can watch: `run` goes through the page's clock and answers when the run has come to stand, with the reply the engine gives for the whole of it.

The **Agent** panel is there from the start, folded to one line that says, to the person and to an agent that reads the page, that agents can work here and where to begin (`window.chemsim.help()`). It unfolds with the agent's first request. What the person has over the agent there:

- **Pace.** At Slow and Normal every action is shown as a movement with a pause after it, and the agent's runs go at most 5 or 20 fs/s; at Fast, as quickly as the agent asks. A caption over the scene says what the agent is doing, and a feed keeps its actions, questions, answers and findings.
- **Ask me first.** Whatever changes the world waits on a card over the scene: a single request is allowed or refused, a batch is run whole, gone through step by step, or refused. Questions about the world are not asked about.
- **Agent may move the camera.** Off, `look` is refused. On, whatever the person does with the view stops the agent's movement and is reported to it; **Release** sends the view back to the middle of the scene.

A request that has not finished within `wait_s` (25 s) answers `awaiting_approval` or `still_running`, and `wait()` gives its answer later, so that an agent whose calls time out loses nothing. The first request starts a paused run if there is none, as **Start** would. Every answer is JSON; a refusal is `{ error, consequence }`, as the engine writes it, and leaves the world as it was. With PubChem, the person's browser sends the name of the compound there; nothing else leaves the page.
