# What the page does

## The layout

- **The top bar.** The button of the left panel; the name of the experiment with what is in the scene under it, which opens the saved experiments and the list of molecules with **New world**, **Add to world** and **Edit…**, **Build…** and **Find…**; **Save**; **Share**; start or pause, one step, reset; the time, and the button that pins a note to it; the thermostat's temperature and the speed, a word each; **Layers**; the settings of the run; **Agent**.
- **The film strip** under it: how long the run is, the moment that is looked at, and marks of what happened: what the world did, what was done to it, the notes.
- **The left panel**, closed at first, with three tabs. **Experiment** says what a saved experiment holds; **World** is the summary of the world (the method and the energy, or the time, temperature and energies of a run; the gap, what is in the scene, the unpaired electrons, the solvent) over the tree of what is in it; **Journal** lists everything that happened in the world, with its time.
- **The scene**, with the tools of the pointer at its left edge: **Look**, **Select**, **Carry**, and the pencil that opens the molecule editor.
- **The records** under the scene: the charts of a run, drawn from the film (see "The records"). They fold to their heading.
- **The right column**: what is selected, the diagram of the energy levels, and what is known of the level drawn in the scene.

**Layers** is what is drawn. One picture of the electrons: **Level cloud**, **Surface potential**, **Equipotentials**, or **None** (the body, if it is on, and the nuclei). On top of it, any of: **Molecule body**, **Skeleton** (a line for every bond), **Atom names** (N1, B1: the ids the engine knows the atoms by), **Atom charges**, **Cut**, **Wall** (the circle of the wall; the wall itself is a setting of the run). The settings of a layer stand under it. The number on the button is how many things are drawn on top.

## The selection

One thing in the world is selected at a time: an atom, two atoms (bonded or not), or a piece: the atoms that bonds join, a molecule while it holds together. Atoms are selected by their ids and a piece by one of its atoms, so the selection stays what it is along the film and when atoms come and go.

- **In the scene**, with the **Select** tool: a click on an atom selects it, a Shift-click takes a second atom, a double click selects the piece the atom is in, a click beside the atoms selects nothing. A drag turns the view as with **Look**.
- **In the World tab**: a row of an atom (with Shift, the second), a row of a bond (its two atoms), a row of a piece.
- A ring marks each selected atom in the scene: the first in one colour, the second of two in another. The rings are not a layer.

**Selected**, at the top of the right column, says what is known of it. Of an atom: its charge and what it is bonded to, with the bond orders. Of two atoms: the distance, whether they are bonded and since when (from the events of the film: "Bonded since 199.5 fs"), the bond order. Of a piece: how many atoms and its charge. An atom that is not in the world at the moment looked at is said to be so. In its head is **Do…**, the list of what can be done with what is selected (see “Acting on the world”).

**World** lists the pieces with their names, in each its atoms with their charges, and under them the bonds with their orders. What is bonded is the engine's reading (distance against covalent radii); the charges (Mulliken) and the bond orders (Mayer) come with the calculation of the picture, so they are those of the moment that is on the screen, now or in the past. The bond orders are asked of that calculation only while something shows them: the tree in sight, or selected atoms.

## The energy levels

The right column has a diagram: one line per level at the height of its energy.

- **The scale** is the same for every world, 10.6 px to the eV, so a gap of 3 eV looks the same everywhere. The diagram shows a window of energies with the gap in its middle; if the whole spectrum fits, the window holds all of it. How many levels are beyond an edge, and up to what energy, is written at that edge.
- **Levels too close to draw one above another stand side by side**: each takes the first column where it does not touch the level below it. Where a line stands sideways means nothing else. A dense spectrum has narrower lines.
- **The bright part of a line** is how full the level is: all of it for two electrons, half for one, none for an empty level. A level of one spin (see "The method") is half a line, and full with one electron.
- **The gap** is a pale band on the axis, in the column of its numbers; its size comes with the pointer. A world with a half-full level has no gap: a thin mark on the axis at that level.
- **Nothing is written at the lines.** The pointer on a line gives the number of the level, whether it is the highest with electrons (HOMO) or the lowest with room (LUMO), its energy and its electrons. A click draws that level in the scene; the arrow keys go a level up or down. The selection stays what it is.
- **The colour follows what is selected.** One atom or one piece: from grey to its colour by the share of the level on it. Two atoms: from the colour of one to the colour of the other by how the level is divided between the two, and to grey by its share on the other atoms. The key over the diagram names them. With nothing selected the lines have one colour.
- **With two atoms selected the shape of a line says what the level does to the pair**: a thick line holds the two together, a line broken in the middle pushes them apart, a thin line does neither. The threshold is an overlap of 0.1 either way, the engine's.
- **In a world of more than 40 levels** only the three levels on each side of the gap, the level that is drawn and the levels with at least 15 % on what is selected are bright; the rest are a background.
- **The wheel moves the window** along the energies, as it scrolls a page, and so does a drag; **the wheel with Ctrl** (a pinch on a touchpad) zooms about the energy under the pointer, from half the usual scale to eight times. The button that appears in the heading puts the window back.

