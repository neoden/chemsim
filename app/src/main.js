import { registerTools } from './agent-webmcp.js';
import { createEngineClient } from './workers/client.js';
import { FogRenderer, project, cameraBasis, turnCamera } from './render/fog.js';
import * as P from './plane.js';
import { buildScene, translated, rotated, turnedAbout, placeBeside, aboutItsMiddle, nearestAcross, unpairedOf, unpairedTogether, NO_TURN, thenTurned, asOneTurn, fragments, readingOf, marksOfTwo, composition, bondsOf, idsOf, formulaOf } from './scene.js';
import { afterClickOnAtom, inScene } from './selection.js';
import { createEditMode } from './editmode.js';
import { withBonds } from './editor.js';
import { savedMolecules } from './shelf.js';
import { savedExperiments, keepExperiment, removeExperiment, newExperimentId, pagePartOf, withPagePart, aboutExperiment, fileNameOf, fileTextOf, scenarioOfFile } from './saved.js';
import { linkOf, scenarioOfFragment, scenarioOfView, viewRead } from './share.js';
import { createView, viewFromUrl, espFull } from './view.js';
import { fixSigns, frontier, firstShown, overlapMatrix, followOrbitals, shareOfLevel, spinOfLevel, holdsOfLevel } from './orbitals.js';
import { chargeSites, potentialScale } from './esp.js';
import { methodNamed, scenarioOnMethod } from './methods.js';
import { BOHR_ANGSTROM, HARTREE_EV, NUMBERS, VALENCE, SYMBOLS } from '../engine/src/units.js';
import { createAgent } from './agent.js';
import { createRun } from './run.js';
import { createCanvasInput, local, unproject, atomAt } from './canvas-input.js';
import { createLevels, nameOfLevel } from './ui/levels.js';
import { createLevelDrawn } from './ui/level-drawn.js';
import { atTheGap } from './levels-layout.js';
import { createInfo } from './ui/info.js';
import { createLayers } from './ui/layers.js';
import { createFrame } from './ui/frame.js';
import { createRecords } from './ui/records.js';
import { createCharts } from './ui/charts.js';
import { createFilm } from './film.js';
import { createFilmStrip } from './ui/film-strip.js';
import { createJournal, authorOf, PERSON, AGENT, PAGE } from './journal.js';
import { rowSaid, whatItRepeats, eventRowSaid } from './journal-words.js';
import { said, unitSaid } from './agent-words.js';
import { createNames } from './names.js';
import { actionsRead, offersFor, unitOf, valuesOfExample, written, writtenBare } from './actions.js';
import { ONE_AT_A_TIME, inTheOrderOfTheList, labelOfAction, labelOfField, doneTo, titleOf, thermalEnergy, collisionSaid } from './action-words.js';
import { createJournalList } from './ui/journal.js';
import { inBohr, inFemtoseconds } from './quantities.js';
import { createTools } from './ui/tools.js';
import { createExperimentTab } from './ui/experiment.js';
import { createSavedList } from './ui/saved-list.js';
import { createSharePanel } from './ui/share.js';
import { createSelected } from './ui/selected.js';
import { createDoList } from './ui/do-list.js';
import { createActionCard } from './ui/action-card.js';
import { createWorldTree } from './ui/world.js';
import { createSceneMarks } from './ui/scene-marks.js';
import { timeText, fmt } from './ui/format.js';
import { createCutPanel } from './ui/cut.js';
import { createDynamicsPanel } from './ui/dynamics.js';

const $ = (id) => document.getElementById(id);
const params = new URLSearchParams(location.search);
const canvas = $('view'), labels = $('labels'), statusEl = $('status');
const setStatus = (text, error = false) => { statusEl.textContent = text; statusEl.classList.toggle('error', error); };

const reduceMotion = window.matchMedia?.('(prefers-reduced-motion: reduce)').matches;

const state = {
  // The molecules of the library the world was begun with, by their keys: one, or two when
  // the address names a second (second: '' for none). What was added to the world since is
  // in the world, not here.
  mol: params.get('mol') || 'h2o',
  second: params.get('second') || '',
  // The molecule the world was begun with when it is not in the list: one that came straight
  // from the editor, or one taken off the shelf since. null: the keys above say.
  offShelf: null,
  unpaired: 0, // number of unpaired electrons in the scene (set from the scene, changeable in the settings)
  // The saved experiment the world was opened from, or was last saved as: { id, name }; null
  // for a world that is neither (saved.js). A world that came by a link (share.js) is kept
  // nowhere in this browser: { id: null, name, scenario }, with the scenario the link held.
  saved: null,
  result: null,
  molecule: null, // the scene: see scene.js
  // dynamics: settings, and the running session (null while the molecule is static)
  settings: {
    temperature: +(params.get('temp') ?? 300), // K, target of the thermostat
    thermostat: params.get('thermostat') !== '0',
    speed: params.has('speed') ? +params.get('speed') : 30, // fs of simulation per second; 0 = as fast as possible
    dt: +(params.get('dt') ?? 0.5), // fs
    tau: 100, // fs, coupling time of the thermostat
    method: methodNamed(params.get('method')).name, // what the scene is computed with, as the engine names it (methods.js)
    etemp: 300, // K, electronic temperature
    solvent: params.get('solvent') || null, // the medium the scene is in, as the engine names it (solvents.js); null: vacuum
    wall: true, // the soft wall around the scene during dynamics
    wallRadius: null, // its radius set by hand, angstrom; null: by the size of the scene, see wallFor in run.js
  },
  // wallRadius: of the wall, bohr, also while it is switched off; wallCenter: its centre in the
  // world; extent: the radius the nuclei are drawn within; origin: the point of the world the
  // view is centred on (the world's coordinates never move: the view follows what is in it)
  // fragmentOf: for every atom the number of the fragment the engine reads it in, as of the last frame
  md: null, // { session, running, wallRadius, wallCenter, origin, extent, planeRadius, time, steps, epot, ekin, etot, temperature, rate, fragmentOf }
  frames: 0, // dynamics frames shown so far
};
// how the page looks at the world (view.js): what is drawn, the orbital, the cut, the camera
const { view, set: setView, on: onView } = createView(viewFromUrl(params, { reduceMotion }));
let shownCamera = view.camera; // the camera of the last drawn frame, wobble included

let renderer, library, dirty = true, overlay = false, last = 0, slow = 0, lastMolKey = null;
// The cloud is drawn from the orbital grid while the picture changes. Once it has stood still
// for STILL_MS it is drawn once more, exactly: `refined` says that this has been done.
const STILL_MS = 200;
let drawnAt = 0, refined = false;
let scale = Math.min(window.devicePixelRatio || 1, 1.25);
let resolveReady;
const ready = new Promise((r) => (resolveReady = r));

// test hook: ?canvas=496x420 pins the canvas size
if (params.has('canvas')) {
  const [w, h] = params.get('canvas').split('x');
  canvas.style.cssText = `width:${w}px;height:${h}px;flex:none`;
}

try {
  // test hooks: ?bodygrid=0 evaluates the body density exactly at every ray step,
  // ?orbgrid=0 the selected orbital as well (every frame is then an exact one)
  renderer = new FogRenderer(canvas, { bodyGrid: params.get('bodygrid') !== '0', orbGrid: params.get('orbgrid') !== '0' });
} catch (e) {
  setStatus(e.message, true);
  throw e;
}
canvas.addEventListener('webglcontextlost', (e) => {
  e.preventDefault();
  setStatus('The browser lost its graphics context (WebGL). Reload the page; if that does not help, restart the browser.', true);
});
const engine = createEngineClient();

const withBohr = (m) => ({ ...m, bohr: Float64Array.from(m.xyz, (v) => v / BOHR_ANGSTROM) });
// a molecule in the list, under the heading of its group; one that is there already is renamed
function listMolecule(m) {
  const select = $('mol');
  const old = [...select.options].find((o) => o.value === m.key);
  if (old) { old.text = m.name; return; }
  const name = m.group || 'Other';
  let group = [...select.querySelectorAll('optgroup')].find((g) => g.label === name);
  if (!group) { group = document.createElement('optgroup'); group.label = name; select.append(group); }
  group.append(new Option(m.name, m.key));
}

async function loadLibrary() {
  const lib = await (await fetch(new URL('./library.json', import.meta.url))).json();
  // the library, then the molecules the user has made in the editor
  library = [...lib.molecules, ...savedMolecules()].map(withBohr);
  library.forEach(listMolecule);
  if (!library.some((m) => m.key === state.mol)) state.mol = library[0].key;
  $('mol').value = state.mol;
  if (!library.some((m) => m.key === state.second)) state.second = '';
  // formulas as people write them, for the "now in the scene" line: taken from the library
  // names (their composition in the program's own order -> the text before the comma)
  for (const m of library) {
    if (m.custom) continue;
    const key = composition({ elements: m.elements, positions: m.bohr });
    if (!key.includes(' ')) FORMULAS[key] ??= m.name.split(',')[0].replace(/[⁺⁻]/g, '');
  }
}

// products that are not in the library, by the program's own composition string
const FORMULAS = {
  HO: 'OH', H: 'H', F: 'F', O: 'O', FHLi: 'LiF·H', H2LiO: 'Li·H₂O', CN: 'CN', O2: 'O₂', H5O2: 'H₅O₂', C2H5: 'C₂H₅', CH2N: 'HCNH', HO2: 'HO₂', H2O3: 'H₂O₃',
  FH2NaO: 'NaF·H₂O', FH2LiO: 'LiF·H₂O', CHNaO3: 'NaHCO₃', F2Li2: 'Li₂F₂', F2Na2: 'Na₂F₂', H2Li2: 'Li₂H₂', BFH3: 'BH₃F', CH3BO: 'BH₃CO', BF3H3N: 'BF₃NH₃',
  H3LiO: 'LiH·H₂O', H3NaO: 'NaH·H₂O', H4NaO2: 'NaOH·H₂O', CHLiO2: 'LiH·CO₂', Be2H4: 'Be₂H₄', C2H3O2: 'CH₃COO', CHO2: 'HCOO',
};
const SUB = '₀₁₂₃₄₅₆₇₈₉';
// 'H2O + H4N' -> 'H₂O + NH₄'; of a world with nothing in it, ''
const pretty = (text) => (text === '' ? [] : text.split(' + ')).map((part) => {
  const [, count, f] = part.match(/^(\d+ )?(.+)$/);
  return (count ? count.trim() + ' ' : '') + (FORMULAS[f] ?? f.replace(/\d/g, (d) => SUB[d]));
}).join(' + ');

// ---- what the pieces of the world are called (names.js)
const names = createNames({ formulaSaid: (elements) => pretty(formulaOf(elements)) });

// The pieces of a scene as its reading of fragments has them: for each the ids and the
// elements of its atoms, in the order of the fragments.
function piecesOf(molecule, reading) {
  const ids = idsOf(molecule);
  const pieces = Array.from({ length: reading.count }, () => ({ atoms: [], elements: [] }));
  reading.fragmentOf.forEach((fragment, place) => {
    pieces[fragment].atoms.push(ids[place]);
    pieces[fragment].elements.push(molecule.elements[place]);
  });
  return pieces;
}

// The names of the pieces of a scene, by the numbers of its fragments: [{ short, full }].
// They are worked out once for a scene and a reading, and again when a name is given.
let namedFor = { molecule: null, fragmentOf: null, changes: -1, pieces: [], names: [] };
function piecesNamed(molecule, reading) {
  const isTheSame = namedFor.molecule?.elements === molecule.elements && namedFor.molecule?.ids === molecule.ids
    && namedFor.fragmentOf === reading.fragmentOf && namedFor.changes === names.changes();
  if (!isTheSame) {
    const pieces = piecesOf(molecule, reading);
    namedFor = { molecule, fragmentOf: reading.fragmentOf, changes: names.changes(), pieces, names: names.of(pieces) };
  }
  return namedFor;
}

// The fragments the scene is in now: { fragmentOf: for every atom the number of its fragment,
// count }. In a run the engine says, with the frame that is on the screen. With no run the
// page reads them from where the atoms are (fragments in scene.js), by the rule the engine
// has for a geometry it judges afresh.
function fragmentsNow() {
  const scene = state.molecule;
  const fromTheEngine = state.md?.fragmentOf;
  if (fromTheEngine && fromTheEngine.length === scene.elements.length) return readingOf(fromTheEngine);
  return fragments(scene);
}

// ---- the film, and the moment of it that is looked at
// The film (film.js) keeps every moment of the run. The page shows either the world as it
// is now, which is the last moment, or an earlier one: then `past` says which.
//   number      of the moment in the film
//   moment      the moment itself: its time is in the top bar and on the strip at once
//   drawn       what is on the screen of the past, once the electrons of a moment have
//               been computed: { moment, molecule, result, origin }. Until the first is,
//               the screen still has the world as it is now. molecule: the atoms of the
//               moment as a scene of the page, about their own middle; origin: that
//               middle in the world, bohr.
//   worldMoved  the world has changed since the page began to look back
// state.molecule and state.result stay what they are, the world as it is now: whatever
// acts on the world (the hands, an agent, the run) goes on reading them.
const film = createFilm();
let past = null;

// The molecule under the hands of the molecule editor while it is open (editmode.js), or
// null. It has the screen then, and the world stays behind it as it is.
//   molecule   the molecule as a scene of the page (scene.js, looseScene)
//   result     its electrons, or null while they are not computed: on the way of a
//              relaxation, or for a structure that cannot be calculated
//   unpaired   the unpaired electrons it is computed with
//   reading    the fragments its atoms are in, read from where they are
let edited = null;

function shownMolecule() {
  if (edited) return edited.molecule;
  return past?.drawn ? past.drawn.molecule : state.molecule;
}
function shownResult() {
  if (edited) return edited.result;
  return past?.drawn ? past.drawn.result : state.result;
}
// The fragments of what is on the screen.
function fragmentsShown() {
  if (edited) return edited.reading;
  if (past?.drawn) return readingOf(past.drawn.moment.fragmentOf);
  return fragmentsNow();
}

// The bonded pairs of the world as it is now, each as two places of the scene. In a run the
// engine says, with the frame that is on the screen. With no run the page reads them from
// where the atoms are (bondsOf in scene.js), once for a scene.
let bondsReadFor = { molecule: null, bonds: [] };
function bondsNow() {
  const scene = state.molecule;
  const md = state.md;
  if (md?.bonds && md.fragmentOf?.length === scene.elements.length) return md.bonds;
  if (bondsReadFor.molecule !== scene) bondsReadFor = { molecule: scene, bonds: bondsOf(scene) };
  return bondsReadFor.bonds;
}
// The bonds of what is on the screen.
function bondsShown() {
  // (the editor draws the bonds of its molecule by itself)
  if (edited) return [];
  if (past?.drawn) return past.drawn.moment.bonds;
  return bondsNow();
}

// The legend of the colours an orbital has where its parts on two fragments overlap: shown
// while the scene is in two fragments.
function showLegendOfTwo(reading) {
  const hidden = reading.count !== 2;
  for (const element of document.querySelectorAll('.two-only')) {
    if (element.hidden !== hidden) element.hidden = hidden;
  }
}

const SEVERAL_HINT = 'More than one molecule: select an atom in each (click one, Shift-click the other) to set how far apart and how turned they are, and “Do…” for what else can be done. Or carry a molecule with the Carry tool.';
// What the line of the scene says when nothing else is to be said.
const EMPTY_HINT = 'The world is empty. Press its name at the top left, choose a molecule and “Add to world”.';
// Whether the world of the page has no atom in it: everything was taken out.
const worldIsEmpty = () => Boolean(state.md) && state.molecule.elements.length === 0;
// What is still ahead of a saved run that the world does again, in a sentence; '' if
// nothing is (run.js, takeReplay).
function replayNote() {
  const replay = state.md?.replay;
  if (!replay) return '';
  const parts = [];
  if (replay.ahead) parts.push(`${replay.ahead} ${replay.ahead === 1 ? 'action' : 'actions'} ahead`);
  if (replay.endsAt !== null) parts.push(`ends at ${timeText(replay.endsAt)}`);
  return `Saved run: ${parts.join(', ')}. What was done in it is done again at its time as the world goes on.`;
}

const sceneNote = () => {
  // What "Reset" said of what it left out holds until time goes.
  const md = state.md;
  if (md?.saidOfReset && md.steps === 0) return md.saidOfReset;
  if (replayNote()) return replayNote();
  if (worldIsEmpty()) return EMPTY_HINT;
  if (fragmentsNow().count < 2) return state.molecule.note || '';
  return SEVERAL_HINT;
};
const failure = (res) => (res.converged === false ? `The electronic problem did not converge: ${res.error}` : `Calculation error: ${res.error}`);

// ---- what a picture is asked to have beside the orbitals: what is shown of it now
// (engine/src/page-module.js, writtenForModule). Nothing is worked out that is not shown.
//   bondOrders    shown in the tree of the world while it is in sight, and of selected atoms
//   sharesOn      the diagram of levels is coloured by the shares of the levels on what is
//                 selected: its atoms, as two sets of places among the atoms of the molecule
//   levelInFull   the block under the diagram says what the level that is drawn is made of
// molecule, fragmentOf: the atoms the picture is of, and the fragment of each. level: the
// level that will be drawn: its place, or 'homo' or 'lumo' while its place is not known.
function pictureAlsoOf(molecule, fragmentOf, level = view.orbital) {
  const found = inScene(view.selection, idsOf(molecule), fragmentOf);
  let sharesOn = null;
  if (found.kind === 'atom' || found.kind === 'piece') {
    sharesOn = [found.places, []];
  }
  if (found.kind === 'pair') {
    sharesOn = [[found.places[0]], [found.places[1]]];
  }
  const showsBondOrders = layout.left.shows('world') || Boolean(view.selection?.atoms);
  const isALevel = typeof level === 'string' || level >= 0;
  return { bondOrders: showsBondOrders, sharesOn, levelInFull: isALevel ? level : null };
}