While the nuclei move, the diagram keeps still where it can: a level keeps its column as long as it does not touch the level below it there, the lines only get narrower, and the window is placed for the energies the levels have lain between since the world was first shown, so it moves a few times at the start of a run and then no more.

Under the diagram stands the level that is drawn in the scene: its number and energy, its electrons, what it does between atoms ("Bonding: holds B1 and N1 together (overlap +0.22)"), and a bar of what it is made of, with the shares of what is selected or, with nothing selected, of its largest atoms; of a single atom also the shares of its shells ("N1 97 % (2p 83, 2s 15)").

The shares, the overlaps and the character of a level are the engine's own reading (Mulliken's), computed by the code that answers an agent's query `orbital`, from the same calculation as the picture: so they are those of the moment on the screen, now or in the past, and an agent asked about the same level gets the same numbers. They are asked of that calculation only for what is shown: the shares of the levels on the selected atoms while something is selected, and the full reading of the one level that is drawn. When another level is drawn or the selection changes on a world that stands, the picture is computed once more with what is now shown.

## The records

Under the scene stand the charts of a run. Each has a button in the heading of the records, **Energy** and **Spectrum**, which turns it on and off; the energies are on at first. A chart is dragged by its name, at its right top corner, onto another chart: let go near the left or the right edge of that one, it comes to stand beside it in the same row; near the top or the bottom, it gets a row of its own above or below. The place is marked while the chart is dragged. The upper edge of the records is dragged to make them higher or lower (the arrow keys do the same when it has the focus); the scene keeps 200 px. The browser remembers which charts are on, how they are arranged and how high the records are.

All charts are drawn from the film, of the moments since the atoms of the world last changed, with time on the same place of each, so that one stands exactly under another; a line marks the moment that is looked at.

- **Energy**: the total and the potential energy, in eV from the potential energy at the first moment drawn. A run of any length is plotted whole: where many moments fall into one column of pixels, the column has their lowest and highest value.
- **Spectrum**: the frequencies the atoms vibrate at, against time. Frequency goes upwards, from 0 to 4500 cm⁻¹, and the colour of a place is how strong the vibration at that frequency is around that time, as sound is drawn in audio editors: from a dark purple for none through red and orange to a light yellow for the strongest. **Log**, beside the name of the chart, puts the frequencies on a logarithmic scale, from 50 cm⁻¹ up, each doubling the same height: the slow motions get more room and the fast vibrations less. A row of the spectrum is as wide at every frequency, so on that scale the bottom of the chart is a few thick rows and the top many thin ones. The choice beside it is how long a window is, which is also the number of samples of its Fourier transform: 256, 512 (at first), 1024, 2048 or 4096 fs, each with how far apart its rows are, from 130 down to 8 cm⁻¹. The browser remembers both. A vibration of the molecule is a level line at its frequency: the stretching of O–H near 3700 cm⁻¹, of C–H near 3000, the bending of water near 1600. The pointer on the chart is told the frequency and the time under it.

**What the spectrum is.** The page works it out from the film, from where the atoms were at each moment; the engine has no part in it, and an agent cannot ask for it. Over a window (512 fs unless another length is chosen) the velocity of every atom is split into frequencies and the squares are added up, each weighed by the mass of its atom: the kinetic energy of the motion at each frequency. Windows follow each other an eighth of their length apart, from the first moment drawn to the last, each drawn at its middle. A longer window tells close frequencies apart better and changes in time worse: twice as long, the rows are half as far apart and the pictures twice as far. At the two ends a window has less of the run within its reach and is of what there is, half of its length at the least: there the lines are wider, and near now the picture is worked out again as the run goes on, until its window is whole. After that it does not change: not when the film of a long run lets go of the moments it was made of. The first picture comes when the run is half a window long. The colours go by how many times weaker a vibration is than the strongest on the chart: ten times weaker is half-way down, a hundred times is not drawn.

**Its limits.**

- It is the spectrum of all the atoms of the world together. Which atoms or which bond a line belongs to, it does not say.
- A molecule that turns as a whole is a bright band at the bottom, under a few hundred cm⁻¹, and is often the strongest thing on the chart; flying steadily is not drawn. The turning is taken away by heating to 0 K with the thermostat off (**Do…**, **Heat**): the atoms stop where they are, and from there the molecule vibrates without turning.
- **?** beside the name of the chart shows these things in short: what the lines are, what the thermostat does, how to take the turning away, what the window is, why a stretch can be empty.
- Two lines closer than about one and a half rows are one band: with a window of 512 fs that is 100 cm⁻¹, and the two stretchings of water, 100 cm⁻¹ apart, are one band. A longer window tells them apart, as long as a thermostat does not widen them more than that. The film keeps ten picoseconds, so a window of 4096 fs has few pictures.
- The frequencies are those of the method the world is computed with and of the time step: with the step of 0.5 fs a vibration near 3700 cm⁻¹ comes out about 20 cm⁻¹ too high, with 1 fs about 80.
- A thermostat blurs every line and makes it flicker: it pushes the atoms at random, which widens a line by 53 cm⁻¹ with a coupling of 100 fs and by ten times that with 10 fs. While it is on, the chart has **thermostat on** over it as a warning. Without a thermostat the lines are as narrow as the window lets them be, and energy can be seen to pass from one vibration to another.
- It needs nearly every step of the run on the film, and the film has them only while the run is held back by its pace (see "The film"): up to about half the speed the world could go at. For water that is some 500 fs/s, for benzene 150 fs/s. Nearer to the full speed the film has holes, a few steps missing here and there. A window may have a sixteenth of its length in holes: its lines are then weaker by a quarter at the most, with a faint glow beside the strongest. A window with more in holes has no picture, and a run at full speed has none at all; the chart says so.

## The film

The page keeps the moments of a run: where each atom was, what was measured there (the energies, the temperature), which atoms the world had, its charge, its unpaired electrons and the calculator with its settings. That is what the engine's `frame` answers, and enough to compute the picture of a moment again from the moment alone. The orbitals are not kept. The film is the page's memory: the engine keeps no past states and cannot be asked about one. It is gone with the run (**Reset**, another molecule, another world loaded by an agent). Of a long run it keeps the last ten picoseconds: what is older leaves the film at its start, the strip and the plot of the energies begin where the film does, and the journal still tells what happened before that, as something that can be read but not looked at.

A press or a drag on the strip looks at the moment under the pointer; the two buttons before the start button go to the start of the film and one moment back, the step button goes one moment forward, and the arrow keys do the same on the strip. What happened is marked on the strip (see "The journal and the notes").

While a past moment is looked at:

- its electrons are computed again, with the calculator the moment had, and the summary, the levels and the picture are those of the moment;
- a line over the scene says which moment it is and where the world stands, with **Back to now**;
- the level drawn is the one most like the level drawn before, if it can be recognised (at least half of the old level is in it); otherwise the level with the same number. A level is compared function by function, so it is not recognised across a stretch of the film in which the molecule has turned;
- the world changes only at now: reset, the Carry tool, the editor, the settings of the run and the lists of molecules stand still and say so. The speed, the layers and the levels are free;
- the person's own run stops when they begin to look back. A run an agent started goes on, its frames come without pictures, and the agent's `look` is refused: the view of the past is the person's own;
- the start button plays the film on from the moment that is looked at, at the speed the world is played at, and stops it when pressed again; a moment chosen meanwhile is where it plays on from. The film ends at now, where the world stands: time itself is let go by a press there.