// The same for what is on the screen.
function pictureAlso() {
  return pictureAlsoOf(shownMolecule(), fragmentsShown().fragmentOf);
}

// Whether a picture has everything of what is asked of the pictures now. A picture says
// what it was asked to have (`asked`, workers/client.js).
function hasAllOf(result, also) {
  if (also.bondOrders && !result.bondOrders) return false;
  if (also.sharesOn) {
    const wasAsked = JSON.stringify(result.asked?.sharesOn ?? null);
    if (!result.sharesOn || wasAsked !== JSON.stringify(also.sharesOn)) return false;
  }
  if (also.levelInFull !== null && result.levelInFull?.level !== also.levelInFull) return false;
  return true;
}

// What was asked for last, as text, to tell a change by.
let alsoAsked = '';

// Called when what is shown may have changed (a tab, the selection, the level that is
// drawn). The frames of a run are asked for the new set from now on; and if what is on the
// screen lacks something that is shown now, its picture is computed again.
function askPicturesForWhatIsShown() {
  if (!shownMolecule()) return;
  const also = pictureAlso();
  const asText = JSON.stringify(also);
  if (asText === alsoAsked) return;
  alsoAsked = asText;
  const lacks = Boolean(shownResult()) && !hasAllOf(shownResult(), also);
  // The molecule in the editor is computed by the page itself.
  if (edited) {
    if (lacks) showEdited(edited.molecule, { follow: true });
    return;
  }
  const md = state.md;
  if (md) engine.md('set', { session: md.session, also, frame: lacks && !md.running && !past });
  if (!lacks) return;
  if (past) {
    lookAt(past.number, true);
  } else if (!md) {
    recomputeMoved(state.molecule.positions);
  }
}

// The molecules a world is begun with, as the library has them: [first, second], the second
// undefined for a world of one.
function moleculesToBeginWith() {
  if (state.offShelf) return [state.offShelf, undefined];
  return [library.find((m) => m.key === state.mol), library.find((m) => m.key === state.second)];
}

// builds the scene from the library and shows it: new molecule(s), view reset
async function recompute() {
  const [first, second] = moleculesToBeginWith();
  const scene = buildScene(first, second);
  // a new scene starts with its own number of unpaired electrons
  if (scene.key !== state.molecule?.key) state.unpaired = scene.unpaired;
  setStatus('Calculating…');
  // The level the scene will be drawn with, as the address asks: by its number, or the
  // lowest empty one, or the highest with electrons.
  const want = params.get('orb');
  const wantsNumber = Boolean(want) && !/^(homo|lumo)$/.test(want);
  const levelAsked = wantsNumber ? Math.max(0, +want) : (want === 'lumo' ? 'lumo' : 'homo');
  const also = pictureAlsoOf(scene, fragments(scene).fragmentOf, levelAsked);
  const res = await engine.compute({ numbers: scene.numbers, positions: scene.positions, charge: scene.charge, method: state.settings.method, etemp: state.settings.etemp, solvent: state.settings.solvent, unpaired: state.unpaired, also });
  if (!res) return; // superseded by a newer request
  if (!res.ok) { setStatus(failure(res), true); return; }
  fixSigns(res);
  state.result = res;
  state.molecule = scene;
  const reading = fragmentsNow();
  try {
    renderer.setScene(Float32Array.from(scene.positions), res, { fragments: marksOfTwo(reading) });
    refreshPotential(true);
    view.camera.distance = framing();
  } catch (e) {
    setStatus(e.message, true);
    return;
  }
  const { lumo } = frontier(res);
  const orbital = want === 'lumo' && lumo >= 0 ? lumo : wantsNumber ? Math.min(res.nmo - 1, Math.max(0, +want)) : firstShown(res);
  renderer.select(orbital); // the renderer has a new scene: it is told the orbital even if its number stays
  setView({ orbital });
  if (scene.key !== lastMolKey) {
    lastMolKey = scene.key;
    state.settings.wallRadius = null; // a wall set by hand was for the other scene
    setView({ selection: null }); // and what was selected was an atom of the other scene
  }
  showLegendOfTwo(reading);
  buildLabels();
  showLevels(true);
  buildInfo();
  setStatus(sceneNote());
  dirty = true;
  setCut({}); // the cut stays inside the disc of the new scene
  cutPanel.refresh();
  // The engine's world of the scene, standing at time zero (run.js). The molecules it
  // begins with are known by the names the library has for them.
  if (!state.md) {
    run.start();
    nameTheMoleculesOfTheScene();
    // (the top bar has what needs a world: "Save")
    showTopBar();
  }
  refreshMd();
  askPicturesForWhatIsShown();
  resolveReady();
}

// The key of a molecule of the library if it is one of the person's own, kept on the shelf;
// else null.
const shelfKeyOf = (entry) => (entry.custom ? entry.key : null);

// A world has begun from molecules of the library: their atoms are remembered under their
// names. The first molecule has the first atoms of the scene, the second the rest.
function nameTheMoleculesOfTheScene() {
  names.clear();
  const ids = idsOf(state.molecule);
  const [first, second] = moleculesToBeginWith();
  if (!first) return;
  names.register(first.name, ids.slice(0, first.elements.length), shelfKeyOf(first));
  if (second) names.register(second.name, ids.slice(first.elements.length));
}

// the same scene with the nuclei somewhere else (dynamics, or moved by hand): orbitals keep
// their identity and sign, the camera stays where it is
function showMoved(positions, res) {
  const before = state.result;
  state.result = res;
  state.molecule = { ...state.molecule, positions };
  // While the page looks back the world is kept, not drawn.
  if (past) {
    past.worldMoved = true;
    return;
  }
  // Nor is it drawn while the editor has the screen.
  if (edited) return;
  drawShown(before);
  if (fitWhenShown) {
    fitWhenShown = false;
    // as far as a scene of these nuclei is looked at from when it is loaded
    let farthest = 0;
    for (let place = 0; place < positions.length; place += 3) {
      farthest = Math.max(farthest, Math.hypot(positions[place], positions[place + 1], positions[place + 2]));
    }
    view.camera.distance = Math.max(view.camera.distance, 2.3 * (farthest + 2.6));
  }
  window.chemsim?.onShown?.(); // lets the checks look at every frame
}

// A level followed across a jump along the film counts as the same level when at least
// this much of the old one is in it.
const SAME_LEVEL_AT_LEAST = 0.5;

// Puts what is to be shown on the screen: the nuclei where they are, and the electrons
// computed there. before: the electrons that were on the screen until now. The level that
// is drawn is the one most like the level that was drawn of them, and the signs of the
// levels follow theirs (followOrbitals).
// isJump: the two are not neighbouring moments of the run but may be far apart on the
// film. A level can be followed across a jump only while the molecules have not turned or
// changed much in between; when the level found is not recognisably the old one, the level
// with the same number is drawn.
function drawShown(before, isJump = false) {
  const molecule = shownMolecule();
  const res = shownResult();
  const overlap = overlapMatrix(res.shells, molecule.positions);
  let orbital = followOrbitals(before, res, overlap, view.orbital);
  const comparable = before && before.nao === res.nao && before.nmo === res.nmo;
  if (isJump && comparable && shareOfLevel(before, view.orbital, res, orbital, overlap) < SAME_LEVEL_AT_LEAST) {
    orbital = view.orbital;
  }
  const md = state.md;
  const reading = fragmentsShown();
  showLegendOfTwo(reading);
  writeLabels();
  renderer.setScene(Float32Array.from(molecule.positions), res, {
    fragments: marksOfTwo(reading), planeRadius: md ? md.planeRadius : renderer.scene.planeRadius, extent: md?.extent,
  });
  renderer.select(orbital);
  setView({ orbital });
  refreshPotential();
  showLevels();
  buildInfo();
  dirty = true;
  // The level that is drawn may have another place now, and a piece other atoms.
  askPicturesForWhatIsShown();
}

// nuclei placed by hand while nothing is running
async function recomputeMoved(positions) {
  state.molecule = { ...state.molecule, positions };
  dirty = true;
  const m = state.molecule;
  const res = await engine.compute({ numbers: m.numbers, positions, charge: m.charge, method: state.settings.method, etemp: state.settings.etemp, solvent: state.settings.solvent, unpaired: state.unpaired, also: pictureAlso() });
  if (!res) return;
  if (!res.ok) { setStatus(failure(res), true); return; }
  if (statusEl.classList.contains('error')) setStatus(sceneNote());
  showMoved(positions, res);
}

// the summary over the panels (ui/info.js), for the world as it is now
// (a world, or a moment of it, with no atoms has "nothing" in it)
const compositionNow = () => pretty(composition(state.molecule, fragmentsNow())) || 'nothing';
const compositionShown = () => pretty(composition(shownMolecule(), fragmentsShown())) || 'nothing';
// Writes a text into an element only when it has changed: these are written with every frame.
function setText(element, text) {
  if (element.textContent !== text) {
    element.textContent = text;
  }
}

// ---- the journal (journal.js): what was done to the world, what the world did, the notes
const journal = createJournal();

// What the page calls the atoms an action names: an id, a list of ids, a selector of the
// engine, or a list of selectors. A piece is called by its short name (names.js); it is read
// in the scene as it is when it is asked about.
function nameInJournal(what) {
  const scene = state.molecule;
  const ids = scene ? idsOf(scene) : [];
  // the element of an atom, also of one that is not in the scene (any more, or yet)
  const elementOf = (id) => {
    const place = ids.indexOf(id);
    return place >= 0 ? scene.elements[place] : id.replace(/\d+$/, '');
  };
  if (typeof what === 'string') return what;
  const isListOfIds = Array.isArray(what) && what.every((one) => typeof one === 'string');
  if (isListOfIds) {
    if (what.length === 1) return what[0];
    if (what.length === 2) return `${what[0]} and ${what[1]}`;
    // the atoms of a whole piece are the piece
    const named = scene ? piecesNamed(scene, fragmentsNow()) : null;
    const asText = [...what].sort().join(' ');
    const piece = named ? named.pieces.findIndex((one) => [...one.atoms].sort().join(' ') === asText) : -1;
    if (piece >= 0) return named.names[piece].short;
    return pretty(formulaOf(what.map(elementOf)));
  }
  if (Array.isArray(what)) return what.map(nameInJournal).join(' and ');
  const wholePieceOf = what?.fragment_of;
  if (typeof wholePieceOf === 'string' && what.element === undefined && ids.includes(wholePieceOf)) {
    const reading = fragmentsNow();
    const piece = reading.fragmentOf[ids.indexOf(wholePieceOf)];
    return piecesNamed(scene, reading).names[piece].short;
  }
  if (what?.all !== undefined) return 'all atoms';
  return said(what);
}

// What the run's worker tells of the world since its last message goes into the journal:
// what was done (as it was asked for), and what the engine noticed.
function takeIntoJournal(done, events) {
  for (const one of done) {
    journal.addAction({
      time: inFemtoseconds(one.at.time),
      step: one.at.step,
      by: authorOf(one.by),
      action: one.do,
      repeats: whatItRepeats(one.do),
    }, (actions) => rowSaid(actions, nameInJournal));
  }
  for (const event of events) {
    const text = eventRowSaid(event);
    if (text === null) continue;
    journal.addEvent({ time: inFemtoseconds(event.at.time), step: event.at.step, text });
  }
}

// The marks of the film strip: what the journal has, less what the page did by itself.
// Made anew when the journal has changed.
let marksOnTheStrip = [];
let marksMadeAt = -1;
let marksMadeFrom = 0;

// from: the time the film begins at now, fs: what happened before it has left the strip.
function marksNow(from) {
  if (journal.changes() !== marksMadeAt || from !== marksMadeFrom) {
    marksMadeAt = journal.changes();
    marksMadeFrom = from;
    marksOnTheStrip = journal.entries().filter((entry) => {
      const isOfThePage = entry.kind === 'action' && entry.by === PAGE;
      return !isOfThePage && entry.time >= from;
    });
  }
  return marksOnTheStrip;
}

// The time the world of the film began at, fs: the start of the film until a long run
// outgrows it.
let worldBeganAt = 0;

// The moment that is looked at: { time (fs), step, isNow }.
function momentLookedAt() {
  const md = state.md;
  if (past) return { time: past.moment.time, step: past.moment.step, isNow: false };
  return { time: md ? md.time : 0, step: md ? md.steps : 0, isNow: true };
}

// The film strip: the length of the film, the moment that is looked at, what happened.
function showFilmStrip() {
  const last = film.last();
  if (!state.md || !last) {
    filmStrip.show(null);
    return;
  }
  filmStrip.show({
    from: film.moment(0).time,
    to: last.time,
    time: past ? past.moment.time : last.time,
    isNow: !past,
    // A film of one moment has nothing to look back at: time has not gone.
    started: film.count() > 1,
    marks: marksNow(film.moment(0).time),
  });
}

// The "Journal" tab, written only while it is in sight.
function showJournal() {
  if (!layout.left.shows('journal')) return;
  if (!state.md) {
    journalList.show(null);
    return;
  }
  // The world stands behind the editor, and so does its journal.
  if (edited) {
    journalList.show(null, 'The journal of the world is here again when the editor closes.');
    return;
  }
  journalList.show({
    entries: journal.entries(),
    changes: journal.changes(),
    rearranged: journal.rearranged(),
    lookedAt: momentLookedAt(),
    start: worldBeganAt,
    filmFrom: film.count() ? film.moment(0).time : 0,
    hasGone: state.md.steps > 0,
  });
}

// Whether the moment of a time, fs, has left the film: a long run keeps its last stretch.
function hasLeftTheFilm(time) {
  return film.count() > 0 && time < film.moment(0).time - 1e-6;
}

// Looks at the moment of the film nearest to a time, fs. A moment that has left the film
// cannot be looked at.
function lookAtTime(time) {
  if (hasLeftTheFilm(time)) return undefined;
  return lookAt(film.nearest(time));
}

// A mark of the strip that stands for several things: the journal opens where they are.
function openJournalAt(time) {
  layout.left.open('journal');
  showJournal();
  journalList.reveal(time);
  lookAtTime(time);
}

// What the top bar and the film strip say: the name of the experiment, what the scene
// consists of, the time. While the page looks back, they speak of the moment looked at,
// and a line over the scene says where the world stands.
function showTopBar() {
  const md = state.md;
  let time = md ? md.time : 0;
  // A world in which time has not gone yet is not started, whatever was put where in it.
  let when = md && md.steps > 0 ? 'now' : 'not started';
  if (past) {
    time = past.moment.time;
    when = `at ${timeText(time)}`;
    setText($('past-looked-at'), timeText(time));
    setText($('past-now'), `The world ${md.running ? 'is at' : 'stands at'} ${timeText(md.time)}.`);
  }
  if (edited) {
    setText($('scene-title'), 'Molecule editor');
    setText($('scene-state'), `outside time: ${compositionShown()}`);
  } else {
    setText($('scene-title'), state.saved?.name ?? 'Untitled experiment');
    setText($('scene-state'), `${when}: ${compositionShown()}`);
  }
  setText($('time-now'), timeText(time));
  // There is an earlier moment to go to.
  const canGoBack = film.count() > 1 && (!past || past.number > 0);
  $('film-start').disabled = !canGoBack;
  $('film-back').disabled = !canGoBack;
  $('save-open').disabled = !md;
  $('share-open').disabled = !md;
  showFilmStrip();
  showJournal();
  showNoteControls();
}

// The summary of what is on the screen, at the top of the "World" tab: written only while
// the tab is in sight. Of a past moment: what was measured at it.
function showInfo() {
  if (!layout.left.shows('world')) return;
  // Of the molecule in the editor: the method and its energy.
  if (edited) {
    info.show({ result: edited.result, md: null, formula: compositionShown(), unpaired: edited.unpaired, solvent: state.settings.solvent, method: state.settings.method });
    return;
  }
  const drawn = past?.drawn;
  if (drawn) {
    const moment = drawn.moment;
    const measured = { time: moment.time, temperature: moment.temperature, epot: moment.epot, ekin: moment.ekin, etot: moment.etot, running: false, rate: 0 };
    const solvent = moment.head.calculator.settings.solvent ?? null;
    info.show({ result: drawn.result, md: measured, formula: compositionShown(), unpaired: moment.head.unpaired, solvent, method: moment.head.calculator.name });
  } else {
    // Until time goes the summary is of the scene: the method and its energy.
    const hasGone = Boolean(state.md) && state.md.steps > 0;
    info.show({ result: state.result, md: hasGone ? state.md : null, formula: compositionNow(), unpaired: state.unpaired, solvent: state.settings.solvent, method: state.settings.method });
  }
}

const buildInfo = () => {
  showInfo();
  showTopBar();
  showSelection();
};

// ---- the diagram of levels (ui/levels.js) and the block of the level that is drawn
// (ui/level-drawn.js)

// How many of the atoms of a level the block is told of: the largest.
const ATOMS_OF_A_LEVEL_TOLD = 4;

// What the block says of the level that is drawn. told: the reading of the level that came
// with the picture, or null while there is none of this level. found: what is selected, as
// inScene answers.
function describeLevelDrawn(res, levelsShown, told, ids, found, pieceName) {
  const place = view.orbital;
  const level = levelsShown[place];
  const described = {
    name: nameOfLevel(place, atTheGap(levelsShown), level.spin),
    energy: level.energy,
    electrons: level.electrons,
    madeOf: null,
    selected: [],
  };
  if (!told) return described;

  // The share of an atom is the sum of the shares of its shells.
  const atoms = ids.map((name) => ({ name, share: 0, shells: [] }));
  res.shells.forEach((shell, index) => {
    const atom = atoms[shell.atom];
    const share = told.shareOfShell[index];
    atom.share += share;
    atom.shells.push({ name: `${told.principalOfShell[index]}${'spd'[shell.l]}`, share });
  });

  if (found.kind === 'atom') {
    described.selected = [atoms[found.places[0]]];
  }
  if (found.kind === 'pair') {
    described.selected = found.places.map((atom) => ({ name: atoms[atom].name, share: atoms[atom].share }));
  }
  if (found.kind === 'piece') {
    let share = 0;
    for (const atom of found.places) share += atoms[atom].share;
    described.selected = [{ name: pieceName, share }];
  }

  const largestFirst = [...atoms].sort((one, other) => other.share - one.share);
  described.madeOf = {
    character: told.character,
    pairs: told.pairs.map((pair) => ({ names: [ids[pair.first], ids[pair.second]], overlap: pair.overlap })),
    atoms: largestFirst.slice(0, ATOMS_OF_A_LEVEL_TOLD),
  };
  return described;
}

// Shows the levels of what is on the screen. isAnother: they are of another world than
// those shown before, and the diagram keeps nothing of its layout.
function showLevels(isAnother = false) {
  const res = shownResult();
  if (!res) {
    levels.clear();
    levelDrawn.show(null);
    return;
  }
  const molecule = shownMolecule();
  const ids = idsOf(molecule);
  const reading = fragmentsShown();
  const found = inScene(view.selection, ids, reading.fragmentOf);
  const also = pictureAlso();
  let pieceName = '';
  if (found.kind === 'piece') {
    pieceName = piecesNamed(molecule, reading).names[reading.fragmentOf[found.places[0]]].short;
  }

  const levelsShown = Array.from(res.eps, (energy, place) => ({
    energy: energy * HARTREE_EV,
    electrons: res.occ[place],
    holds: holdsOfLevel(res, place),
    spin: spinOfLevel(res, place),
  }));

  // The shares that came with the picture colour the diagram if they are of what is
  // selected now.
  let selected = null;
  const sharesAreOfIt = also.sharesOn && res.sharesOn && JSON.stringify(res.asked?.sharesOn ?? null) === JSON.stringify(also.sharesOn);
  if (sharesAreOfIt && found.kind === 'pair') {
    selected = {
      names: [ids[found.places[0]], ids[found.places[1]]],
      onFirst: res.sharesOn.first,
      onSecond: res.sharesOn.second,
      between: res.sharesOn.between,
    };
  } else if (sharesAreOfIt) {
    selected = {
      names: [found.kind === 'atom' ? ids[found.places[0]] : pieceName],
      onFirst: res.sharesOn.first,
    };
  }
  levels.show({ levels: levelsShown, drawn: view.orbital, selected, isAnother });

  const told = res.levelInFull?.level === view.orbital ? res.levelInFull : null;
  if (view.orbital >= 0 && view.orbital < levelsShown.length) {
    levelDrawn.show(describeLevelDrawn(res, levelsShown, told, ids, found, pieceName));
  } else {
    levelDrawn.show(null);
  }
}

// ---- what is selected (selection.js), and the tree of the world

// The rings drawn around the selected atoms: [{ place, role }] (ui/scene-marks.js). Worked
// out when the selection or the scene changes, drawn with every frame.
let ringsShown = [];
// The thin rings around the atoms of what the pointer is on in a list (pointAt).
let ringsPointed = [];
// The rows of the "Do…" list as they are now (showWhatCanBeDone), and what they were made for.
let rowsToDo = [];
let rowsMadeFor = '';
// The actions of the engine as the page has read them from its description (learnActions).
let actionsKnown = [];
// The slider of the arrangement that is held, or null (slide).
let sliding = null;
// The camera backs off to hold the whole scene when its next picture is shown: a molecule
// was added.
let fitWhenShown = false;

// When the bond between two atoms last formed and last broke, up to a time, by the events
// of the film: { formedAt, brokeAt }, each fs or null.
function historyOfBond(first, second, upTo) {
  let formedAt = null;
  let brokeAt = null;
  for (const event of film.events()) {
    const formed = event.type === 'bond-formed';
    if (!formed && event.type !== 'bond-broken') continue;
    const time = inFemtoseconds(event.at.time);
    if (time > upTo) break;
    if (!event.atoms.includes(first) || !event.atoms.includes(second)) continue;
    if (formed) formedAt = time;
    else brokeAt = time;
  }
  return { formedAt, brokeAt };
}

// What is on the screen, as the panels of the selection read it.
function sceneAsRead() {
  const molecule = shownMolecule();
  const res = shownResult();
  const atomCount = molecule.elements.length;
  const reading = fragmentsShown();
  return {
    molecule,
    ids: idsOf(molecule),
    reading,
    bonds: bondsShown(),
    chargeOf: (place) => (res?.charges ? res.charges[place] : null),
    orderOf: (first, second) => (res?.bondOrders ? res.bondOrders[first * atomCount + second] : null),
    // the names of the piece a place is in (names.js): the short one, and the full one
    pieceOf: (place) => piecesNamed(molecule, reading).names[reading.fragmentOf[place]].short,
    fullNameOf: (place) => piecesNamed(molecule, reading).names[reading.fragmentOf[place]].full,
  };
}

// What is selected, for the "Selected" block (ui/selected.js).
function describeSelected(scene, found) {
  const { molecule, ids, bonds } = scene;
  if (found.kind === 'none') return { kind: 'none' };
  if (found.kind === 'missing') return { kind: 'missing', names: found.missing };
  if (found.kind === 'piece') {
    let charge = 0;
    for (const place of found.places) {
      const ofAtom = scene.chargeOf(place);
      charge = ofAtom === null || charge === null ? null : charge + ofAtom;
    }
    return {
      kind: 'piece',
      name: scene.pieceOf(found.places[0]),
      fullName: scene.fullNameOf(found.places[0]),
      label: names.labelOf(found.places.map((place) => ids[place])),
      atomCount: found.places.length,
      charge,
      canRename: found.places.length > 1,
    };
  }
  if (found.kind === 'atom') {
    const place = found.places[0];
    const bondedTo = [];
    for (const [first, second] of bonds) {
      if (first !== place && second !== place) continue;
      const other = first === place ? second : first;
      bondedTo.push({ name: ids[other], order: scene.orderOf(place, other) });
    }
    return { kind: 'atom', name: ids[place], charge: scene.chargeOf(place), bondedTo };
  }
  const [first, second] = found.places;
  const p = molecule.positions;
  const distance = Math.hypot(p[3 * first] - p[3 * second], p[3 * first + 1] - p[3 * second + 1], p[3 * first + 2] - p[3 * second + 2]) * BOHR_ANGSTROM;
  const bonded = bonds.some((bond) => bond.includes(first) && bond.includes(second));
  const md = state.md;
  const lookedAt = past ? past.moment.time : (md ? md.time : 0);
  const history = historyOfBond(ids[first], ids[second], lookedAt);
  const sameFragment = scene.reading.fragmentOf[first] === scene.reading.fragmentOf[second];
  // Two atoms in two molecules: the molecules are arranged with the sliders, at now.
  const canArrange = !sameFragment && !past && Boolean(md);
  return {
    kind: 'pair',
    names: [ids[first], ids[second]],
    distance,
    arrange: canArrange ? { moved: scene.pieceOf(second) } : null,
    bond: {
      bonded,
      since: bonded ? history.formedAt : null,
      brokeAt: bonded ? null : history.brokeAt,
      order: scene.orderOf(first, second),
      started: Boolean(md && md.time > 0),
      pieces: sameFragment ? [scene.pieceOf(first)] : [scene.pieceOf(first), scene.pieceOf(second)],
    },
  };
}

// The tree of the world, for the "World" tab (ui/world.js).
function describeWorld(scene, found) {
  const { ids, reading, bonds } = scene;
  const pieces = [];
  for (let fragment = 0; fragment < reading.count; fragment += 1) {
    const atoms = [];
    ids.forEach((id, place) => {
      if (reading.fragmentOf[place] === fragment) atoms.push({ id, charge: scene.chargeOf(place) });
    });
    if (atoms.length) pieces.push({ name: scene.fullNameOf(ids.indexOf(atoms[0].id)), atoms });
  }
  return {
    pieces,
    bonds: bonds.map(([first, second]) => ({ ids: [ids[first], ids[second]], order: scene.orderOf(first, second) })),
    selected: {
      atoms: found.places.map((place) => ids[place]),
      pieceOf: view.selection?.pieceOf ?? null,
      isPair: found.kind === 'pair',
    },
  };
}

// Shows what is selected, wherever it is shown: the rings in the scene, the "Selected"
// block, the tree of the world if it is in sight. Called when the selection or what is on
// the screen changes.
function showSelection() {
  if (edited || !shownResult()) {
    ringsShown = [];
    selectedBlock.show({ kind: 'none' });
    // (the tree is of the world, which stands behind the editor)
    if (edited) worldTree.show(null, 'The atoms of the world are listed here again when the editor closes.');
    else worldTree.show(null);
    showWhatCanBeDone();
    return;
  }
  const scene = sceneAsRead();
  const found = inScene(view.selection, scene.ids, scene.reading.fragmentOf);
  ringsShown = found.places.map((place, index) => ({ place, role: found.kind === 'pair' && index === 1 ? 'second' : 'first' }));
  selectedBlock.show(describeSelected(scene, found));
  showWhatCanBeDone();
  // The tree is made only while it is in sight.
  if (layout.left.shows('world')) worldTree.show(describeWorld(scene, found));
  dirty = true;
}

// A click in the tree or in the scene: what it selects.
function selectAtom(id, withShift) {
  setView({ selection: afterClickOnAtom(view.selection, id, withShift) });
}
function selectPiece(id) {
  // a click on the piece that is selected takes the selection away
  const reading = fragmentsShown();
  const ids = idsOf(shownMolecule());
  const selectedNow = view.selection?.pieceOf;
  const isTheSame = selectedNow !== undefined && reading.fragmentOf[ids.indexOf(selectedNow)] === reading.fragmentOf[ids.indexOf(id)];
  setView({ selection: isTheSame ? null : { pieceOf: id } });
}
function selectPair(first, second) {
  const atoms = view.selection?.atoms ?? [];
  const isTheSame = atoms.length === 2 && atoms.includes(first) && atoms.includes(second);
  setView({ selection: isTheSame ? null : { atoms: [first, second] } });
}


// ---- looking back along the film

const NOW_ONLY = 'The world changes only at now: go back to now';

// A control that changes the world stands still while the page looks back, and says why.
function keepForNow(element, isKept) {
  element.disabled = isKept;
  if (isKept && element.dataset.ownTitle === undefined) {
    element.dataset.ownTitle = element.title;
    element.title = NOW_ONLY;
  }
  if (!isKept && element.dataset.ownTitle !== undefined) {
    element.title = element.dataset.ownTitle;
    delete element.dataset.ownTitle;
  }
}

// Everything that changes the world is switched off while the page looks back, and on
// again when it comes back to now.
function lockTheWorld(isLocked) {
  for (const id of ['md-reset', 'tool-carry', 'edit-open']) {
    keepForNow($(id), isLocked);
  }
  // Each holds the fields of its panel that change the world; a line under them says why
  // they stand still.
  $('run-settings-world').disabled = isLocked;
  $('scene-fields').disabled = isLocked;
  $('run-settings-kept').hidden = !isLocked;
  $('scene-kept').hidden = !isLocked;
  $('past-banner').hidden = !isLocked;
  // The line of the scene gives way to the line of the past, unless it tells of an error.
  $('stage').classList.toggle('looking-back', isLocked);
  // An action that was about to be done was about to be done at now.
  if (isLocked) actionCard.close();
  showWhatCanBeDone();
  // "Reset" is also off while there is no run (ui/dynamics.js).
  if (!isLocked) refreshMd();
}

// The atoms of a moment of the film as a scene of the page: those that are in the world at
// it, about their own middle. Answers { molecule, origin }: origin is that middle, bohr.
function sceneOfMoment(moment) {
  const head = moment.head;
  const numbers = [];
  const places = [];
  head.present.forEach((isPresent, atom) => {
    if (!isPresent) return;
    numbers.push(head.numbers[atom]);
    places.push(atom);
  });
  const origin = [0, 0, 0];
  for (const atom of places) {
    for (let axis = 0; axis < 3; axis += 1) {
      origin[axis] += moment.positions[3 * atom + axis] / places.length;
    }
  }
  const positions = new Float64Array(3 * places.length);
  places.forEach((atom, place) => {
    for (let axis = 0; axis < 3; axis += 1) {
      positions[3 * place + axis] = moment.positions[3 * atom + axis] - origin[axis];
    }
  });
  const valenceElectrons = numbers.reduce((sum, number) => sum + VALENCE[number], 0);
  const molecule = {
    ...state.molecule,
    ids: places.map((atom) => head.ids[atom]),
    elements: numbers.map((number) => SYMBOLS[number]),
    numbers,
    positions,
    charge: head.charge,
    electrons: valenceElectrons - head.charge,
    unpaired: head.unpaired,
  };
  return { molecule, origin };
}

// The page begins to look back. The person's own run stops, as it does while a molecule is
// held: one cannot watch two moments at once. A run an agent started goes on. The world
// as it is now is not drawn any more, so its frames come without their pictures.
function beginLookingBack() {
  const md = state.md;
  if (md.running && !md.byAgent) run.command('pause');
  past = { number: -1, moment: null, drawn: null, worldMoved: false };
  // The view is the person's from here on: a movement an agent has going ends, as it does
  // when the person turns the view.
  agent.personTook();
  engine.md('set', { session: md.session, pictures: false });
  lockTheWorld(true);
}

// Looks at the moment of the film with this number. The last moment is now.
// again: compute the moment that is looked at once more (something is shown of it now that
// its picture was not asked for). byThePlay: the film that is being played has come to it.
async function lookAt(number, again = false, byThePlay = false) {
  const last = film.count() - 1;
  if (!state.md || last < 1) return;
  if (number >= last) {
    backToNow();
    return;
  }
  const wanted = Math.max(0, number);
  if (past?.number === wanted && !again) return;
  if (!past) beginLookingBack();
  const moment = film.moment(wanted);
  // A film that is being played goes on from the moment the person has gone to.
  if (playing && !byThePlay) {
    playing.time = moment.time;
    playing.at = performance.now();
  }
  past.number = wanted;
  past.moment = moment;
  // The time moves at once; the picture follows when its electrons are computed.
  showTopBar();
  drawChart();

  const { molecule, origin } = sceneOfMoment(moment);
  // A moment at which the world had no atoms has no electrons to compute.
  if (!molecule.elements.length) {
    fixedStatusOfThePast();
    past.drawn = { moment, molecule, result: null, origin };
    drawNothing();
    return;
  }
  // The electrons of the moment, from the moment alone and with the calculator it had: the
  // same calculation as when it was now.
  const res = await engine.compute({
    numbers: molecule.numbers,
    positions: molecule.positions,
    charge: molecule.charge,
    unpaired: molecule.unpaired,
    calculator: moment.head.calculator,
    also: pictureAlsoOf(molecule, moment.fragmentOf),
  });
  // A newer moment was asked for meanwhile, or the page has come back to now.
  if (!res || past?.moment !== moment) return;
  if (!res.ok) {
    setStatus(failure(res), true);
    return;
  }
  fixedStatusOfThePast();
  const before = shownResult();
  past.drawn = { moment, molecule, result: res, origin };
  drawShown(before, true);
}

// What is on the screen has no atoms: the picture is empty, and so is everything that
// speaks of atoms and electrons.
function drawNothing() {
  showLegendOfTwo({ count: 0 });
  buildLabels();
  showLevels(true);
  buildInfo();
  dirty = true;
}

// An error of a moment that could not be computed goes away with the next that can.
function fixedStatusOfThePast() {
  if (statusEl.classList.contains('error')) setStatus(sceneNote());
}

// ---- playing the film
// While the page looks back, the start button plays the film on from the moment that is
// looked at, at the speed the world is played at ("max": every moment, as fast as its
// picture is computed). The play ends at now, where the world stands: the world itself is
// let go on by a press there.
// playing: the play that is going, or null: { time, at }: the time of the film it has
// come to, fs, and the time of the page's clock then, ms.
let playing = null;

function stopPlaying() {
  if (!playing) return;
  playing = null;
  refreshMd();
}

async function playTheFilm() {
  const play = { time: past.moment.time, at: performance.now() };
  playing = play;
  refreshMd();
  while (playing === play && past) {
    const speed = state.settings.speed;
    let number = past.number + 1;
    if (speed > 0) {
      const now = performance.now();
      play.time += (speed * (now - play.at)) / 1000;
      play.at = now;
      number = Math.max(past.number, film.nearest(play.time));
    }
    if (number >= film.count() - 1) {
      backToNow();
      break;
    }
    if (number !== past.number) await lookAt(number, false, true);
    // one moment for a frame of the screen at most
    await new Promise((resolve) => requestAnimationFrame(resolve));
  }
  if (playing === play) stopPlaying();
}

// The page stops looking back without drawing anything: another world is on its way.
function forgetThePast() {
  if (!past) return;
  stopPlaying();
  past = null;
  lockTheWorld(false);
  if (state.md) engine.md('set', { session: state.md.session, pictures: true, frame: true });
}

// Back to the world as it is now.
function backToNow() {
  if (!past) return;
  stopPlaying();
  const before = shownResult();
  const worldMoved = past.worldMoved;
  past = null;
  lockTheWorld(false);
  // The frames carry their pictures again. If the world has moved meanwhile, a frame of it
  // as it stands is asked for: what the page has of it is older.
  engine.md('set', { session: state.md.session, pictures: true, frame: worldMoved });
  if (state.result) {
    drawShown(before, true);
  } else {
    buildLabels();
    showLevels();
    buildInfo();
    dirty = true;
  }
  drawChart();
}

// One moment back or forth from the one that is looked at.
function lookBy(moments) {
  const lookedAt = past ? past.number : film.count() - 1;
  lookAt(lookedAt + moments);
}