A change made while time stands (a molecule carried, an agent's action) takes the place of the last moment and adds none.

The film never slows the run. Every frame that is drawn is a moment at no cost: what it reads from the engine is the moment. Reading a moment after a step that no frame follows takes about 0.14 ms, as long as a step of a small molecule, so it is done only while the run is held back by its pace and has the time: a run that is watched (30 or 60 fs/s, say) has every step on its film. A run at full speed has the moments of its frames, some 60 a second: for borane with ammonia one step in thirty. To look closely at something that went by at full speed, run it again at a speed one can watch.

## The journal and the notes

The **Journal** tab of the left panel lists everything that happened in the world, the earliest first: what was done to it and what it did, in one list. What happened at one moment stands under one heading with its time.

- A dot marks what was done, by its author's colour: grey for the person, orange for an agent, hollow for what the page did by itself (the thermal velocities a world starts with, the wall fitted around a molecule that was carried, a fragment taken out after it flew away). A white diamond marks what the world did: a bond formed or broke, a named event of a scenario happened, the electrons were started again, the calculation failed.
- A row says what was asked for: "Pushed NH₃ at BH₃ · 5 kcal/mol", "Placed N1 4.23 Å from B1", "Thermostat 450 K". The engine's own journal (the method `journal`) keeps both: the action as it was asked for, and what it came to, a velocity for each atom, so that a run can be done again. The rows of a journal that is replayed (a saved experiment that was opened) say what was asked for too; a journal that does not have it is told by what its actions came to ("Velocities set for NH₃").
- An action that repeats one its author did at the same moment joins its row: a molecule moved and then turned is one row, "Moved and turned NH₃"; a setting changed twice while time stands shows its last value.
- What an action does to the bonds is told with it: a molecule pushed into another by hand is followed at once by the rows of the bonds that formed.
- A heading counts the actions under it when there are several ("3 agent actions", "2 actions by you"); what the page did by itself is not counted. What was set up before time first went folds into its heading once time goes; any moment with several rows folds and unfolds by a press on its heading.
- The moment that is looked at has a row of its own, after everything that happened up to it ("400.0 fs · now", "197.5 fs · you are looking here"), and the list follows it. A press on a row looks at its moment.

The film strip has the same as marks: a diamond for what the world did, a dot for what was done, a small flag for a note. Marks that would stand closer than 14 px are one mark with their count, coloured by its author when everything in it has one, and labelled in a few words ("3 agent actions", "Bond B1–N1 formed · 1 note"). A mark of one thing looks at its moment; a mark of several opens the journal where they are. What the page did by itself is not marked.

A **note** is a few words pinned to a moment of the film, by the person (the button after the time in the top bar, then Enter) or by an agent. It goes to the moment that is looked at, also a past one, and remembers how the page looked at it: what was selected, the level that was drawn, the layers, the cut, the camera. A press on a note, in the journal or on the strip, looks at its moment that way again; a line over the scene has the words of the note, **Back** (to where the page looked before, and how) and a cross that stays. The cross of a note in the journal takes the note away. A note is no action on the world and the engine knows nothing of it.

The journal and the notes are gone with the world, as the film is, unless the world is saved (below).

## Saved experiments

**Save**, beside the title in the top bar, keeps the world as an experiment under a name: how it was set up, everything that was done in it at its time and by whom, the notes with what each remembers of the screen, and what the pieces are called. What is kept is the journal of the engine, a scenario it runs again; the film is not kept, a run of it makes the film again. The saved experiments live in this browser.

The list **Saved** is in the panel under the title, with what is done with the one chosen in it:

- **Open** puts its world in the place of the one there is, at time zero as it was set up. What was done in it later is ahead: it is done at its time as the world goes on, under its author, and the notes are pinned as the world comes to their moments. The status line says how many actions are ahead and where the saved run ends. There time stands ("The saved run ends here"), and **Start** lets the world go on from it. On the same build of the page the run is the same to the last digit.
- **Export** writes it to a file, JSON. The file is the scenario itself: `chemsim run file.json` runs it in the engine without the page and comes to the same end within the accuracy of the calculation (the page and the command line are two builds). What is the page's own is in `meta.page`, which the engine carries and does not read.
- **Import…** takes in such a file, or any scenario of the engine; one without a name gets the name of its file.
- **Delete** asks once.

The world of a saved experiment has its name in the top bar, and the **Experiment** tab says what it holds and has **Start again**: the saved experiment from zero once more, with everything ahead. **Reset** goes back to how the world was set up and leaves out what the saved run still had ahead; the status line says so. **Save** in such a world saves over the experiment it came from, and **Save as new** keeps another beside it. Saved while its run is being done again, an experiment keeps what was done and what was still ahead.

While a saved run has actions ahead the person can still act on the world; the saved actions are done at their times all the same. The page's own rule that takes out a fragment that flew away rests meanwhile: the saved run has its own such actions.

An agent keeps the world the same way with `save(name)`; what it saved is marked in the list ("· agent").

## Shared links

**Share**, beside **Save** in the top bar, gives the world as a link. All of it is in the link itself, after the `#` of the address: a browser sends that part to no server, so nothing is uploaded and nothing is stored anywhere but in the link. What a link holds is a scenario of the engine, the same document **Export** writes, packed (deflate) and written in the letters an address may have (base64url): `…/index.html#s=…`.

The panel offers three links, each with its length in characters, and **Copy link** copies the chosen one. They differ in how much they carry:

- **View**: the atoms where they stand on the screen, to a ten-thousandth of an angstrom, with the charge, the spin, the method and the medium. Nothing of how they move. Whoever opens it gets a new world at time zero with thermal velocities of its own. It is the shortest, and the only one that can be made of a moment of the past while the page looks back.
- **Moment**: the world exactly as it is now, with the velocity of every atom. It opens at the time it was shared at and goes on from there; how it got there is left out, and **Reset** goes back to the shared moment. The electrons are computed afresh by whoever opens it, so the run from there is the same every time the link is opened, and is the run of the world it was shared from to the accuracy of the calculation, not to the last digit.
- **Experiment**: what **Save** keeps: how the world was set up, everything done in it since at its time, the notes. It opens at time zero with the rest ahead, and its run goes the same way again, to the last digit on the same build of the page.

Every link also carries the name, what the pieces are called, and how the world was looked at when it was shared: the camera, the cut, the level drawn, the layers, the selection. The world it opens is looked at the same way.

A link is opened by the page when it is loaded with it, and when it is put into the address of the page that is open. The address is left without the link afterwards: the world is a world like any other from there on. It has its name in the top bar and is kept nowhere in this browser until it is saved; the **Experiment** tab has **Start again**, which opens what the link held once more. A link that was cut short, or does not hold a scenario, is not opened, and the status line says so; the world stays as it was.

How long a link is depends on the number of atoms: for the eight atoms of BH₃ + NH₃ about 1.1k, 1.8k and 2.4k characters. Most of it is coordinates and velocities, which do not pack. A browser takes far longer addresses than that, but a place a link is pasted into may not: a message of Telegram holds 4096 characters, one of Discord 2000. A world too large for that goes out as a file (**Export**).

## Elements and electrons

All 86 elements GFN2-xTB has parameters for, H to Rn. The basis has s, p and d functions, and all three are drawn. There are no f functions: the 4f electrons of the lanthanides count as core, so each lanthanide is a metal with three valence electrons. The radii and valence counts the page uses are in `engine/src/units.js`; the masses are the engine's.

The number of unpaired electrons (two for O₂, one for a radical) comes with the scene and can be changed in the settings of the run. With GFN2-xTB it only decides how electrons fill the orbitals: that method has no energy difference between up and down spin. With g-xTB it changes the energy, and the two spins get levels of their own. The engine refuses an unpaired count of the wrong parity.

## The method

A world is computed with one of two methods, chosen under **Method** in the settings of the run; the summary of the World tab names it. Both are the engine's calculators, from the axtb library.

- **GFN2-xTB** is what a scene opens with: the faster one, and the one with solvents. Its energy does not depend on spin, and the energies of its empty levels and of ions are several eV off.
- **g-xTB** is three to four times slower in the browser (a step of ammonia and borane 2.0 ms for 0.5 ms, of benzene 5.9 ms for 1.6 ms, of ferrocene 22 ms for 6.7 ms; outside the browser it is about twice as slow). Its energy depends on spin; the energies of ions and of empty levels are about right; a bond that breaks into two radicals comes out several eV too high while the world is said to have no unpaired electrons. It has no solvent: the list of solvents is switched off, and a world that was in one is put in vacuum. It gives the lanthanides f functions, which the pictures cannot be made of yet.

**A world keeps its method.** Choosing another begins the world again: the same atoms set up the same way, at time zero, with everything that was done in it later ahead of it, done at its times as the world goes on (as a saved experiment is opened). The notes, the names of the pieces and the saved experiment the world came from stay. So the two methods are compared on one scene by running it on each. A saved experiment says which method it is on, and is opened on it.

For ammonia and borane 3 Å apart, against DFT (ωB97X/def2-TZVP, the same nuclei), in eV: the lowest empty level is at −6.8 in GFN2-xTB, +0.2 in g-xTB, +1.3 in DFT; the deepest valence level at −16.4, −25.7 and −27.0; the energy to take an electron out, as the ion less the molecule, 14.5, 10.9 and 11.1. g-xTB is not nearer everywhere: it has the pair of B–H levels 1.5 eV above DFT's, above the lone pair of the nitrogen.

**The two spins of a radical.** With g-xTB, in a world with unpaired electrons, a level is for one spin and holds one electron: there are twice as many levels as functions. In the diagram a level of spin up is the left half of a line and a level of spin down the right half; the name of a level says its spin ("Level 7 · spin up · HOMO"). The level with the unpaired electron and its empty twin of the other spin are two lines at two energies. With GFN2-xTB the same radical has one level, half full.

The molecules of the list are at the minimum of their energy in GFN2-xTB; on g-xTB they are a little off theirs. The editor's **Relax** and a molecule an agent builds are relaxed by the method that is chosen. The address takes `method=g-xTB`.

## Electrostatic potential

**Surface potential** under Layers replaces the cloud of a level with the surface of the electron cloud (valence density 0.002 e/bohr³, roughly where molecules touch), coloured by the potential there: red attracts a positive charge (lone pairs, π clouds, anions), blue repels it (acidic hydrogens, the empty orbital of boron, cations).

The colour scale is either fixed at 3 V, so molecules can be compared with each other, or, with **This molecule**, set to the largest value in the scene when it is created.

The potential is computed from point charges, dipoles and quadrupoles on the nuclei and bond midpoints, corrected for the size of the clouds. On the surface it is within about 0.002 Eh (0.05 V) of the potential of the density itself; errors of the minimal-basis density carry over.

**Equipotentials** (the third picture) draw the cloud in grey and two surfaces at ± the slider value (0.1–10 V): red for minus, blue for plus. A surface is not drawn inside the cloud, is cut off 10 bohr from it, and is missing where the potential never reaches the value.

## Dynamics

**The world is there from the start.** A scene that is loaded is at once a world of the engine, standing at time zero with the thermal velocities of the thermostat's temperature. So what is done before time first goes is done in that world like everything after it, and is in its journal: a molecule carried somewhere else, a setting changed, an agent's action. Until time goes the page says "not started", the view stays where it is when a molecule is carried, the wall is fitted again to where the molecules are put, and a temperature that is set is the temperature the run starts at: the velocities are drawn again for it, from the same seed. **Reset** takes the world back to time zero as it was set up there: the molecules that were added, where they were put, how they were pushed. It is the engine's own journal done again up to time zero, so the world at zero is the same to the last digit and a run from it goes the same way. A new world, with new thermal velocities, is begun with **New world**.

**The wall.** An invisible sphere around the centre of the scene pushes back any nucleus that leaves it (a spring of 0.1 Eh/bohr² that takes no energy away), so fragments stay in view. It is drawn as a dashed circle once time goes or while the settings of the run are open, unless the layer **Wall** is off. Its radius defaults to 1.3 Å beyond the farthest nucleus and can be changed in the settings of the run.

With the wall off, fragments fly away. The view follows the centre of what remains, without zooming, and a fragment 10 Å from everything else is dropped from the run, carrying the charge and unpaired electrons found on it. **Reset** brings everything back.

**Moving molecules.** When the scene is in more than one fragment (two molecules, or the parts of one that fell apart), with the **Carry** tool dragging a nucleus moves the fragment it is in now and Shift-drag rotates it. With **Look**, the tool the page starts with, every drag turns the view. What the fragments are is read from the bonds as they are, not from which molecule an atom came with. A single intact molecule is not pulled apart: dragging it rotates the view. During a run, the clock stops while a molecule is held and resumes with the old velocities when it is released. While it is held the page moves it by itself; the world is told once, when it is let go, so one carrying is one action in the engine's journal. A dashed line with a number says how far the carried molecule is from the nearest atom of the others. During a step, only the forces of the calculation, the thermostat and the wall act on the nuclei.

## Acting on the world

The world is built and acted on with the engine's own actions, the ones an agent has. Everything goes into the journal as it was asked for, and is done at now: while the page looks back along the film these controls stand still.

**A new world, and a molecule added.** Under the list of molecules are two buttons. **New world** makes the world the chosen molecule alone, at time zero; the world there was is dropped without a question. **Add to world** brings the molecule into the world as it is now, also after time has gone. It comes to stand beside what is there, at the right of the picture as it is looked at, with 4.2 Å between the nearest atoms along that direction: in the plane of the screen and touching nothing. The camera backs off if it has to. Choosing a molecule in the list changes nothing by itself.

**A world with nothing in it.** The last molecule can be taken out too. The world is then empty and the page says so: nothing is drawn, nothing is listed, **Do…** has nothing to offer. Time goes in it all the same, a moment of it can be looked at on the film, and **Add to world** puts a molecule in the middle of the picture: a world can be built from nothing.

**Two molecules are arranged through two atoms.** Select an atom in each: **Selected** then has two sliders. **Distance** moves the molecule of the atom selected second along the line between the two atoms; **Twist** turns it about that line. The molecule moves in the picture while the slider is held, with the clock stopped; the world is told once, when the slider is let go: one action for a movement of the slider (the engine's `place` for the distance, a turn about the line for the twist). The sliders are there before time goes and after. Carrying a molecule with the pointer is the other way, for what the sliders cannot do.

**Do…** in the head of **Selected** lists what can be done with what is selected. For two atoms in two molecules: **Bring face to face**, **Push together…**, **Heat…**, **Shake…**, **Remove…**; for an atom or a molecule, the ones that take one thing; with nothing selected, **Heat…** of all atoms. Beside each the list says what it would be done to, and the pointer on a row rings those atoms in the scene. A row with “…” opens a card first: in the upper right corner of the scene, where the agent's card stands, with a blue frame. The card says what will be done and at what time, lets one choose what it is done to (which of the two molecules is pushed at which; the molecule or the atom), asks for the numbers, and has **Do** and **Cancel**. A number the engine refuses stays in the card with the engine's words.

The list and the cards are made from the engine's description of its actions (`describe`), not written for each action: an action is offered when it takes atoms and everything it must have can be filled from what is selected and from a form of numbers. An action the engine learns later appears in the list under the engine's name for it. What the page adds for the actions it knows is words, and first values where the engine's example is no guide: the temperature of the thermostat, a new seed, the charge and the spin the engine reads on what is to leave the world. The collision energy of a push starts as that of a thermal collision at the temperature of the world (3/2 kT: 0.9 kcal/mol at 300 K), and a line under it says how many times the thermal one what is written is.

**Bring face to face** is the page's own: each of the two molecules is turned (the engine's `orient`) so that its selected atom faces the selected atom of the other. The side an atom faces with is the first axis the engine has for it: its lone pair; where it has none, the normal of its molecule if that is flat; else the line from the middle of the molecule to the atom.

**The names of the pieces.** The engine names atoms, not groups of them; the names of pieces are the page's. A molecule that came under a name (from the library, from the editor, added by an agent with a name) is remembered with its atoms, and a piece that is exactly those atoms is that molecule. Where there is room (the heading of a piece in the World tab, a hint) it has its full name, “NH₃, ammonia”; in lists, in the journal and on cards a short one: the part of the name before the comma if that is short, else “molecule” with the atom that tells it best (“molecule Ru1”). Two pieces of one name are told apart by an atom in brackets: “H₂O (O1)”, “H₂O (O2)”. What a reaction made is called by its formula with an atom, “BH₆N (B1)”; a lone atom by its id. **Rename**, in **Selected** when a molecule is selected, gives it a name of one's own. The pointer on the heading of a piece in the World tab rings its atoms in the scene.

## Molecule editor

A molecule is made atom by atom in the editor, outside time. The editor is a mode of the page: while it is open, its molecule has the picture, the diagram of levels and the block of the level drawn; the film, the records, the buttons of time and the tools of the scene are out of sight, and the top bar says **Molecule editor**. Its tools stand where the film is, and the molecule with the ways out where the records are. The world stays behind it as it is, with time standing, and is not changed until a way out says so. Atoms cannot be changed in the world itself: bonds exist only in the editor.

**The ways in.**

- The pencil among the tools of the scene opens a copy of a molecule of the world, as it is now: the only one, or, of several, the one that has what is selected (with nothing selected it asks to select one). In a world with nothing in it, it begins a new molecule.
- **Build…**, under the name of the experiment, begins a new molecule from methane; **Find…** opens one taken from PubChem or built from SMILES.
- **Edit…**, beside **New world** and **Add to world**, opens the molecule the list has chosen.

One of your own molecules is opened as itself, with its name and **Delete**; any other as the start of a new one.

**In the editor.**

- Every atom arrives with its hydrogens; click a hydrogen to replace it with the selected element.
- Drag from atom to atom to draw a bond; click a bond to make it double or triple.
- The eraser removes atoms, bonds or single hydrogens (leaving a radical).
- **Relax** moves the nuclei to the nearest energy minimum. On the way only the skeleton is shown: the steps are those of a search, not a motion of the molecule. The cloud returns where it stops, and the bonds are read again from where the atoms are: one that is no longer there is not drawn.
- **XYZ…** shows the coordinates as text and accepts pasted geometry.
- What the pointer is on is what is seen: the disc of an atom is the atom, what shows of a bond between two discs is the bond, and an atom is also taken a little outside its disc where no bond is near.

**The ways out.** Three of them relax the molecule first, in sight:

- **Keep** puts it under **My molecules** (in `localStorage`); from there it works like any library molecule. The world has the screen again, as it was.
- **New world** makes it the world, alone and at time zero.
- **Add to world** adds it to the world as it is now, beside what is there.

**Cancel** keeps nothing. If the molecule comes apart while it is relaxed, the editor stays open and says what it came apart into: that is the answer to whether it holds together at all. Undo takes it back as it was drawn; a second press of the way out takes the pieces. A molecule sent into the world is not put on the shelf, and is called in the world by its name, or by its formula if it has none.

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
- **The page's own.** `page()` says how the person watches and what they see: the moment of the film on the screen, what is selected, the level whose cloud is drawn, the layers. `select(what)` selects an atom, two atoms or a molecule for them; `note(text)` pins a note to a moment; `save(name)` keeps the world as a saved experiment, marked as the agent's. `pause()` stops the clock; `wait()` gives the answer of a request that has not finished; `batch(requests, { name })` makes several requests one call, each seeing what the ones before it did, the first refusal ending it. `look({ at, along | side | from | yaw, pitch, fit | distance, follow })`, `view()` and `release()` are the person's camera: the agent names what to show as the engine writes points, axes and selectors (the middle of a bond, seen from its side, with both molecules in the frame); the page asks the engine where those are, moves there by itself and follows the atoms while the run goes. Nothing of it goes into the journal.

The same functions are also registered with the browser as tools (WebMCP), each with its description and the schema of its arguments, so that an agent whose browser takes tools from a page is shown them before it calls anything, as over MCP. WebMCP is a draft: late in 2026 Chromium has it behind a flag or an origin trial, Playwright MCP and chrome-devtools-mcp read it, and Claude in Chrome does not yet. In a browser without it nothing is registered and `window.chemsim` is as it was.

In the page, time passes at a pace the person can watch: `run` goes through the page's clock and answers when the run has come to stand, with the reply the engine gives for the whole of it.

The text of the page says, to an agent that reads it, that agents can work here and where to begin (`window.chemsim.help()`); the line is not in sight. The agent has no panel and no feed of its own on the page: what it says, it says where the person talks to it (the side panel of the browser), and what it does shows where what the person does shows, with the agent's colour: in the journal, on the film strip, in the notes. The **Agent** button of the top bar carries the pace in a word, its dot fills with the agent's first request, and it opens a panel with what the person has over the agent:

- **Pace.** At Slow and Normal every action is shown as a movement with a pause after it, and the agent's runs go at most 5 or 20 fs/s; at Fast, as quickly as the agent asks. A caption over the scene says what the agent is doing.
- **Ask me first.** Whatever changes the world waits on a card in the upper right corner of the scene, which says what the agent wants and at what time of the world: **Allow**, **Decline**, or **Allow all while time stands**. The last allows this and every action that follows until time next goes, so that a world can be set up without a yes for every atom moved; letting time go and loading another world are always asked about, and the panel says while it holds, with **Ask again** to end it. A batch is one card with its steps, allowed or declined whole. What is declined is not done and is not in the journal. Questions about the world, the selection and notes are not asked about.
- **Agent may select.** On, the agent's `select` changes the selection of the page, and a line over the scene says so for a few seconds ("Agent selected N1 and B1 and turned the view"), with **Back** to the selection and the view the person had. Off, what it would select is shown as a suggestion with a **Select** button.
- **Agent may move the camera.** Off, `look` is refused. On, whatever the person does with the view stops the agent's movement and is reported to it; **Release** sends the view back to the middle of the scene.

A request that has not finished within `wait_s` (25 s) answers `awaiting_approval` or `still_running`, and `wait()` gives its answer later, so that an agent whose calls time out loses nothing. The first request starts a paused run if there is none, as **Start** would. Every answer is JSON; a refusal is `{ error, consequence }`, as the engine writes it, and leaves the world as it was. With PubChem, the person's browser sends the name of the compound there; nothing else leaves the page.