// The film keeps the last stretch of a long run (film.js): its oldest moments have left
// it, and the moments that stay have numbers lower by so many. Whatever holds the number of
// a moment follows. A moment that is looked at stays on the screen when it has left the
// film; going on from it goes on from the start of what is left.
function renumberAfterTheFilmLost(gone) {
  const lowered = (number) => Math.max(0, number - gone);
  plotted.from = lowered(plotted.from);
  if (past) past.number = lowered(past.number);
  const before = noteOpen?.before;
  if (before && before.number !== null) before.number = lowered(before.number);
}

// The film as the run's worker writes it (workers/worker.js, "the film").
function takeFilm(message) {
  if (!state.md || message.session !== state.md.session) return;
  if (message.anew) {
    film.clear();
    plotted = { from: 0, atoms: null, head: null };
    // Of a world started again from zero the journal keeps what it has of time zero.
    if (message.again) backToZeroInTheJournal();
    else forgetTheJournal();
    forgetThePast();
    // (the notes of a saved run that waited for their moments were of the world before)
    notesAhead = [];
  }
  // (the last moment may be taken the place of: it is looked into again)
  const momentsBefore = film.count();
  const gone = film.add(message.frames);
  if (message.anew && film.count()) worldBeganAt = film.moment(0).time;
  if (gone) renumberAfterTheFilmLost(gone);
  findWhatToPlot(momentsBefore - 1 - gone);
  film.addEvents(message.events);
  takeIntoJournal(message.done, message.events);
  pinNotesTheWorldHasComeTo();
  // What was done while time stands comes without a frame: the strip and the journal show it.
  if (message.done.length) showTopBar();
  if (past) past.worldMoved = true;
  if (edited) edited.worldMoved = true;
}

// ---- notes: words pinned to a moment of the film, which remember what was on the screen
// A note is the page's own (it is no action on the world). It keeps the time of the moment
// that was looked at when it was written and how the page looked at it: what was selected,
// the level that was drawn, the layers, the camera. Opening it looks at that moment that
// way again, and a line over the scene offers the way back to how the page looked before.

// The fields of the view a note remembers, beside the camera (view.js).
const NOTE_REMEMBERS = ['selection', 'orbital', 'mode', 'body', 'names', 'charges', 'skeleton', 'wallRing', 'equiVolts', 'espRange'];

// How the page looks at the world now, as a note keeps it.
function viewRemembered() {
  const remembered = { cut: { ...view.cut }, camera: { ...shownCamera } };
  for (const field of NOTE_REMEMBERS) {
    remembered[field] = view[field];
  }
  return remembered;
}

// Looks at the world the way a note has kept.
function bringBackView(remembered) {
  // The view is turned for the person: an agent's hold of the camera ends, and the wobble
  // begins again from where the view is put.
  agent.personTook();
  stopSway();
  Object.assign(view.camera, remembered.camera);
  const patch = { cut: { ...remembered.cut } };
  for (const field of NOTE_REMEMBERS) {
    patch[field] = remembered[field];
  }
  // A level of other electrons than the note saw has no place here.
  const levelCount = shownResult()?.nmo ?? 0;
  if (patch.orbital >= levelCount) delete patch.orbital;
  setView(patch);
  dirty = true;
}

// The note that is open: { id, before }, or null. before: where the page looked and how,
// before the first note was opened: { number (of the moment, null: now), view }.
let noteOpen = null;

function showNoteOpen() {
  const note = noteOpen ? journal.note(noteOpen.id) : null;
  $('note-open-line').hidden = !note;
  $('stage').classList.toggle('showing-note', Boolean(note));
  if (!note) return;
  const whose = note.by === PERSON ? 'Your note' : 'Note of the agent';
  setText($('note-open-whose'), `${whose} at ${timeText(note.time)}`);
  setText($('note-open-text'), note.text);
}

// Lets go of the open note without changing what is on the screen.
function closeNote() {
  noteOpen = null;
  showNoteOpen();
}

// Pins a note to a moment: the one that is looked at, unless another is given ({ time,
// step }). Answers its id.
function addNote(text, by = PERSON, at = momentLookedAt()) {
  const note = journal.addNote({ time: at.time, step: at.step, by, text, view: viewRemembered() });
  showTopBar();
  return note.id;
}

function removeNote(id) {
  if (noteOpen?.id === id) closeNote();
  journal.removeNote(id);
  showTopBar();
}

// Looks at the moment of a note the way the note has kept.
async function openNote(id) {
  const note = journal.note(id);
  // (the screen of a moment that has left the film cannot be brought back)
  if (!note || hasLeftTheFilm(note.time)) return;
  const before = noteOpen ? noteOpen.before : { number: past ? past.number : null, view: viewRemembered() };
  noteOpen = { id, before, onItsWay: true };
  showNoteOpen();
  await lookAtTime(note.time);
  // Another note was opened meanwhile, or this one was let go of.
  if (noteOpen?.id !== id) return;
  noteOpen.onItsWay = false;
  bringBackView(note.view);
}

// Back to where the page looked before a note was opened, and how.
async function backFromNote() {
  if (!noteOpen) return;
  const before = noteOpen.before;
  closeNote();
  if (before.number === null) backToNow();
  else await lookAt(before.number);
  bringBackView(before.view);
}

// A note is open while the page looks at its moment: looking elsewhere lets go of it.
function letGoOfNoteElsewhere() {
  if (!noteOpen) return;
  const note = journal.note(noteOpen.id);
  const isAtItsMoment = note && Math.abs(momentLookedAt().time - note.time) < 1e-6;
  // (while the page is on its way to the moment of the note, it is not there yet)
  if (!isAtItsMoment && !noteOpen.onItsWay) closeNote();
}

// The button that writes a note, and the words of its panel: a note can be written of
// any moment of a world, also of a past one.
function showNoteControls() {
  const canWrite = Boolean(state.md) && !edit.active;
  $('note-write').disabled = !canWrite;
  if (layout.popovers.isOpen('note')) {
    setText($('note-at'), `Pinned to ${timeText(momentLookedAt().time)}. Keeps selection, level, layers and view.`);
  }
  letGoOfNoteElsewhere();
}

// The notes of a saved experiment that was opened, whose moments the world has not come
// to yet: each is pinned when the world gets to its time, as it was pinned in the run that
// was saved. As the journal has notes: { time, step, by, text, view }.
let notesAhead = [];

function pinNotesTheWorldHasComeTo() {
  if (!notesAhead.length) return;
  const last = film.last();
  if (!last) return;
  const hasCome = (note) => note.time <= last.time + 1e-6;
  const due = notesAhead.filter(hasCome);
  if (!due.length) return;
  notesAhead = notesAhead.filter((note) => !hasCome(note));
  for (const note of due) {
    journal.addNote(note);
  }
  showTopBar();
}

// The notes of the world as they are kept with a saved experiment: those that are pinned,
// and those of the saved run that still wait for their moments.
function notesWritten() {
  const pinned = journal.entries().filter((entry) => entry.kind === 'note');
  const written = pinned.map((note) => ({ time: note.time, step: note.step, by: note.by, text: note.text, view: note.view }));
  return [...written, ...notesAhead];
}

// The notes a saved experiment has, in the order of their times. What is no note is left out.
function notesRead(written) {
  if (!Array.isArray(written)) return [];
  const isNote = (one) => (
    Boolean(one) && typeof one.text === 'string' && Number.isFinite(one.time) && Number.isFinite(one.step)
    && Boolean(one.view) && typeof one.view === 'object' && Boolean(one.view.camera) && Boolean(one.view.cut)
  );
  const notes = written.filter(isNote).map((one) => ({
    time: one.time, step: one.step, by: one.by === AGENT ? AGENT : PERSON, text: one.text, view: one.view,
  }));
  return notes.sort((first, second) => first.time - second.time);
}

// Another world: its journal is another one, and the notes were of the world before.
function forgetTheJournal() {
  journal.clear();
  journalList.forget();
  closeNote();
}

// The world is back at time zero ("Reset"): the journal with it.
function backToZeroInTheJournal() {
  journal.backToZero();
  journalList.forget();
  closeNote();
}

// The charts of the records are drawn from the film: of the moments since the atoms of the
// world last changed (the energy of other atoms is another energy, and their vibrations
// other vibrations), with a line at the moment that is looked at.
//   from    the number of the first of those moments
//   atoms   the atoms the world has had since, as text, to tell a change by
//   head    the head of the last moment that was looked into
let plotted = { from: 0, atoms: null, head: null };

// Finds where the stretch to plot begins, among the moments from `number` on.
function findWhatToPlot(number) {
  for (let one = Math.max(0, number); one < film.count(); one += 1) {
    const head = film.moment(one).head;
    if (head === plotted.head) continue;
    const atoms = head.ids.filter((_, atom) => head.present[atom]).join(' ');
    if (atoms !== plotted.atoms) plotted = { from: one, atoms, head };
    plotted.head = head;
  }
}

function drawChart() {
  if (!state.md) return;
  const moments = { from: plotted.from, to: film.count(), at: film.moment };
  charts.draw(moments, past ? past.moment.time : null);
}
const selectOrbital = (m) => setView({ orbital: m });

// the camera distance that frames what is drawn
const framing = () => renderer.scene[{ esp: 'espDistance', equi: 'equiDistance' }[view.mode] ?? 'distance'];

// The charges the potential is drawn from, for what is in the scene now: worked out when the
// potential is on the screen, or (rescale) for a new scene, which also sets the scale of the
// colours. The scale then stays while the nuclei of the scene move.
function refreshPotential(rescale = false) {
  const drawsPotential = view.mode === 'esp' || view.mode === 'equi';
  if (!shownResult() || (!rescale && !drawsPotential)) return;
  const m = shownMolecule(), sites = chargeSites(m.numbers, m.positions, shownResult());
  if (rescale) setView({ espScale: potentialScale(m.numbers, m.positions, sites) });
  renderer.setPotential(sites);
  dirty = true;
}

// ---- the cut
const atomPosition = (k) => Array.from(state.molecule.positions.subarray(3 * k, 3 * k + 3));
const cutLimit = () => (renderer.scene ? renderer.scene.planeRadius - 0.5 : 5);

// the plane of the cut as seen from a camera: facing it, through the point it looks at,
// view.cut.depth towards it. The near side is taken away.
function cutPlane(camera) {
  const normal = cameraBasis(camera).fw.map((v) => -v), t = camera.target ?? [0, 0, 0];
  return { normal, d: P.dot(normal, t) + view.cut.depth, field: view.cut.field };
}

// the cut stays inside the disc it is drawn on
function setCut(patch) {
  const c = { ...view.cut, ...patch }, limit = cutLimit(), was = view.cut;
  c.depth = Math.max(-limit, Math.min(limit, c.depth));
  if (c.on !== was.on || c.depth !== was.depth || c.field !== was.field) setView({ cut: c });
}

// A charge as it is written at an atom and in the panels: with its sign.
function chargeText(charge) {
  const written = fmt(charge, 2);
  return charge > 0 ? `+${written}` : written;
}

// What is written at each atom of what is on the screen: its name, its charge, both, or
// nothing, by the layers "Atom names" and "Atom charges".
function writeLabels() {
  const ids = idsOf(shownMolecule());
  const charges = view.charges ? shownResult()?.charges : null;
  labels.hidden = !view.names && !view.charges;
  while (labels.children.length > ids.length) {
    labels.lastChild.remove();
  }
  while (labels.children.length < ids.length) {
    labels.append(document.createElement('span'));
  }
  ids.forEach((id, place) => {
    const parts = [];
    if (view.names) parts.push(id);
    if (charges) parts.push(chargeText(charges[place]));
    setText(labels.children[place], parts.join(' '));
  });
}

// (the labels of a scene whose atoms have changed)
const buildLabels = () => writeLabels();

// Puts what is drawn at the atoms where they are on the screen: the labels, the rings of
// what is selected, the lines of the skeleton.
function placeLabels(camera) {
  const w = canvas.clientWidth, h = canvas.clientHeight, p = shownMolecule().positions;
  const ox = canvas.offsetLeft, oy = canvas.offsetTop;
  const points = [];
  for (let k = 0; 3 * k < p.length; k++) {
    const [x, y] = project(p.subarray(3 * k, 3 * k + 3), camera, w, h);
    points.push([ox + x, oy + y]);
  }
  for (let k = 0; k < labels.children.length && k < points.length; k++) {
    labels.children[k].style.transform = `translate(${(points[k][0] + 7).toFixed(1)}px,${(points[k][1] - 19).toFixed(1)}px)`;
  }
  // The editor draws its own skeleton, and nothing is selected in it.
  if (edit.active) {
    sceneMarks.draw({ at: (place) => points[place], rings: [], bonds: null });
    return;
  }
  sceneMarks.draw({
    at: (place) => points[place],
    rings: [...ringsShown, ...ringsPointed],
    bonds: view.skeleton ? bondsShown() : null,
    gap: gapOfTheCarried(),
  });
}

function resize() {
  const w = Math.max(1, Math.round(canvas.clientWidth * scale)), h = Math.max(1, Math.round(canvas.clientHeight * scale));
  if (canvas.width !== w || canvas.height !== h) { canvas.width = w; canvas.height = h; dirty = true; }
}

// ---- the wobble: the picture sways slowly about the upright axis of the view, so that its
// depth is seen. The sway is counted from the moment it began, so it begins from where the
// view stands. Nothing jumps when it is interrupted:
//  - while the pointer is held in the picture, the sway stands still where it is, and goes
//    on from there when the pointer is let go. A click changes nothing in the view.
//  - when the view itself is turned by hand, when the editor opens, when the wobble is
//    switched off, the sway ends and the view stays where the sway has brought it.
const SWAY_WIDEST = 0.22; // radians to either side
const SWAY_PER_MILLISECOND = 0.0008; // radians of the phase of the sway
// beganAt: the time of the page's clock at which the sway began, null while there is none;
// angle: how far it has turned the picture in the last frame, radians; heldSince: the time
// since which it stands still under a held pointer, null while it goes.
const sway = { beganAt: null, angle: 0, heldSince: null };

// The picture is redrawn frame after frame while the sway goes.
const swayAllowed = () => view.wobble && !hands.drag && !edit.active;

// The pointer is held in the picture: the sway stands still.
function holdSway() {
  if (sway.beganAt !== null && sway.heldSince === null) {
    sway.heldSince = performance.now();
  }
}

// The pointer is let go: the sway goes on from where it stood.
function letSwayGo() {
  if (sway.heldSince === null) return;
  sway.beganAt += performance.now() - sway.heldSince;
  sway.heldSince = null;
}

// Ends the sway, leaving the view as the last frame showed it.
function stopSway() {
  if (sway.beganAt === null) return;
  Object.assign(view.camera, turnCamera(view.camera, sway.angle, 0));
  sway.beganAt = null;
  sway.angle = 0;
  sway.heldSince = null;
}

// How far the sway turns the picture at this time of the page's clock, radians.
function swayAt(time) {
  if (!view.wobble || edit.active) {
    stopSway();
    return 0;
  }
  if (sway.heldSince !== null) return sway.angle;
  if (sway.beganAt === null) {
    // It does not begin under a pointer that is turning the view.
    if (hands.drag) return 0;
    sway.beganAt = time;
  }
  sway.angle = SWAY_WIDEST * Math.sin((time - sway.beganAt) * SWAY_PER_MILLISECOND);
  return sway.angle;
}

// swayAngle: how far the wobble turns the picture in this frame, radians (swayAt); 0 draws the
// view as it stands. exact: the orbital evaluated at every ray step rather than read from its
// grid (see fog.js)
function render(swayAngle, exact = false) {
  const camera = swayAngle ? turnCamera(view.camera, swayAngle, 0) : { ...view.camera };
  renderer.setPlane(view.cut.on && !edit.active ? cutPlane(camera) : null);
  // Without a picture of the electrons ("None") the renderer leaves the cloud of the level out.
  const picture = view.mode === 'none' ? 'orbital' : view.mode;
  const espScale = view.mode === 'equi' ? view.equiVolts / HARTREE_EV : espFull(view);
  if (shownResult() && !(edit.active && !edit.cloud)) renderer.draw(camera, { body: view.body, exact, view: picture, espScale, cloud: view.mode !== 'none' }); else renderer.clear();
  placeLabels(camera);
  shownCamera = camera;
  if (edit.active) edit.draw(camera);
  // the wall: a sphere, which is (nearly) a circle on the screen. Shown while its layer is on
  // and time goes or has gone, so that it has acted, or its setting is in sight. It stands
  // where it is in the world; with no world, about the centre of the scene.
  {
    const md = state.md;
    const timeHasGone = Boolean(md) && (md.running || md.steps > 0);
    const ringInSight = view.wallRing && (timeHasGone || layout.popovers.isOpen('run-settings'));
    const R = state.settings.wall && state.result && !edit.active && ringInSight ? (md ? md.wallRadius : run.wallFor(state.molecule.positions)) : 0;
    // Of a past moment the picture stands about the middle of its own atoms.
    const at = past?.drawn ? md.wallCenter.map((v, k) => v - past.drawn.origin[k]) : run.wallInView();
    const ro = cameraBasis(camera).ro;
    const D = Math.hypot(at[0] - ro[0], at[1] - ro[1], at[2] - ro[2]), w = canvas.clientWidth, h = canvas.clientHeight, c = $('wall-ring').firstElementChild;
    const [x, y] = project(at, camera, w, h);
    c.setAttribute('r', R && D > 1.02 * R ? 2.3 * h / 2 * R / Math.sqrt(D * D - R * R) : 0);
    c.setAttribute('cx', canvas.offsetLeft + x);
    c.setAttribute('cy', canvas.offsetTop + y);
  }
}

function frame(ts) {
  resize();
  // The view of the past is the person's own: an agent's camera follows the world as it is now.
  if (!past && agent.cameraTick(ts)) dirty = true;
  const wob = swayAllowed();
  // frames that follow one another: the wobble, the view being turned by hand, the editor at work
  const live = wob || (dirty && (hands.drag || edit.active));
  // (a world with nothing in it is drawn too: as nothing)
  if ((state.result || edit.active || worldIsEmpty()) && (dirty || wob)) {
    // if continuous rendering is too slow (under some 28 frames a second), lower the resolution
    if (live && last) { slow = ts - last > 36 ? slow + 1 : 0; if (slow > 6 && scale > 0.55) { scale *= 0.8; slow = 0; resize(); } }
    last = live ? ts : 0;
    render(swayAt(ts));
    dirty = false;
    overlay = false;
    drawnAt = ts;
    refined = !renderer.orbGrid || view.mode !== 'orbital'; // without the grid the frame is exact already; the potential has no exact frame
  } else if (!refined && !hands.drag && !(state.md?.running && !past) && ts - drawnAt > STILL_MS) {
    // (a past moment stands still also while the world goes on)
    // nothing has changed for a while: the same frame once more, exactly
    last = 0;
    render(swayAt(ts), true);
    refined = true;
    overlay = false;
  } else {
    last = 0;
    // what is drawn over the picture alone (the editor's skeleton when the cursor moved over
    // an atom, the rings of what the pointer is on in a list): the cloud is not redrawn for that
    if (overlay && edit.active) edit.draw(shownCamera);
    else if (overlay && shownResult()) placeLabels(shownCamera);
    overlay = false;
  }
  requestAnimationFrame(frame);
}

// ---- what follows a change of the view
onView(['orbital'], () => {
  renderer.select(view.orbital);
  showLevels();
  askPicturesForWhatIsShown();
});
onView(['mode'], () => refreshPotential());
onView(['names', 'charges'], () => writeLabels());
onView(['selection'], () => {
  showSelection();
  showLevels();
  askPicturesForWhatIsShown();
});
onView(null, () => { dirty = true; });

// ---- controls
// The list of molecules only chooses one: "New world" and "Add to world" bring it in
// (newWorld and addToWorld, below).
$('world-new').addEventListener('click', () => {
  layout.popovers.close();
  newWorld($('mol').value);
});
$('world-add').addEventListener('click', () => {
  layout.popovers.close();
  addToWorld($('mol').value);
});
$('about-open').addEventListener('click', () => $('about').showModal());

// ---- the run (run.js)
const run = createRun({
  state, view, engine, setStatus, sceneNote, pretty,
  seed: params.has('seed') ? +params.get('seed') : undefined,
  planeRadius: () => renderer.scene.planeRadius,
  holding: () => hands.drag?.mode === 'move' || hands.drag?.mode === 'turn' || sliding !== null,
  redraw: () => { dirty = true; },
  runChanged: () => refreshMd(),
  chart: () => drawChart(),
  showFrame: (positions, result) => showMoved(positions, result),
  select: (m) => selectOrbital(m),
  info: () => buildInfo(),
  changeMethod: (name) => changeMethod(name),
  fragments: () => fragmentsNow(),
  atomsChanged(isAnotherWorld = false) {
    agent.atomsRenumbered();
    hands.drop();
    sliding = null;
    // what the pictures were asked to have named the atoms there were
    alsoAsked = '';
    // What a scenario did to its world at the start was listed before the atoms of that
    // world were here: its rows name them now.
    if (isAnotherWorld) journal.sayAgain(0, (actions) => rowSaid(actions, nameInJournal));
    // (while the editor has the screen, nothing of the world is written on it)
    if (edited) return;
    // the line of the scene speaks of what is in it now
    if (!statusEl.classList.contains('error')) setStatus(sceneNote());
    // no picture comes of a world with nothing in it: what was drawn of the atoms goes now
    if (worldIsEmpty()) drawNothing();
    buildLabels();
    showLegendOfTwo(fragmentsNow());
  },
  // How much of a saved run is still ahead has changed. ended: the world has come to the
  // end of it.
  replayChanged(ended) {
    if (edited) return;
    if (ended) setStatus('The saved run ends here. “Start” lets the world go on from it.');
    else if (!statusEl.classList.contains('error')) setStatus(sceneNote());
  },
  runStopped() {
    // The world that begins is no saved experiment, and no link said how to look at it.
    state.saved = null;
    viewOfLink = null;
    notesAhead = [];
    showExperimentTab();
    // The film was of the run that is over, and so was the journal.
    film.clear();
    plotted = { from: 0, atoms: null, head: null };
    forgetTheJournal();
    forgetThePast();
    agent.wake(null);
    agent.releaseCamera(true);
  },
  recompute: () => recompute(),
  startAgain: () => startAgain(),
  recomputeAt: (positions) => recomputeMoved(positions),
  pictureAlso: () => pictureAlso(),
});
engine.onFrame = (frame) => {
  run.onFrame(frame);
  if (frame.another) anotherWorldCame();
  lookAsTheLinkDid();
};
engine.onFilm = (message) => takeFilm(message);
// the panel of the dynamics (ui/dynamics.js) shows the run and its settings as they are now;
// the legends of the potential say so when the scene is in a solvent
// What the start button says of itself at now, kept while it speaks of the film.
const TITLE_OF_START = $('md-run').title;
const refreshMd = () => {
  dynamics.refresh();
  // The charts say what the settings of the run mean for them: drawn again with these.
  if (!state.md) charts.clear();
  drawChart();
  if (past) $('md-reset').disabled = true; // the world changes only at now
  // While the page looks back the start button is the film's: it plays it and stops it.
  const start = $('md-run');
  if (past) {
    start.setAttribute('aria-pressed', String(Boolean(playing)));
    start.setAttribute('aria-label', playing ? 'Stop the film' : 'Play the film');
    start.title = 'Play the film on from this moment, up to now';
  } else {
    start.title = TITLE_OF_START;
  }
  const inSolvent = state.settings.solvent !== null;
  $('legend-esp-solvent').hidden = !inSolvent;
  $('legend-equi-solvent').hidden = !inSolvent;
};

// ---- the frame (ui/frame.js, ui/film.js) and the panels (ui/)
// A panel of the top bar has opened or closed: the circle of the wall is drawn while the
// settings of the run are in sight.
const layout = createFrame({
  popoverChanged: () => { dirty = true; },
  // The tree of the world is made when it comes into sight, and its numbers are asked for.
  leftChanged: () => {
    showInfo();
    showSelection();
    showJournal();
    askPicturesForWhatIsShown();
  },
});
// The records under the scene: the frame of the charts, and the charts in it. They are
// drawn again when one comes into sight or their sizes change.
const records = createRecords({ scene: $('view'), changed: () => drawChart() });
const charts = createCharts({ records, state });
layout.popovers.add('scene', $('scene-open'), $('scene-popover'));
layout.popovers.add('layers', $('layers-open'), $('layers-popover'));
layout.popovers.add('run-settings', $('run-settings-open'), $('run-settings'), [$('chip-temperature'), $('chip-speed')]);
layout.popovers.add('agent', $('agent-open'), $('agent-popover'));
const filmStrip = createFilmStrip($('film'), {
  seek: (time) => lookAtTime(time),
  openNote: (id) => openNote(id),
  openJournal: (time) => openJournalAt(time),
  back: () => lookBy(-1),
  forward: () => lookBy(1),
  toStart: () => lookAt(0),
  toNow: () => backToNow(),
});
$('film-start').addEventListener('click', () => lookAt(0));
$('film-back').addEventListener('click', () => lookBy(-1));
$('past-back').addEventListener('click', () => backToNow());
layout.popovers.add('note', $('note-write'), $('note-popover'));
$('note-write').addEventListener('click', () => {
  if (!layout.popovers.isOpen('note')) return;
  showNoteControls();
  $('note-text').focus();
});
// Pins what is written in the panel, if anything is.
function pinWrittenNote() {
  const text = $('note-text').value.trim();
  if (!text) return;
  addNote(text);
  $('note-text').value = '';
  layout.popovers.close();
}
$('note-pin').addEventListener('click', () => pinWrittenNote());
$('note-text').addEventListener('keydown', (event) => {
  // Enter pins the note; with Shift it is a new line.
  if (event.key !== 'Enter' || event.shiftKey) return;
  event.preventDefault();
  pinWrittenNote();
});
$('note-back').addEventListener('click', () => backFromNote());
$('note-keep').addEventListener('click', () => closeNote());
const journalList = createJournalList($('tab-journal'), {
  seek: (time) => lookAtTime(time),
  openNote: (id) => openNote(id),
  removeNote: (id) => removeNote(id),
});
const experimentTab = createExperimentTab($('tab-experiment'));
const savedList = createSavedList({
  open(id) {
    layout.popovers.close();
    openSaved(id);
  },
  file: (id) => fileOfSaved(id),
  remove: (id) => removeSaved(id),
  taken: (text, fileName) => importSaved(text, fileName),
});
showSaved();
layout.popovers.add('save', $('save-open'), $('save-popover'));
$('save-open').addEventListener('click', () => {
  if (!layout.popovers.isOpen('save')) return;
  showSaveControls();
  $('save-name').select();
});
const sharePanel = createSharePanel({ link: (kind) => linkToShare(kind) });
layout.popovers.add('share', $('share-open'), $('share-popover'));
$('share-open').addEventListener('click', () => {
  if (layout.popovers.isOpen('share')) sharePanel.show();
});
$('save-keep').addEventListener('click', () => saveWritten(false));
$('save-as-new').addEventListener('click', () => saveWritten(true));
$('save-name').addEventListener('keydown', (event) => {
  if (event.key !== 'Enter') return;
  event.preventDefault();
  saveWritten(false);
});
const selectedBlock = createSelected($('selected'), {
  clear: () => setView({ selection: null }),
  slide: (which, value, from) => slide(which, value, from),
  letGo: () => letGoOfSlider(),
  rename: (label) => renameSelected(label),
  point: (isOn) => pointAt(isOn ? atomsSelected() : null),
});
const doList = createDoList(selectedBlock.doButton, selectedBlock.doMenu, {
  choose: (index) => chooseToDo(index),
  point: (atoms) => pointAt(atoms),
});
const actionCard = createActionCard($('action-card'));
const worldTree = createWorldTree($('world-tree'), { atom: selectAtom, piece: selectPiece, pair: selectPair, point: (atoms) => pointAt(atoms) });
const sceneMarks = createSceneMarks($('marks'));
createTools($('tools'), { view, set: setView, onView });
const info = createInfo($('info'));
const levels = createLevels($('levels'), { select: selectOrbital });
const levelDrawn = createLevelDrawn($('level-drawn'));
createLayers({ view, set: setView, onView });
const cutPanel = createCutPanel({ view, onView, setCut, limit: cutLimit });
// While the page looks back, the buttons of time mean the film: "one step forward" looks at
// the next moment, and the start button plays the film on from the moment that is looked
// at, or stops it. Time itself is let go at now, where alone the world changes.
const timeControls = {
  ...run.controls,
  step() {
    if (past) lookBy(1);
    else run.controls.step();
  },
  toggle() {
    if (!past) {
      run.controls.toggle();
    } else if (playing) {
      stopPlaying();
    } else {
      playTheFilm();
    }
  },
};
const dynamics = createDynamicsPanel({ state, run: timeControls });

// ---- the molecule editor (editmode.js): what it needs from the page
// While the editor is open its molecule has the screen (`edited`, above) and the world
// stays behind it as it is: time stands, and no pictures of it are computed. The editor
// leaves by one of its ways out, and each gives the screen back to a world: the one that
// was there, or a new one.

// Every time the molecule in the editor is put on the screen: an answer of a calculation
// that was ordered before the last time is dropped.
let shows = 0;
// The electrons that were on show when a relaxation began to move the molecule
// (showSkeleton). The orbital on show is found again among the ones computed where the
// relaxation ends.
let electronsBeforeTheSkeleton = null;
// How the page looked at the world when the editor opened: { selection, orbital, camera }.
let viewOfTheWorld = null;

// What stands still while the editor is open and is not out of sight then.
const EDIT_LOCKS = '#scene-open, #cut-panel';

// The unpaired electrons a molecule in the editor is computed with: those it had, while
// that many fit the number of its electrons; else one if the number is odd.
function unpairedFor(scene, had) {
  const fits = (had - scene.electrons) % 2 === 0 && had <= scene.electrons;
  return fits ? had : scene.electrons % 2;
}

// Puts another molecule under the editor's hands, or the same one changed.
function putEdited(scene) {
  edited.molecule = scene;
  edited.reading = fragments(scene);
  edited.unpaired = unpairedFor(scene, edited.unpaired);
}

// The editor has opened on a molecule: it has the screen from now on.
function openTheEditor(scene, unpaired) {
  stopSway();
  const md = state.md;
  if (md?.running) run.command('pause');
  actionCard.close();
  layout.popovers.close();
  // The view is the person's from here on: a movement an agent has going ends.
  agent.personTook();
  viewOfTheWorld = { selection: view.selection, orbital: view.orbital, camera: { ...view.camera } };
  edited = { molecule: null, result: null, unpaired, reading: null, isFramed: false, worldMoved: false };
  putEdited(scene);
  // What is selected is selected in the world.
  setView({ selection: null });
  // The world is not drawn meanwhile: its frames come without their pictures.
  if (md) engine.md('set', { session: md.session, pictures: false });
  input.use(edit.pointer);
  for (const element of document.querySelectorAll(EDIT_LOCKS)) element.inert = true;
  for (const element of document.querySelectorAll('.two-only')) element.hidden = true;
  document.body.classList.add('editing');
  buildLabels();
  showLevels(true);
  buildInfo();
  dirty = true;
}

// The molecule under the editor's hands, with the cloud the engine gives for it. The camera
// stays where it is and only backs off when the molecule outgrows the view. A structure the
// engine cannot solve is shown without a cloud: the skeleton alone. Resolves with true when
// the cloud is up to date.
// follow: the molecule has the atoms it had, somewhere else: its levels are followed.
async function showEdited(scene, { follow } = {}) {
  shows += 1;
  const order = shows;
  putEdited(scene);
  buildLabels();
  dirty = true;
  // The level that will be drawn: the one that is, if it can be followed; else the highest
  // with electrons, which a molecule is first drawn with.
  const level = follow ? view.orbital : 'homo';
  const res = await engine.compute({
    numbers: scene.numbers,
    positions: scene.positions,
    charge: scene.charge,
    method: state.settings.method,
    etemp: state.settings.etemp,
    solvent: state.settings.solvent,
    unpaired: edited.unpaired,
    also: pictureAlsoOf(scene, edited.reading.fragmentOf, level),
  });
  // A newer state of the molecule is on its way, or the editor has closed.
  if (!res || order !== shows || !edited) return false;
  if (!res.ok) {
    edited.result = null;
    showLevels();
    buildInfo();
    setStatus(`${failure(res)}. The cloud is hidden until the structure can be calculated; the structure itself can still be edited.`, true);
    dirty = true;
    return false;
  }
  const before = edited.result ?? electronsBeforeTheSkeleton;
  electronsBeforeTheSkeleton = null;
  const isTheSameMolecule = Boolean(follow) && Boolean(before) && before.nao === res.nao && before.nmo === res.nmo;
  let orbital;
  if (isTheSameMolecule) {
    orbital = followOrbitals(before, res, overlapMatrix(res.shells, scene.positions), view.orbital);
  } else {
    fixSigns(res);
    orbital = firstShown(res);
  }
  edited.result = res;
  try {
    renderer.setScene(Float32Array.from(scene.positions), res);
    // a molecule being built gets its scale anew whenever its atoms change, not while they only move
    refreshPotential(!isTheSameMolecule);
    // The view comes as near as the molecule is looked at when the editor opens, and after
    // that only backs off.
    if (!edited.isFramed || framing() > view.camera.distance) view.camera.distance = framing();
    edited.isFramed = true;
  } catch (error) {
    setStatus(error.message, true);
    return false;
  }
  renderer.select(orbital);
  setView({ orbital });
  showLevels(!isTheSameMolecule);
  buildInfo();
  dirty = true;
  return true;
}

// The molecule under the editor's hands while a relaxation moves it: the skeleton alone.
// The geometries on the way to the minimum are steps of a search, not states the molecule
// goes through, and their electrons are not computed. The cloud, the levels and the numbers
// come back with the next showEdited.
function showSkeleton(scene) {
  // A calculation still on its way is of an older geometry: its answer is dropped.
  shows += 1;
  if (edited.result) {
    electronsBeforeTheSkeleton = edited.result;
  }
  putEdited(scene);
  edited.result = null;
  buildLabels();
  showLevels();
  buildInfo();
  dirty = true;
}

// The editor has closed: nothing of its molecule stays on the page.
function giveTheScreenBack() {
  edited = null;
  // (a calculation of the molecule that is still on its way is dropped)
  shows += 1;
  electronsBeforeTheSkeleton = null;
  document.body.classList.remove('editing');
  input.use(hands);
  for (const element of document.querySelectorAll(EDIT_LOCKS)) element.inert = false;
}

// The world is on the screen again, as it stands and as it was looked at when the editor
// opened.
async function backToTheWorld() {
  const worldMoved = edited.worldMoved;
  const looked = viewOfTheWorld;
  giveTheScreenBack();
  const md = state.md;
  // A scene that could not be computed has no world: it is begun again.
  if (!md) {
    await recompute();
    return;
  }
  Object.assign(view.camera, looked.camera);
  setStatus(sceneNote());
  if (state.result) {
    const reading = fragmentsNow();
    renderer.setScene(Float32Array.from(state.molecule.positions), state.result, {
      fragments: marksOfTwo(reading), planeRadius: md.planeRadius, extent: md.extent,
    });
    renderer.select(looked.orbital);
    setView({ selection: looked.selection, orbital: looked.orbital });
    showLegendOfTwo(reading);
    refreshPotential(true);
    writeLabels();
    showLevels(true);
    buildInfo();
    dirty = true;
  } else {
    // (a world with nothing in it, or one whose atoms have changed meanwhile)
    setView({ selection: looked.selection });
    drawNothing();
  }
  // The frames carry their pictures again. If the world has moved meanwhile, a frame of it
  // as it stands is asked for: what the page has of it is older.
  engine.md('set', { session: md.session, pictures: true, frame: worldMoved });
  askPicturesForWhatIsShown();
  refreshMd();
}

// A molecule of the library as the editor takes molecules: with bonds, read from where
// its atoms are.
function forTheEditor(entry) {
  return withBonds(entry.elements, Array.from(entry.bohr), entry.charge || 0);
}

// The list is about to lose the molecule of a key, or to have another in its place. A world
// that was begun with it is remembered with the molecule as it was, so that it can be begun
// again.
function keepWhatTheWorldBeganWith(key) {
  if (state.offShelf || state.mol !== key) return;
  state.offShelf = library.find((one) => one.key === key) ?? null;
}

// The list of molecules follows the shelf (shelf.js): a molecule was kept there.
function putOnShelf(entry) {
  const molecule = withBohr(entry);
  keepWhatTheWorldBeganWith(molecule.key);
  const place = library.findIndex((one) => one.key === molecule.key);
  if (place >= 0) library[place] = molecule;
  else library.push(molecule);
  listMolecule(molecule);
  // The list has it chosen: "New world" and "Add to world" are at hand for it.
  $('mol').value = molecule.key;
}

// A molecule was taken off the shelf.
function takenOffShelf(key) {
  keepWhatTheWorldBeganWith(key);
  library = library.filter((one) => one.key !== key);
  const option = [...$('mol').options].find((one) => one.value === key);
  const group = option?.parentElement;
  option?.remove();
  if (group?.tagName === 'OPTGROUP' && !group.children.length) group.remove();
  if (state.mol === key) state.mol = library[0].key;
}

const edit = createEditMode({
  canvas, engine, setStatus, turnView,
  settings: () => ({ method: state.settings.method, etemp: state.settings.etemp, solvent: state.settings.solvent }),
  camera: () => shownCamera,
  unproject: (x, y, depth) => unproject(canvas, shownCamera, x, y, depth),
  // everything, or (cloud: false) only the skeleton over a cloud that has not changed
  redraw({ cloud = true } = {}) {
    if (cloud) dirty = true;
    else overlay = true;
  },
  opened: openTheEditor,
  show: showEdited,
  showSkeleton,
  electrons: () => edited.result,
  unpaired: () => edited.unpaired,
  formula: (scene) => pretty(composition(scene)),
  pieces(scene) {
    const reading = fragments(scene);
    return { count: reading.count, said: pretty(composition(scene, reading)) };
  },
  closed: backToTheWorld,
  shelfMolecule: (key) => library.find((one) => one.key === key && one.custom),
  putOnShelf,
  takenOffShelf,
  newWorldOf(entry) {
    giveTheScreenBack();
    return newWorldOf(withBohr(entry));
  },
  addToWorld: (entry) => addMoleculeToWorld(withBohr(entry)),
});

// ---- the ways into the editor

const EDIT_ONE_HINT = 'More than one molecule: select the one to edit (with the Select tool, click one of its atoms), then press the pencil again.';

// The pencil among the tools of the scene: the editor opens on a copy of one molecule of
// the world, as it is now: the only one, or the one that has what is selected. The world
// is not changed by it. With nothing in the world, a new molecule is begun.
async function editFromTheWorld() {
  if (past || edit.active) return;
  if (!state.md || worldIsEmpty()) {
    edit.enter();
    return;
  }
  const scene = state.molecule;
  const ids = idsOf(scene);
  const reading = fragmentsNow();
  let fragment = 0;
  if (reading.count > 1) {
    const found = inScene(view.selection, ids, reading.fragmentOf);
    const selectedIn = new Set(found.places.map((place) => reading.fragmentOf[place]));
    if (selectedIn.size !== 1) {
      setStatus(EDIT_ONE_HINT);
      return;
    }
    [fragment] = selectedIn;
  }
  const places = [];
  reading.fragmentOf.forEach((ofAtom, place) => {
    if (ofAtom === fragment) places.push(place);
  });
  const atoms = places.map((place) => ids[place]);
  // The charge and the spin of one molecule among several are the engine's to say.
  let charge = scene.charge;
  let unpaired = state.unpaired;
  if (reading.count > 1) {
    const answer = await engine.call(state.md.session, 'query', { ask: { query: 'part', of: { fragment_of: atoms[0] } } }, { by: 'person' });
    if (answer.reply.error) {
      setStatus(answer.reply.error, true);
      return;
    }
    charge = answer.reply.answer.charge;
    unpaired = answer.reply.answer.unpaired;
  }
  const elements = places.map((place) => scene.elements[place]);
  const positions = places.flatMap((place) => Array.from(scene.positions.subarray(3 * place, 3 * place + 3)));
  // One of the person's own molecules is edited as itself: "Keep" puts it back in its place.
  const cameFrom = names.cameAs(atoms)?.shelfKey ?? null;
  const own = cameFrom ? library.find((one) => one.key === cameFrom && one.custom) : null;
  edit.enter({
    molecule: withBonds(elements, positions, charge),
    name: own ? own.name : names.labelOf(atoms),
    shelfKey: own ? own.key : null,
    unpaired,
  });
}

// "Edit…" under the list of molecules: the editor opens on the molecule the list has
// chosen. One of the person's own is edited as itself; any other is the start of a new one.
function editListed(key) {
  const entry = library.find((one) => one.key === key);
  if (!entry || past || edit.active) return;
  edit.enter({
    molecule: forTheEditor(entry),
    name: entry.custom ? entry.name : '',
    shelfKey: shelfKeyOf(entry),
    unpaired: unpairedOf(entry),
  });
}

$('edit-open').addEventListener('click', () => editFromTheWorld());
$('edit-new').addEventListener('click', () => edit.enter());
$('edit-listed').addEventListener('click', () => editListed($('mol').value));

// ---- what the person does to the world
// A molecule of the library begins a new world, or is added to the one there is. What is
// selected can be acted on: "Do…" in the "Selected" block lists the actions of the engine
// that take it, and one card asks for the numbers of the action that was chosen. The list
// and the card are made from the engine's own description of its actions (actions.js); the
// words are in action-words.js. Three things the page does with its own hands, because no
// form can ask for them: the two sliders of two selected atoms, and "Bring face to face".

// An action that moves atoms is shown as a movement that takes this long, ms.
const GLIDE_MS = 250;

// Reads the engine's description of its actions, once.
async function learnActions() {
  const listed = (await engine.call(null, 'describe', {})).reply;
  const described = (await engine.call(null, 'describe', { names: listed.names.actions })).reply;
  actionsKnown = actionsRead(described);
}

// An action of the person, as the engine reads it. Answers { reply, followed }: what the
// engine answered (a refusal has `error`, in its words) and what the page took over.
async function actAsThePerson(action, glideMs = 0) {
  if (past) return { reply: { error: NOW_ONLY }, followed: null };
  const { reply, followed } = await run.act(action, glideMs);
  if (reply.error) return { reply, followed };
  if (statusEl.classList.contains('error')) setStatus(sceneNote());
  // A molecule that came under a name is known by it.
  const nameItCameWith = typeof action.molecule === 'string' ? action.molecule : action.molecule?.name;
  if (followed?.added && nameItCameWith) names.register(nameItCameWith, followed.added);
  return { reply, followed };
}

// The same, answering what the engine answered.
async function doAction(action, glideMs = 0) {
  return (await actAsThePerson(action, glideMs)).reply;
}

// The ids of the atoms that are selected: of a piece, all its atoms.
function atomsSelected() {
  const molecule = shownMolecule();
  if (!molecule) return [];
  const ids = idsOf(molecule);
  const found = inScene(view.selection, ids, fragmentsShown().fragmentOf);
  return found.places.map((place) => ids[place]);
}

// What is selected, as the actions take it (actions.js): the pieces that have selected
// atoms in them, and the selected atoms that are not a whole piece. Of two atoms the one
// selected second comes first: its molecule is the one that is moved.
function subjectsSelected() {
  const scene = state.molecule;
  const ids = idsOf(scene);
  const reading = fragmentsNow();
  const found = inScene(view.selection, ids, reading.fragmentOf);
  if (found.kind === 'none' || found.kind === 'missing') return { pieces: [], atoms: [] };
  const atomsOfThePieceAt = (place) => ids.filter((_, other) => reading.fragmentOf[other] === reading.fragmentOf[place]);
  const pieceAt = (place) => ({ selector: { fragment_of: ids[place] }, atoms: atomsOfThePieceAt(place) });
  if (found.kind === 'piece') {
    return { pieces: [pieceAt(ids.indexOf(view.selection.pieceOf))], atoms: [] };
  }
  const places = [...found.places].reverse();
  const pieces = [];
  const atoms = [];
  for (const place of places) {
    const isInAPieceTaken = pieces.some((piece) => piece.atoms.includes(ids[place]));
    if (!isInAPieceTaken) pieces.push(pieceAt(place));
    if (atomsOfThePieceAt(place).length > 1) atoms.push({ selector: ids[place], atoms: [ids[place]] });
  }
  return { pieces, atoms };
}

// What the page calls a subject of an action.
function subjectSaid(subject) {
  return subject.selector === null ? 'all atoms' : nameInJournal(subject.selector);
}

// Writes the "Do…" list for what is selected now. Called whenever the selection is shown:
// the list is made again only when it would differ.
function showWhatCanBeDone() {
  // (nor is anything done to a world with nothing in it: a molecule is added first)
  if (edit.active || !state.md || !state.result) {
    rowsToDo = [];
    rowsMadeFor = '';
    doList.show([]);
    return;
  }
  if (past) {
    rowsToDo = [];
    rowsMadeFor = '';
    doList.show([], NOW_ONLY);
    return;
  }
  const selected = subjectsSelected();
  const madeFor = JSON.stringify([selected, view.selection, names.changes(), actionsKnown.length]);
  if (madeFor === rowsMadeFor) return;
  rowsMadeFor = madeFor;

  const rows = [];
  const twoAtoms = view.selection?.atoms?.length === 2 ? view.selection.atoms : null;
  if (twoAtoms && selected.pieces.length === 2) {
    rows.push({
      text: 'Bring face to face',
      doneTo: 'both',
      hint: `Turns the two molecules so that ${twoAtoms[0]} and ${twoAtoms[1]} face each other`,
      atoms: selected.pieces.flatMap((piece) => piece.atoms),
      take: () => faceToFace(twoAtoms[0], twoAtoms[1]),
    });
  }
  for (const offer of inTheOrderOfTheList(offersFor(actionsKnown, selected, ONE_AT_A_TIME))) {
    const asksFirst = offer.values.length > 0 || offer.takes.some((take) => take.choices.length > 1);
    rows.push({
      text: `${labelOfAction(offer.action.name)}${asksFirst ? '…' : ''}`,
      doneTo: doneTo(offer, subjectSaid),
      hint: offer.action.about,
      atoms: offer.takes.flatMap((take) => take.choices[take.chosen].atoms),
      take: () => (asksFirst ? openCard(offer) : doAction(writtenBare(offer, offer.takes.map((take) => take.chosen)), GLIDE_MS)),
    });
  }
  rowsToDo = rows;
  doList.show(rows);
}

// The person took a row of the list.
function chooseToDo(index) {
  return rowsToDo[index]?.take();
}

// The temperature thermal things are measured by: that of the thermostat, or room
// temperature where it is set to nothing.
const temperatureOfTheWorld = () => (state.settings.temperature > 0 ? state.settings.temperature : 300);

// What the fields of a card have before the person writes: the values of the engine's own
// example, and what the page knows better. The temperature is the world's; a seed is a new
// one; a push is as hard as a thermal collision; what leaves the world takes the charge
// and the spin the engine reads on it.
async function firstValuesOf(offer, chosen, seed) {
  const texts = valuesOfExample(offer);
  const name = offer.action.name;
  const field = (fieldName) => offer.values.find((one) => one.name === fieldName);
  if (field('temperature')) texts.temperature = String(temperatureOfTheWorld());
  if (field('seed')) texts.seed = String(seed);
  if (name === 'push' && field('energy') && unitOf(offer, field('energy')) === 'kcal_mol') {
    texts.energy = thermalEnergy(temperatureOfTheWorld()).toFixed(1);
  }
  if (name === 'shake' && field('duration') && unitOf(offer, field('duration')) === 'fs') {
    texts.duration = '200';
  }
  if (name === 'remove' && state.md) {
    const leaving = offer.takes[0].choices[chosen[0]].selector;
    const answer = await engine.call(state.md.session, 'query', { ask: { query: 'part', of: leaving } }, { by: 'person' });
    const part = answer.reply.answer;
    if (part && field('charge')) texts.charge = String(part.charge);
    if (part && field('unpaired')) texts.unpaired = String(part.unpaired);
  }
  return texts;
}

// What a card says under its fields.
function hintsOf(offer, texts) {
  const hints = {};
  if (offer.action.name === 'push' && texts.energy !== undefined) {
    const energy = Number(texts.energy.trim().replace(',', '.'));
    const isANumber = texts.energy.trim() !== '' && Number.isFinite(energy);
    hints.energy = collisionSaid(isANumber ? energy : null, temperatureOfTheWorld());
  }
  return hints;
}

// The card of an action: what it will be done to, its numbers, "Do" and "Cancel".
function openCard(offer) {
  const name = offer.action.name;
  const seed = (Math.random() * 2 ** 31) | 0;
  // (two fields that take from the same subjects share one list of names: the card tells
  // by it that they must not take the same one)
  const namesOfChoices = new Map();
  for (const take of offer.takes) {
    if (!namesOfChoices.has(take.choices)) namesOfChoices.set(take.choices, take.choices.map(subjectSaid));
  }
  actionCard.open({
    when: timeText(state.md.time),
    takes: offer.takes.map((take) => ({
      label: labelOfField(name, take.field.name),
      names: namesOfChoices.get(take.choices),
      chosen: take.chosen,
    })),
    fields: offer.values.map((field) => ({
      name: field.name,
      label: labelOfField(name, field.name),
      about: field.about,
      unit: field.kind === 'amount' ? unitSaid(unitOf(offer, field)) : '',
      kind: field.kind,
      optional: !field.required,
    })),
    title: (chosen) => titleOf(writtenBare(offer, chosen), nameInJournal),
    first: (chosen) => firstValuesOf(offer, chosen, seed),
    hints: (chosen, texts) => hintsOf(offer, texts),
    point: (chosen) => pointAt(offer.takes.flatMap((take, index) => take.choices[chosen[index]].atoms)),
    async do(chosen, texts) {
      const asked = written(offer, chosen, texts);
      if (asked.problem) {
        const label = labelOfField(name, asked.problem.field.name);
        return { field: asked.problem.field.name, text: `${label} ${asked.problem.why}` };
      }
      const reply = await doAction(asked.action, GLIDE_MS);
      return reply.error ? { field: null, text: reply.error } : null;
    },
    closed: () => pointAt(null),
  });
}

// The axis a molecule faces another with at one of its atoms, as the engine reads axes:
// the lone pair of the atom; or, where it has none, the normal of its molecule if that is
// flat; or the line from the middle of the molecule to the atom. null: the atom has no
// side to face with (it sits in the middle of a molecule that is not flat, or is alone).
async function axisToFaceWith(atom) {
  const candidates = [
    { lone_pair_of: atom },
    { normal_of: { fragment_of: atom } },
    { from: { fragment_of: atom }, to: atom },
  ];
  for (const axis of candidates) {
    const answer = await engine.call(state.md.session, 'query', { ask: { query: 'axis_direction', axis } }, { by: 'person' });
    if (!answer.reply.error) return axis;
  }
  return null;
}

// "Bring face to face": each of the two molecules is turned so that its selected atom
// faces the selected atom of the other. Two actions of the engine, one for each.
async function faceToFace(first, second) {
  let turned = 0;
  for (const [atom, other] of [[second, first], [first, second]]) {
    const axis = await axisToFaceWith(atom);
    if (!axis) continue;
    const reply = await doAction({ action: 'orient', what: { fragment_of: atom }, axis, toward: other }, GLIDE_MS);
    if (reply.error) {
      setStatus(reply.error, true);
      return;
    }
    turned += 1;
  }
  if (!turned) setStatus(`Neither ${first} nor ${second} has a side to face with.`, true);
}

// "New world": the world is this molecule alone, at time zero. molecule: as the library has
// molecules; one that is not in the list came straight from the editor.
function newWorldOf(molecule) {
  if (past || edit.active) return undefined;
  const isListed = library.includes(molecule);
  if (isListed) {
    state.mol = molecule.key;
    $('mol').value = molecule.key;
  }
  state.offShelf = isListed ? null : molecule;
  state.second = '';
  params.delete('orb');
  run.stop();
  return recompute();
}

// The same for a molecule of the list, by its key.
function newWorld(key) {
  const molecule = library.find((one) => one.key === key);
  return molecule ? newWorldOf(molecule) : undefined;
}

// "Add to world": the molecule comes into the world as it is now. It stands beside what is
// there, at the right of the picture as it is looked at, far enough to touch nothing. Its
// unpaired electrons join those of the world as two molecules of a new scene would.
// entry: the molecule, as the library has molecules. Answers what the engine answered.
async function addMoleculeToWorld(entry) {
  const md = state.md;
  if (!md || past || edit.active) return { error: 'there is no world at now to add to' };
  const own = aboutItsMiddle(entry.bohr);
  const middle = placeBeside(state.molecule, own, cameraBasis(view.camera).rt);
  // (the scene is drawn about the point the view looks at: the world has its own origin)
  const center = middle.map((part, axis) => part + md.origin[axis]);
  const positions = [];
  for (let atom = 0; atom < entry.elements.length; atom += 1) {
    positions.push([0, 1, 2].map((axis) => own[3 * atom + axis] * BOHR_ANGSTROM));
  }
  const molecule = { charge: entry.charge || 0, elements: [...entry.elements], positions: { unit: 'A', amount: positions }, name: entry.name };
  const unpairedBefore = state.unpaired;
  const { reply, followed } = await actAsThePerson({ action: 'add', molecule, center: { unit: 'bohr', amount: center } });
  if (reply.error) {
    setStatus(reply.error, true);
    return reply;
  }
  fitWhenShown = true;
  // One of the person's own molecules is known as that.
  if (followed?.added && shelfKeyOf(entry)) names.register(entry.name, followed.added, entry.key);
  const unpairedWanted = unpairedTogether(unpairedBefore, unpairedOf(entry));
  if (followed && followed.unpaired !== unpairedWanted) {
    const spin = await doAction({ action: 'set', world_unpaired: unpairedWanted });
    if (spin.error) setStatus(spin.error, true);
  }
  return reply;
}

// The same for a molecule of the list, by its key.
function addToWorld(key) {
  const entry = library.find((one) => one.key === key);
  if (!entry) return { error: 'there is no such molecule in the list' };
  return addMoleculeToWorld(entry);
}

// "Reset": the world from time zero again, as it was set up there. Where the engine cannot
// do its journal again, the scene of the library is started from the beginning.
async function startAgain() {
  if (past) return;
  actionCard.close();
  if (!state.md) {
    await recompute();
    return;
  }
  // What a saved run that the world was doing again still had ahead.
  const leftOut = state.md.replay?.ahead ?? 0;
  const reply = await run.again();
  if (reply.error) {
    run.stop();
    await recompute();
    return;
  }
  // An agent that waited for its run waits no more, and the view looks at the middle of
  // the scene again.
  agent.wake(null);
  agent.releaseCamera(true);
  state.md.saidOfReset = null;
  if (leftOut) {
    const actions = leftOut === 1 ? 'The action' : `The ${leftOut} actions`;
    const wayBack = state.saved ? ' “Start again” in the Experiment tab brings the saved run back.' : '';
    state.md.saidOfReset = `Back at time zero, as the world was set up. ${actions} the saved run still had ahead ${leftOut === 1 ? 'is' : 'are'} left out.${wayBack}`;
  }
  setStatus(sceneNote());
  showTopBar();
}

// ---- saved experiments (saved.js): the world kept with everything that was done in it,
// and opened again
// What is kept is the journal of the engine, a scenario it runs again without the page,
// with the page's own in it: the name, the notes, what the pieces are called. Opening one
// puts its world in the place of the one there is, at time zero as it was set up; what was
// done in it later is ahead, and is done at its time as the world goes on (run.js,
// takeReplay).

const SAVE_KEEPS = 'Keeps how the world was set up, every action at its time and the notes. In this browser: “Export” in the list under the title writes a file.';

// The tab of the left panel that says what the world is an experiment of.
function showExperimentTab() {
  // A world that came by a link: the link's scenario is what it is an experiment of.
  if (state.saved?.scenario) {
    const scenario = state.saved.scenario;
    experimentTab.showSaved(aboutExperiment(scenario), () => openFromLink(scenario));
    return;
  }
  const saved = state.saved ? savedExperiments().find((one) => one.id === state.saved.id) : null;
  if (saved) {
    experimentTab.showSaved(aboutExperiment(saved.scenario), () => openSaved(saved.id));
  } else {
    experimentTab.showNone();
  }
}

// The list of saved experiments in the panel under the title. chosen: the id of the one
// to stand chosen in it, or null to leave the choice as it is.
function showSaved(chosen = null) {
  const all = savedExperiments().map((one) => {
    const about = aboutExperiment(one.scenario);
    // (what the agent saved is marked)
    return { id: one.id, text: about.by === AGENT ? `${about.name} · agent` : about.name };
  });
  savedList.show(all, chosen);
}

// Saves the world as an experiment under a name. It takes the place of the saved
// experiment the world came from, unless asNew. by: who saves, as the journal tells authors
// apart. Answers { id }, or { error } with words for the person.
async function saveExperiment(name, { asNew = false, by = PERSON } = {}) {
  if (!state.md || edit.active) return { error: 'There is no world to save.' };
  const reply = await run.wholeJournal();
  if (reply.error) return reply;
  // (a world that came by a link has no place among the saved yet)
  const takesThePlace = Boolean(state.saved?.id) && !asNew;
  const id = takesThePlace ? state.saved.id : newExperimentId();
  const part = {
    name: name.trim() || 'Unnamed experiment',
    by,
    saved: new Date().toISOString(),
    notes: notesWritten(),
    names: names.written(),
  };
  const scenario = withPagePart(reply.scenario, part);
  if (!keepExperiment({ id, scenario })) return { error: 'The browser did not let it be stored.' };
  state.saved = { id, name: part.name };
  showSaved(id);
  showExperimentTab();
  showTopBar();
  return { id };
}

// The world begun again, computed by another method (methods.js): the same atoms set up the
// same way, at time zero, with what was done in the world later ahead of it, to be done at
// its times as the world goes on. The engine does not let a world change its calculator,
// and what went before was the other method's anyway: this is how the two are compared on
// one scene. The notes, the names of the pieces and the saved experiment the world came from
// stay.
async function changeMethod(name) {
  const method = methodNamed(name);
  const isTheSame = method.name === state.settings.method;
  if (isTheSame || past || edit.active || !state.md) {
    refreshMd();
    return;
  }
  const journal = await run.wholeJournal();
  if (journal.error) {
    setStatus(journal.error, true);
    refreshMd();
    return;
  }
  const part = { ...pagePartOf(journal.scenario), notes: notesWritten(), names: names.written() };
  const scenario = withPagePart(scenarioOnMethod(journal.scenario, method.name), part);
  const reply = await openScenario(scenario, state.saved);
  refreshMd();
  if (!reply.error) {
    setStatus(`The world is begun again, computed with ${method.name}. ${sceneNote()}`);
  }
}

// Opens a scenario of the engine: its world takes the place of the one there is. saved:
// { id, name } if it is one of the saved experiments, else null. Answers what the engine
// answered; a scenario that is refused leaves the world as it was.
async function openScenario(scenario, saved = null) {
  if (past || edit.active) return { error: NOW_ONLY };
  if (!state.md) return { error: 'There is no world to put it in the place of.' };
  actionCard.close();
  const reply = await run.open(scenario);
  if (reply.error) {
    setStatus(reply.error, true);
    return reply;
  }
  const part = pagePartOf(scenario);
  names.read(part.names);
  notesAhead = notesRead(part.notes);
  state.saved = saved;
  state.md.saidOfReset = null;
  // What was selected was an atom of the world before, and so was a wall set by hand.
  state.settings.wallRadius = null;
  setView({ selection: null });
  fitWhenShown = true;
  // An agent that waited for a run of the world before waits no more.
  agent.wake(null);
  agent.releaseCamera(true);
  pinNotesTheWorldHasComeTo();
  setStatus(sceneNote());
  showExperimentTab();
  showTopBar();
  return reply;
}

// Opens a saved experiment by its id.
function openSaved(id) {
  const saved = savedExperiments().find((one) => one.id === id);
  if (!saved) return { error: 'There is no such saved experiment.' };
  const name = aboutExperiment(saved.scenario).name;
  return openScenario(saved.scenario, { id, name });
}

// The file of a saved experiment: { name, text }, or null if there is none with this id.
function fileOfSaved(id) {
  const saved = savedExperiments().find((one) => one.id === id);
  if (!saved) return null;
  const name = aboutExperiment(saved.scenario).name;
  return { name: fileNameOf(name), text: fileTextOf(saved.scenario) };
}

function removeSaved(id) {
  removeExperiment(id);
  // The world that came from it stays, and is no saved experiment any more.
  if (state.saved?.id === id) state.saved = null;
  showSaved();
  showExperimentTab();
  showTopBar();
}

// A file came in: the scenario in it joins the saved experiments. Answers { id }, or
// { error } with words for the person.
function importSaved(text, fileName = '') {
  let scenario = null;
  try {
    scenario = scenarioOfFile(text, fileName);
  } catch (error) {
    setStatus(error.message, true);
    return { error: error.message };
  }
  const id = newExperimentId();
  if (!keepExperiment({ id, scenario })) {
    setStatus('The browser did not let it be stored.', true);
    return { error: 'The browser did not let it be stored.' };
  }
  showSaved(id);
  setStatus(`“${aboutExperiment(scenario).name}” is in the list of saved: “Open” loads it.`);
  return { id };
}

// What the "Save" panel offers: the name the world has, or what it consists of.
function showSaveControls() {
  $('save-name').value = state.saved?.name ?? compositionNow();
  $('save-as-new').hidden = !state.saved?.id;
  setText($('save-said'), SAVE_KEEPS);
}

async function saveWritten(asNew) {
  const reply = await saveExperiment($('save-name').value, { asNew });
  if (reply.error) {
    setText($('save-said'), reply.error);
    return;
  }
  layout.popovers.close();
  setStatus(`Saved as “${state.saved.name}”. It is in the list under the title.`);
}

// ---- shared links (share.js): the world as a link, and a link that is opened
// A link holds a scenario of the engine with the page's part in it, as a saved experiment
// does. Beside the name, the notes and the names of the pieces, that part says which kind
// of link it is and how the world was looked at when it was shared.

const NOTHING_TO_SHARE = 'There is no world to share.';

// The atoms that are on the screen, as a 'view' takes them: { atoms, charge, unpaired }.
// atoms: [{ id, element, position }], the position in bohr, in the world's coordinates.
// While the page looks back they are the atoms of the moment that is looked at; else those
// of `world`, the world as the engine has just written it.
function atomsOnTheScreen(world) {
  const atoms = [];
  if (past?.moment) {
    const moment = past.moment;
    const head = moment.head;
    head.present.forEach((isPresent, atom) => {
      if (!isPresent) return;
      const position = [moment.positions[3 * atom], moment.positions[3 * atom + 1], moment.positions[3 * atom + 2]];
      atoms.push({ id: head.ids[atom], element: SYMBOLS[head.numbers[atom]], position });
    });
    return { atoms, charge: head.charge, unpaired: head.unpaired };
  }
  const positions = inBohr(world.positions);
  world.atoms.forEach((atom, place) => {
    if (atom.gone) return;
    atoms.push({ id: atom.id, element: atom.element, position: positions[place] });
  });
  return { atoms, charge: world.charge, unpaired: world.unpaired };
}

// The scenario a link of this kind holds, of the world as it is at this moment:
// { scenario }, or { error } with words for the person. kind: as share.js names the three.
async function scenarioToShare(kind) {
  if (!state.md || edit.active) return { error: NOTHING_TO_SHARE };
  const part = {
    name: state.saved?.name ?? compositionShown(),
    shared: kind,
    view: viewRemembered(),
    names: names.written(),
  };
  if (kind === 'experiment') {
    const journalOfTheWorld = await run.wholeJournal();
    if (journalOfTheWorld.error) return { error: journalOfTheWorld.error };
    return { scenario: withPagePart(journalOfTheWorld.scenario, { ...part, notes: notesWritten() }) };
  }
  if (kind === 'moment' && past) {
    return { error: 'Only the world as it is now can go on from where it stands: go back to now.' };
  }
  const worldWritten = await run.worldNow();
  if (worldWritten.error) return { error: worldWritten.error };
  if (kind === 'moment') return { scenario: withPagePart(worldWritten.scenario, part) };
  const shown = atomsOnTheScreen(worldWritten.scenario.world);
  if (!shown.atoms.length) return { error: 'There are no atoms on the screen to share.' };
  const scenario = scenarioOfView({
    model: worldWritten.scenario.model,
    atoms: shown.atoms,
    charge: shown.charge,
    unpaired: shown.unpaired,
    temperature: state.settings.temperature,
    // (a seed of its own, as a new world of the page has one: run.js, start)
    seed: (Math.random() * 2 ** 31) | 0,
  });
  return { scenario: withPagePart(scenario, part) };
}

// The link of this kind: { link }, or { error } with words for the person.
async function linkToShare(kind) {
  const made = await scenarioToShare(kind);
  if (made.error) return made;
  return { link: await linkOf(location.href, made.scenario) };
}

// The view a link came with, until the first picture of the link's world is on the
// screen: { view, worldCame, opened }. worldCame: the atoms of that world are here;
// opened: the page has taken that world over.
let viewOfLink = null;

// A frame brought the atoms of another world.
function anotherWorldCame() {
  if (viewOfLink) viewOfLink.worldCame = true;
}

// Looks at the world of a link the way the link says, once that world is on the screen.
function lookAsTheLinkDid() {
  const waiting = viewOfLink;
  if (!waiting || !waiting.worldCame || !waiting.opened || !state.result) return;
  viewOfLink = null;
  bringBackView(waiting.view);
}

// Opens the scenario a link held: its world takes the place of the one there is, and is
// looked at as the link says. Answers what the engine answered.
async function openFromLink(scenario) {
  const part = pagePartOf(scenario);
  const remembered = viewRead(part.view, viewRemembered());
  viewOfLink = remembered ? { view: remembered, worldCame: false, opened: false } : null;
  const reply = await openScenario(scenario, { id: null, name: part.name, scenario });
  if (reply.error) {
    viewOfLink = null;
    setStatus(reply.error, true);
    return reply;
  }
  if (viewOfLink) {
    // The camera stands where the link has it: it is not moved back to fit the scene.
    fitWhenShown = false;
    viewOfLink.opened = true;
    lookAsTheLinkDid();
  }
  return reply;
}

// Opens the world the address of the page shares, if it shares one. The address is left
// without it: the world is a world like any other from here on, and the same link pasted
// into the address again is opened again. Answers what the engine answered, { error } for
// a link that cannot be read, null for an address that shares nothing.
async function openLinkOfTheAddress() {
  let scenario = null;
  try {
    scenario = await scenarioOfFragment(location.hash);
  } catch (error) {
    setStatus(error.message, true);
    return { error: error.message };
  }
  if (!scenario) return null;
  history.replaceState(null, '', location.pathname + location.search);
  return openFromLink(scenario);
}

// ---- the two sliders of two selected atoms that are in two molecules: "Distance" and
// "Twist". They move the molecule of the atom selected second: along the line between the
// two atoms, and about it. While a slider is held the page moves the molecule by itself, as
// it does one carried by the pointer (run.js, hold); the world hears of it once, when the
// slider is let go: a `place` for the distance, a `rotate` for the twist.
//   which     'distance' or 'twist'
//   scene     the scene as it was when the slider was taken
//   first, second   the places of the two atoms
//   member    whether an atom is of the molecule that is moved
//   from      the value the slider had then; value: the value the world has taken
//   resume    time was going, and goes on when the slider is let go

// The line from the first atom to the second in a scene: { unit, length (bohr) }.
function lineBetween(scene, first, second) {
  const p = scene.positions;
  const line = [0, 1, 2].map((axis) => p[3 * second + axis] - p[3 * first + axis]);
  const length = Math.hypot(...line);
  return { unit: line.map((part) => part / length), length };
}

// The person moves a slider. value: angstrom for the distance, degrees for the twist; from:
// the value it had when they took it. Answers whether the world took the value.
function slide(which, value, from) {
  if (past || !state.md) return false;
  if (!sliding) {
    const scene = state.molecule;
    const reading = fragmentsNow();
    const found = inScene(view.selection, idsOf(scene), reading.fragmentOf);
    if (found.kind !== 'pair') return false;
    const [first, second] = found.places;
    const piece = reading.fragmentOf[second];
    if (reading.fragmentOf[first] === piece) return false;
    sliding = {
      which,
      scene: { elements: scene.elements, positions: scene.positions },
      first,
      second,
      member: (atom) => reading.fragmentOf[atom] === piece,
      from,
      value: from,
      resume: false,
    };
    holdSway();
    // (as a molecule carried by the pointer: time stands while it is moved)
    if (state.md.running) {
      sliding.resume = true;
      run.command('pause');
    }
  }
  const { scene, first, second, member } = sliding;
  const line = lineBetween(scene, first, second);
  let moved;
  if (sliding.which === 'distance') {
    const further = value / BOHR_ANGSTROM - line.length;
    moved = translated(scene, member, line.unit.map((part) => part * further));
  } else {
    const about = Array.from(scene.positions.subarray(3 * second, 3 * second + 3));
    moved = turnedAbout(scene, member, about, line.unit, ((value - sliding.from) * Math.PI) / 180);
  }
  if (!run.hold(moved)) return false;
  sliding.value = value;
  return true;
}

// The slider is let go: the world is told what was done, and goes on if it was going.
function letGoOfSlider() {
  const slid = sliding;
  sliding = null;
  if (!slid) return;
  letSwayGo();
  const ids = idsOf(state.molecule);
  const first = ids[slid.first];
  const second = ids[slid.second];
  let change = null;
  if (slid.value !== slid.from && slid.which === 'distance') {
    change = {
      do: {
        action: 'place',
        what: { fragment_of: second },
        anchor: second,
        at: { from: first, distance: { unit: 'A', amount: slid.value } },
        // the person sees how near they bring it, as with a molecule carried by the pointer
        may_bond: true,
      },
    };
  }
  if (slid.value !== slid.from && slid.which === 'twist') {
    const line = lineBetween(slid.scene, slid.first, slid.second);
    const origin = state.md.origin;
    const about = [0, 1, 2].map((axis) => slid.scene.positions[3 * slid.second + axis] + origin[axis]);
    change = {
      do: {
        action: 'rotate',
        atoms: ids.filter((_, atom) => slid.member(atom)),
        center: { unit: 'bohr', amount: about },
        axis: line.unit,
        angle: { unit: 'rad', amount: ((slid.value - slid.from) * Math.PI) / 180 },
      },
    };
  }
  run.letGo(change);
  if (slid.resume && state.md) run.command('run');
  dirty = true;
}

// ---- names and what the pointer is on

// The person gives the selected piece a name of their own.
function renameSelected(label) {
  const molecule = shownMolecule();
  const ids = idsOf(molecule);
  const found = inScene(view.selection, ids, fragmentsShown().fragmentOf);
  if (found.kind !== 'piece') return;
  names.rename(found.places.map((place) => ids[place]), label);
  showSelection();
  showLevels();
}

// The pointer is on something that stands for these atoms (a row of a list, the heading of
// a piece): they get thin rings in the scene. null: it has left.
function pointAt(atoms) {
  const molecule = shownMolecule();
  const ids = molecule ? idsOf(molecule) : [];
  const rings = [];
  for (const id of atoms ?? []) {
    const place = ids.indexOf(id);
    if (place >= 0) rings.push({ place, role: 'pointed' });
  }
  ringsPointed = rings;
  overlay = true;
}

// While a molecule is carried or slid: the dashed line from it to the nearest atom of the
// others, with the distance. null when nothing is held.
function gapOfTheCarried() {
  const member = hands.drag?.member ?? sliding?.member;
  if (!member || past) return null;
  const nearest = nearestAcross(state.molecule, member);
  if (!nearest) return null;
  return { from: nearest.from, to: nearest.to, text: `${fmt(nearest.distance * BOHR_ANGSTROM, 2)} Å` };
}

// ---- the canvas: the page's hands, the editor's tool (canvas-input.js), the wheel

// dragging by (dx, dy) pixels turns the view about the axes of the screen, without end
function turnView(dx, dy) {
  stopSway(); // the view is turned from where the wobble has brought it
  Object.assign(view.camera, turnCamera(view.camera, -dx * 0.008, -dy * 0.008));
  agent.personTook();
  dirty = true;
}

// A press that has moved less than this, px, before the button is let go is a click.
const CLICK_MOVES_UNDER = 4;
// Two clicks on one atom within this time, ms, are a double click.
const DOUBLE_CLICK_WITHIN = 400;
// The last click with the Select tool: the atom it was on (null: beside the atoms), and when.
let lastClick = { id: null, at: 0 };
const membersOf = (member) => state.molecule.elements.map((_, k) => k).filter(member);
const nucleusAt = (x, y) => (state.result ? atomAt(canvas, shownCamera, state.molecule.positions, x, y, 18) : -1);

// A turn smaller than this, radians, is no turn: the molecule was not turned.
const NO_TURN_UNDER = 1e-9;

// What was done with the molecule that was carried, for the engine (run.js, letGo): one
// shift by everything it was moved, or one turn that is all its turns together. null: it
// was taken and let go where it was.
function carried(drag) {
  const atoms = membersOf(drag.member);
  if (drag.mode === 'move') {
    const wasMoved = Math.hypot(...drag.shift) > 0;
    return wasMoved ? { cmd: 'shift', atoms, by: drag.shift } : null;
  }
  const { axis, angle } = asOneTurn(drag.turn);
  return angle > NO_TURN_UNDER ? { cmd: 'turn', atoms, axis, angle } : null;
}

// The page's hands: dragging turns the view; with the Carry tool (ui/tools.js), dragging a
// nucleus moves the fragment it is in, and with Shift turns it about its centre. drag: what
// they hold while the button is down, null otherwise. Of a molecule that is carried it has
//   positions   where the nuclei of the scene are with the molecule where the hand has it
//   shift       how far it was moved since it was taken, bohr
//   turn        how it was turned since it was taken (scene.js, thenTurned)
// The world hears of it once, when the molecule is let go (run.js, hold and letGo).
const hands = {
  drag: null,
  down(e) {
    holdSway(); // the picture stands still under the pointer
    const [x, y] = local(canvas, e), drag = hands.drag = { x: e.clientX, y: e.clientY, moved: 0, mode: 'view' };
    const k = view.tool === 'carry' && !past ? nucleusAt(x, y) : -1;
    // what is moved by hand is the fragment the nucleus is in right now; with a single
    // fragment there is nothing to rearrange
    const parts = k >= 0 ? fragmentsNow() : null;
    if (k >= 0 && parts.count > 1) {
      drag.atom = k;
      drag.depth = project(atomPosition(k), shownCamera, canvas.clientWidth, canvas.clientHeight)[2];
      drag.mode = e.shiftKey ? 'turn' : 'move';
      drag.member = (a) => parts.fragmentOf[a] === parts.fragmentOf[k];
      drag.positions = state.molecule.positions;
      drag.shift = [0, 0, 0];
      drag.turn = NO_TURN;
      // A molecule is put somewhere else with the clock stopped, and the run goes on when it is
      // let go: moved while time runs, it would be thrown into the others at every movement of
      // the mouse.
      if (state.md?.running) { drag.resume = true; run.command('pause'); }
    }
    canvas.style.cursor = 'grabbing';
  },
  move(e) {
    const drag = hands.drag;
    if (!drag) {
      // show that a nucleus can be taken hold of
      const [x, y] = local(canvas, e);
      canvas.style.cursor = view.tool === 'carry' && !past && nucleusAt(x, y) >= 0 && fragmentsNow().count > 1 ? 'pointer' : '';
      return;
    }
    const dx = e.clientX - drag.x, dy = e.clientY - drag.y;
    drag.x = e.clientX; drag.y = e.clientY; drag.moved += Math.abs(dx) + Math.abs(dy);
    const cam = cameraBasis(shownCamera);
    // the scene with the molecule where the hand has it now
    const held = { elements: state.molecule.elements, positions: drag.positions };
    if (drag.mode === 'move') {
      const perPixel = drag.depth / (2.3 * canvas.clientHeight / 2);
      const by = [0, 1, 2].map((c) => (cam.rt[c] * dx - cam.up[c] * dy) * perPixel);
      const moved = translated(held, drag.member, by);
      if (run.hold(moved)) {
        drag.positions = moved;
        drag.shift = drag.shift.map((part, c) => part + by[c]);
      }
    } else if (drag.mode === 'turn') {
      const aboutUp = dx * 0.01;
      const aboutRight = dy * 0.01;
      const turned = rotated(held, drag.member, cam.up, aboutUp, cam.rt, aboutRight);
      if (run.hold(turned)) {
        drag.positions = turned;
        drag.turn = thenTurned(thenTurned(drag.turn, cam.up, aboutUp), cam.rt, aboutRight);
      }
    } else if (drag.moved >= CLICK_MOVES_UNDER) {
      // (a press that has barely moved is a click, not a turn of the view)
      turnView(dx, dy);
    }
  },
  up(e) {
    // With the Select tool a press that did not move is a click: on an atom it selects the
    // atom (with Shift, as the second of two), beside the atoms it selects nothing. A second
    // click on the same atom soon after the first selects the piece the atom is in.
    const drag = hands.drag;
    if (drag && view.tool === 'select' && drag.moved < CLICK_MOVES_UNDER && e?.type === 'pointerup') {
      const [x, y] = local(canvas, e);
      const place = shownResult() ? atomAt(canvas, shownCamera, shownMolecule().positions, x, y, 18) : -1;
      const id = place < 0 ? null : idsOf(shownMolecule())[place];
      const now = performance.now();
      // (a click with Shift takes or lets go a second atom, and is no half of a double click)
      const isSecondOfTwo = id !== null && !e.shiftKey && id === lastClick.id && now - lastClick.at < DOUBLE_CLICK_WITHIN;
      lastClick = { id: e.shiftKey ? null : id, at: now };
      if (id === null) setView({ selection: null });
      else if (isSecondOfTwo) setView({ selection: { pieceOf: id } });
      else selectAtom(id, e.shiftKey);
    }
    // A molecule that was carried is let go: the world is told what was done with it, and
    // then goes on if it was going.
    const wasCarried = drag && (drag.mode === 'move' || drag.mode === 'turn');
    if (wasCarried) run.letGo(carried(drag));
    if (hands.drag?.resume && state.md) run.command('run');
    letSwayGo();
    hands.drag = null;
    canvas.style.cursor = '';
    dirty = true;
  },
  // the atoms were numbered anew (a fragment left the scene, an agent changed it): let go, and
  // the run is not started again
  drop() { letSwayGo(); run.letGo(null); hands.drag = null; },
};

// the wheel: zoom; with Ctrl among the surfaces of equal potential, their value; with Shift
// while the cloud is cut open, the depth of the cut
function wheel(e) {
  // up: a higher value
  if (e.ctrlKey && view.mode === 'equi') {
    setView({ equiVolts: Math.max(0.1, Math.min(10, view.equiVolts * Math.exp(-e.deltaY * 0.001))) });
    return;
  }
  // up: deeper in. Some browsers turn a shifted wheel into a sideways one.
  if (e.shiftKey && view.cut.on) {
    setCut({ depth: view.cut.depth + (e.deltaY || e.deltaX) * 0.0005 * view.camera.distance });
    return;
  }
  const base = renderer.scene ? framing() : 10;
  // as far out as it takes to see the whole region of a run: the wall, or the fragments flying apart without it
  const out = Math.max(2.5 * base, 2.6 * (state.md?.extent ?? 0));
  view.camera.distance = Math.max(0.5 * base, Math.min(out, view.camera.distance * Math.exp(e.deltaY * 0.001)));
  agent.personTook();
  dirty = true;
}

const input = createCanvasInput(canvas, { wheel });
input.use(hands);

// ---- agents (agent.js)
const agent = createAgent({
  state, view, engine, canvas, edit, ready, mdStart: run.start, mdCommand: run.command, refreshMd, pretty,
  redraw: () => { dirty = true; },
  library: () => library,
  lookingBack: () => Boolean(past),
  setView,
  onView,
  lookedAt: () => momentLookedAt(),
  levelDrawn: () => (shownResult() ? view.orbital : -1),
  nameOf: (what) => nameInJournal(what),
  followWorld: (followed) => run.follow(followed),
  // A molecule the agent added under a name: the page calls its atoms by it. A world the
  // agent loaded has other atoms: the names of the world before are dropped.
  moleculeCame: (name, atoms) => names.register(name, atoms),
  // The agent keeps the world as a saved experiment, beside those there are.
  saveExperiment: (name) => saveExperiment(name, { asNew: true, by: AGENT }),
  worldReplaced: () => {
    names.clear();
    state.saved = null;
    showExperimentTab();
    showTopBar();
  },
  worldIsEmpty: () => worldIsEmpty(),
  // A note of the agent: at the moment of the film nearest to a time, or at now.
  addNote(text, time) {
    const md = state.md;
    let at = { time: md.time, step: md.steps };
    if (time !== null && film.count()) {
      const moment = film.moment(film.nearest(time));
      at = { time: moment.time, step: moment.step };
    }
    const id = addNote(text, AGENT, at);
    return { id, time: at.time };
  },
});
// an agent waiting for the run to stand sees every frame after the page has taken it
const pageFrame = engine.onFrame;
engine.onFrame = (f) => { pageFrame(f); agent.wake(f); };

// ---- hooks for automated checks (and the agents' API, agent.js)
window.chemsim = {
  ...agent.api,
  ready,
  state,
  pageView: view, // how the page looks at the world (view.js); chemsim.view() is the agents' question about the camera
  shownCamera: () => shownCamera, // the camera of the last drawn frame, the wobble included
  // The film of the run, the moment that is looked at (null: now), and how to look at another.
  film,
  past: () => past,
  lookAt,
  backToNow,
  // What the pictures are asked to have beside the orbitals now: { bondOrders, sharesOn,
  // levelInFull }.
  pictureAlso: () => pictureAlso(),
  // The journal of the page (journal.js); the notes: addNote(text, by) pins one to the moment
  // that is looked at and answers its id, openNote(id), backFromNote(), removeNote(id);
  // noteOpen(): the id of the note that is open, or null.
  pageJournal: journal,
  addNote,
  openNote,
  backFromNote,
  removeNote,
  noteOpen: () => noteOpen?.id ?? null,
  // Selects in the world, as a click would: null, { atoms: [id] }, { atoms: [id, id] }, { pieceOf: id }.
  setSelection: (selection) => setView({ selection }),
  // What is on the screen: the world as it is now, or the moment that is looked at.
  shown: () => ({ molecule: shownMolecule(), result: shownResult() }),
  // What it consists of, as the top bar says it.
  shownComposition: () => compositionShown(),
  // The molecule editor: edit (editmode.js); editFromTheWorld(): the pencil; editListed(key):
  // "Edit…" for a molecule of the list; edited(): what the editor has on the screen, or null.
  editFromTheWorld,
  editListed,
  edited: () => edited,
  renderer,
  selectOrbital,
  // Feeds a frame of the dynamics by hand (checks of the error path). `frame` itself is the
  // engine's method, as an agent calls it.
  feedFrame: (frame) => engine.onFrame(frame),
  edit,
  composition: () => compositionNow(),
  // the fragments the scene is in now: { fragmentOf, count }
  fragments: () => fragmentsNow(),
  // reset(): the "Reset" button, the world from time zero as it was set up; anew(): the
  // scene of the library from the start, a new world.
  md: { run: () => run.command('run'), pause: () => run.command('pause'), step: () => run.command('step'), reset: () => startAgain(), anew: () => { run.stop(); return recompute(); }, setSpeed: (speed) => timeControls.set('speed', speed) },
  // What the person does to the world: newWorld(key) and addToWorld(key) with a molecule
  // of the library; whatCanBeDone(): the rows of the "Do…" list now; chooseToDo(index):
  // takes a row; doAction(action): an action as the engine reads it, as the person's;
  // slide(which, value, from) and letGoOfSlider(): the sliders of two selected atoms.
  newWorld,
  addToWorld,
  // Saved experiments (saved.js): saveExperiment(name, { asNew, by }) keeps the world,
  // openSaved(id) opens one, openScenario(scenario) any scenario of the engine;
  // fileOfSaved(id): its file, { name, text }; importSaved(text, fileName): a file comes
  // in; removeSaved(id); savedExperiments(): what is kept, [{ id, scenario }].
  saveExperiment,
  openSaved,
  openScenario,
  // Shared links (share.js): linkToShare(kind) is the link of the world as it is, { link }
  // or { error }; kind: 'view', 'moment' or 'experiment'. openFromLink(scenario) opens what
  // a link held.
  linkToShare,
  openFromLink,
  fileOfSaved,
  importSaved,
  removeSaved,
  savedExperiments,
  whatCanBeDone: () => rowsToDo.map((row) => ({ text: row.text, doneTo: row.doneTo })),
  chooseToDo,
  doAction,
  slide,
  letGoOfSlider,
  names,
  // Field values on a flat cut (size x size, bottom row first) with the geometry needed to
  // recompute them elsewhere; null if the browser cannot read float pixels. field: 'psi',
  // 'rho', or 'esp' for the electrostatic potential as the shader sums it. at: where the cut
  // lies: 'view' (through the centre, facing the camera), 'three:0,1,2' (through three
  // atoms), 'along:0,1' (containing the bond), 'across:0,1' (across it, through its middle).
  sliceField(size = 96, field = view.cut.field, at = 'view') {
    const [kind, list] = at.split(':'), cam = cameraBasis(shownCamera), a = list?.split(',').map((k) => atomPosition(+k));
    const pl = kind === 'three' ? P.planeThroughThree(a[0], a[1], a[2], cam) : kind === 'along' ? P.planeAlongBond(a[0], a[1], cam)
      : kind === 'across' ? P.planeAcrossBond(a[0], a[1], cam) : P.planeFacingCamera(cam);
    const centre = P.planeCentre(pl), e2 = P.planeUp(pl), half = renderer.scene.planeRadius;
    const values = renderer.renderSlice(size, centre, pl.e1, e2, half, field, true);
    return values && { size, centre, e1: pl.e1, e2, half, field, values };
  },
  // renders one frame without wobble and returns it as a PNG data URL: the exact frame, or
  // with exact = false the one drawn from the orbital grid
  snapshot(exact = true) { resize(); render(0, exact); dirty = true; return canvas.toDataURL('image/png'); },
  // Median time of n full frames in ms, GPU work included: ms for a frame drawn from the
  // orbital grid (what is shown while the picture changes), exactMs for an exact one, gridMs
  // and orbGridMs for filling the body and the orbital grid.
  benchmark(n = 20) {
    const gl = renderer.gl, px = new Uint8Array(4);
    resize();
    const median = (exact) => {
      const times = [];
      render(0, exact); // the first frame of a kind builds its shader and fills its grid
      gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, px);
      for (let i = 0; i < n; i++) {
        const t = performance.now();
        render(0, exact);
        gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, px); // waits for the GPU
        times.push(performance.now() - t);
      }
      return times.sort((a, b) => a - b)[n >> 1];
    };
    const ms = median(false), exactMs = median(true);
    dirty = true;
    let orbGridMs = 0;
    if (renderer.orbGrid) {
      const t = performance.now();
      for (let i = 0; i < 5; i++) { renderer._fillOrbital(); gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, px); }
      orbGridMs = (performance.now() - t) / 5;
    }
    let gridMs = 0;
    if (renderer.bodyGrid) {
      const t = performance.now();
      for (let i = 0; i < 5; i++) { renderer._fillGrid(); gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, px); }
      gridMs = (performance.now() - t) / 5;
    }
    return { gridMs, orbGridMs, ms, exactMs, orbGrid: renderer.orbGrid, width: canvas.width, height: canvas.height, gpu: renderer.rendererName(), bodyGrid: renderer.bodyGrid, gridSize: renderer.grid.n };
  },
};

// The same functions, shown as tools to a browser agent that takes tools from the page
// (WebMCP, agent-webmcp.js). Most browsers do not yet: then this does nothing.
const listEngineTools = async () => (await engine.call(null, 'tools')).reply;
window.chemsim.webmcp = {
  // What was registered with this browser, once it is known.
  registered: registerTools(agent.api, listEngineTools),
  // Registers the tools with something else that takes them: for the checks.
  registerWith: (registrar) => registerTools(agent.api, listEngineTools, { name: 'given', registrar }),
};

await loadLibrary();
await learnActions();
await recompute();
// An address that shares a world (share.js): that world is the one the page begins with.
await openLinkOfTheAddress();
window.addEventListener('hashchange', () => openLinkOfTheAddress());
if (params.get('md') === 'run') run.command('run'); // test hook
// test hook: ?edit=1 opens the editor on the molecule of the scene, ?edit=new on a new one
if (params.get('edit') === 'new') edit.enter();
else if (params.has('edit')) await editFromTheWorld();
requestAnimationFrame(frame);
