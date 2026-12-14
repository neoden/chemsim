import { createEngineClient } from './workers/client.js';
import { FogRenderer, project, cameraBasis, turnCamera } from './render/fog.js';
import * as P from './plane.js';
import { drawSlice } from './slice2d.js';
import { drawEnergy } from './chart.js';
import { buildScene, translated, rotated, pieces, composition } from './scene.js';
import { createEditMode, savedMolecules } from './editmode.js';
import { EXPERIMENTS } from './experiments.js';
import { fixSigns, frontier, firstShown, overlapMatrix, followOrbitals } from './orbitals.js';
import { chargeSites, potentialScale, ESP_FIXED_SCALE } from './esp.js';
import { BOHR_ANGSTROM, HARTREE_EV, NUMBERS, VALENCE } from '../engine/src/units.js';
import { fromSMILES } from './smiles.js';
import { findCompound } from './pubchem.js';

const $ = (id) => document.getElementById(id);
const params = new URLSearchParams(location.search);
const canvas = $('view'), labels = $('labels'), statusEl = $('status');
const setStatus = (text, error = false) => { statusEl.textContent = text; statusEl.classList.toggle('error', error); };

const reduceMotion = window.matchMedia?.('(prefers-reduced-motion: reduce)').matches;

const state = {
  mol: params.get('mol') || 'h2o',
  second: params.get('second') || '', // key of the second molecule in the scene, or ''
  unpaired: 0, // number of unpaired electrons in the scene (set from the scene, changeable in the settings)
  experiment: null, // the chosen entry of EXPERIMENTS, until the molecules are changed by hand
  body: params.get('body') !== '0',
  // what is drawn: the selected orbital; 'esp', the electrostatic potential on the density
  // surface; 'equi', the surfaces where the potential is plus and minus equiVolts
  view: ['esp', 'equi'].includes(params.get('view')) ? params.get('view') : 'orbital',
  equiVolts: Math.max(0.1, Math.min(10, +params.get('ev') || 1)),
  espRange: params.get('scale') === 'own' ? 'own' : 'fixed', // the colours of the potential: on the scale that is the same for every molecule, or stretched to the scene's own
  espScale: 0.08, // Eh per unit charge at which the colours are full when stretched to the scene; set for every new scene
  wobble: params.has('wobble') ? params.get('wobble') === '1' : !reduceMotion,
  selected: -1,
  result: null,
  molecule: null, // the scene: see scene.js
  camera: { yaw: +(params.get('yaw') ?? 0.6), pitch: +(params.get('pitch') ?? 0.3), distance: 10 },
  // cutting plane: geometry (see plane.js) or null, and how it is shown
  plane: null,
  planeMode: params.get('pmode') === 'sheet' ? 'sheet' : 'knife',
  planeField: params.get('pfield') === 'rho' ? 'rho' : 'psi',
  mouse: 'camera', // what dragging does: 'camera', 'shift' or 'tilt' the plane
  picking: null, // { kind: 'three' | 'along' | 'across', atoms: [] } while atoms are being chosen
  // dynamics: settings, and the running session (null while the molecule is static)
  settings: {
    temperature: +(params.get('temp') ?? 300), // K, target of the thermostat
    thermostat: params.get('thermostat') !== '0',
    speed: params.has('speed') ? +params.get('speed') : 30, // fs of simulation per second; 0 = as fast as possible
    dt: +(params.get('dt') ?? 0.5), // fs
    tau: 100, // fs, coupling time of the thermostat
    etemp: 300, // K, electronic temperature
    wall: true, // the soft wall around the scene during dynamics
    wallRadius: null, // its radius set by hand, angstrom; null: by the size of the scene, see wallFor
  },
  // wallRadius: of the wall, bohr, also while it is switched off; wallCenter: its centre in the
  // world; extent: the radius the nuclei are drawn within; origin: the point of the world the
  // view is centred on (the world's coordinates never move: the view follows what is in it)
  md: null, // { session, running, wallRadius, wallCenter, origin, extent, planeRadius, time, steps, epot, ekin, etot, temperature, rate }
  frames: 0, // dynamics frames shown so far
};
let shownCamera = state.camera; // the camera of the last drawn frame, wobble included

let freshScene = false; // set when an experiment is chosen: its spin setting applies even if the molecules stay the same
let renderer, library, dirty = true, overlay = false, drag = null, last = 0, slow = 0, lastMolKey = null;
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
// a molecule in both lists, under the heading of its group; one that is there already is renamed
function listMolecule(m) {
  for (const select of [$('mol'), ...(m.optimized !== false ? [$('mol2')] : [])]) {
    const old = [...select.options].find((o) => o.value === m.key);
    if (old) { old.text = m.name; continue; }
    const name = m.group || 'Other';
    let group = [...select.querySelectorAll('optgroup')].find((g) => g.label === name);
    if (!group) { group = document.createElement('optgroup'); group.label = name; select.append(group); }
    group.append(new Option(m.name, m.key));
  }
}

async function loadLibrary() {
  const lib = await (await fetch(new URL('./library.json', import.meta.url))).json();
  // the library, then the molecules the user has made in the editor
  library = [...lib.molecules, ...savedMolecules()].map(withBohr);
  $('mol2').add(new Option('— none —', ''));
  library.forEach(listMolecule);
  if (!library.some((m) => m.key === state.mol)) state.mol = library[0].key;
  $('mol').value = state.mol;
  if (!library.some((m) => m.key === state.second)) state.second = '';
  $('mol2').value = state.second;
  // formulas as people write them, for the "now in the scene" line: taken from the library
  // names (their composition in the program's own order -> the text before the comma)
  for (const m of library) {
    if (m.custom) continue;
    const key = composition({ elements: m.elements, positions: m.bohr });
    if (!key.includes(' ')) FORMULAS[key] ??= m.name.split(',')[0].replace(/[⁺⁻]/g, '');
  }
  const list = $('experiment');
  list.add(new Option('— custom —', ''));
  const groups = new Map();
  for (const e of EXPERIMENTS) {
    if (!library.some((m) => m.key === e.first) || (e.second && !library.some((m) => m.key === e.second))) continue;
    if (!groups.has(e.group)) { const g = document.createElement('optgroup'); g.label = e.group; groups.set(e.group, g); list.append(g); }
    groups.get(e.group).append(new Option(e.title, e.key));
  }
}

// products that are not in the library, by the program's own composition string
const FORMULAS = {
  HO: 'OH', H: 'H', F: 'F', O: 'O', FHLi: 'LiF·H', H2LiO: 'Li·H₂O', CN: 'CN', O2: 'O₂', H5O2: 'H₅O₂', C2H5: 'C₂H₅', CH2N: 'HCNH', HO2: 'HO₂', H2O3: 'H₂O₃',
  FH2NaO: 'NaF·H₂O', FH2LiO: 'LiF·H₂O', CHNaO3: 'NaHCO₃', F2Li2: 'Li₂F₂', F2Na2: 'Na₂F₂', H2Li2: 'Li₂H₂', BFH3: 'BH₃F', CH3BO: 'BH₃CO', BF3H3N: 'BF₃NH₃',
  H3LiO: 'LiH·H₂O', H3NaO: 'NaH·H₂O', H4NaO2: 'NaOH·H₂O', CHLiO2: 'LiH·CO₂', Be2H4: 'Be₂H₄', C2H3O2: 'CH₃COO', CHO2: 'HCOO',
};
const SUB = '₀₁₂₃₄₅₆₇₈₉';
// 'H2O + H4N' -> 'H₂O + NH₄'
const pretty = (text) => text.split(' + ').map((part) => {
  const [, count, f] = part.match(/^(\d+ )?(.+)$/);
  return (count ? count.trim() + ' ' : '') + (FORMULAS[f] ?? f.replace(/\d/g, (d) => SUB[d]));
}).join(' + ');

const TWO_HINT = 'Two molecules: drag any nucleus to move its molecule (with Shift, to rotate it). While the dynamics runs, it stops until you let go. After a breakup each fragment moves separately.';
const sceneNote = () => {
  const e = state.experiment;
  if (e) return `${e.pull ?? e.todo} What should happen: ${e.expect}`;
  if (state.molecule.nFragments < 2) return state.molecule.note || '';
  return TWO_HINT;
};
const failure = (res) => (res.converged === false ? `The electronic problem did not converge: ${res.error}` : `Calculation error: ${res.error}`);

// builds the scene from the library and shows it: new molecule(s), view reset
async function recompute() {
  const scene = buildScene(library.find((m) => m.key === state.mol), library.find((m) => m.key === state.second));
  // a new scene starts with its own number of unpaired electrons; an experiment may ask for another
  if (freshScene || scene.key !== state.molecule?.key) state.unpaired = state.experiment?.unpaired ?? scene.unpaired;
  freshScene = false;
  setStatus('Calculating…');
  const res = await engine.compute({ numbers: scene.numbers, positions: scene.positions, charge: scene.charge, etemp: state.settings.etemp, unpaired: state.unpaired, forces: false });
  if (!res) return; // superseded by a newer request
  if (!res.ok) { setStatus(failure(res), true); return; }
  fixSigns(res);
  state.result = res;
  state.molecule = scene;
  try {
    renderer.setScene(Float32Array.from(scene.positions), res, { fragments: scene.fragments });
    refreshPotential(true);
    state.camera.distance = framing();
  } catch (e) {
    setStatus(e.message, true);
    return;
  }
  const { lumo } = frontier(res);
  const want = params.get('orb');
  state.selected = want === 'lumo' && lumo >= 0 ? lumo : want && !/^(homo|lumo)$/.test(want) ? Math.min(res.nmo - 1, Math.max(0, +want)) : firstShown(res);
  renderer.select(state.selected);
  if (scene.key !== lastMolKey) { lastMolKey = scene.key; setPlane(null); cancelPicking(); state.settings.wallRadius = null; } // a wall set by hand was for the other scene
  for (const el of document.querySelectorAll('.two-only')) el.hidden = scene.nFragments < 2;
  buildLabels();
  buildLevels();
  buildInfo();
  refreshView();
  setStatus(sceneNote());
  dirty = true;
  refreshPlane();
  refreshMd();
  if (!planeFromUrlDone) { planeFromUrlDone = true; planeFromUrl(); }
  resolveReady();
}

// the same scene with the nuclei somewhere else (dynamics, or moved by hand): orbitals keep
// their identity and sign, the camera stays where it is
function showMoved(positions, res) {
  state.selected = followOrbitals(state.result, res, overlapMatrix(res.shells, positions), state.selected);
  state.result = res;
  state.molecule = { ...state.molecule, positions };
  const md = state.md;
  renderer.setScene(Float32Array.from(positions), res, {
    fragments: state.molecule.fragments, planeRadius: md ? md.planeRadius : renderer.scene.planeRadius, extent: md?.extent,
  });
  renderer.select(state.selected);
  refreshPotential();
  updateLevels();
  refreshPlane();
  buildInfo();
  dirty = true;
  window.chemsim?.onShown?.(); // lets the checks look at every frame
}

// nuclei placed by hand while nothing is running
async function recomputeMoved(positions) {
  state.molecule = { ...state.molecule, positions };
  dirty = true;
  const m = state.molecule;
  const res = await engine.compute({ numbers: m.numbers, positions, charge: m.charge, etemp: state.settings.etemp, unpaired: state.unpaired, forces: false });
  if (!res) return;
  if (!res.ok) { setStatus(failure(res), true); return; }
  if (statusEl.classList.contains('error')) setStatus(sceneNote());
  showMoved(positions, res);
}

const fmt = (v, d) => v.toFixed(d).replace('-', '−');

function buildInfo() {
  const r = state.result, md = state.md;
  const { homo, lumo } = r ? frontier(r) : { homo: -1, lumo: -1 };
  const rows = !r ? [['Method', 'GFN2-xTB'], ['Total energy', '—']] : md ? [
    ['Time', `${md.time.toFixed(md.time < 100 ? 1 : 0)} fs`],
    ['Temperature', `${md.temperature.toFixed(0)} K`],
    ['E potential', `${fmt(md.epot, 5)} Eh`],
    ['E kinetic', `${fmt(md.ekin, 5)} Eh`],
    ['E total', `${fmt(md.etot, 5)} Eh`],
    ['Steps per second', md.running && md.rate ? md.rate.toFixed(0) : '—'],
  ] : [
    ['Method', 'GFN2-xTB'],
    ['Total energy', `${fmt(r.energy, 5)} Eh`],
  ];
  if (homo >= 0 && lumo >= 0) rows.push(['HOMO–LUMO gap', `${fmt((r.eps[lumo] - r.eps[homo]) * HARTREE_EV, 2)} eV`]);
  if (!md && r) {
    rows.push(['Basis functions', String(r.nao)]);
    rows.push(['Calculation time', `${r.ms < 10 ? r.ms.toFixed(1) : r.ms.toFixed(0)} ms`]);
  }
  rows.push(['Now in the scene', pretty(composition(state.molecule))]);
  if (state.unpaired) rows.push(['Unpaired e⁻', String(state.unpaired)]);
  const info = $('info');
  info.textContent = '';
  for (const [k, v] of rows) {
    const dt = document.createElement('dt'), dd = document.createElement('dd');
    dt.textContent = k; dd.textContent = v;
    info.append(dt, dd);
  }
}

// alpha: occupation by spin-up electrons alone, when the engine reports it
function occupationMark(occ, alpha) {
  if (occ > 1.999) return '●●';
  if (occ < 0.001) return '○○';
  if (Math.abs(occ - 1) < 0.005 && alpha > 0.995) return '↑○'; // one electron, unpaired
  return occ.toFixed(2); // fractional occupations are shown as they are
}

function buildLevels() {
  const r = state.result, { homo, lumo } = frontier(r), box = $('levels');
  box.textContent = '';
  for (let m = r.nmo - 1; m >= 0; m--) {
    const b = document.createElement('button');
    b.type = 'button';
    b.dataset.orbital = m;
    const e = document.createElement('span'), t = document.createElement('span');
    e.textContent = `${fmt(r.eps[m] * HARTREE_EV, 2)} eV`;
    t.className = 'tag';
    t.textContent = (m === homo ? 'HOMO ' : m === lumo ? 'LUMO ' : '') + occupationMark(r.occ[m], r.occAlpha?.[m]);
    b.append(e, t);
    b.addEventListener('click', () => selectOrbital(m));
    box.appendChild(b);
  }
  markLevels();
  box.querySelector('[aria-pressed="true"]')?.scrollIntoView({ block: 'center' });
}

// the same list with new numbers, without rebuilding it (every frame of the dynamics)
function updateLevels() {
  const r = state.result, box = $('levels');
  if (box.children.length !== r.nmo) return buildLevels();
  const { homo, lumo } = frontier(r);
  for (const b of box.children) {
    const m = +b.dataset.orbital;
    b.firstChild.textContent = `${fmt(r.eps[m] * HARTREE_EV, 2)} eV`;
    b.lastChild.textContent = (m === homo ? 'HOMO ' : m === lumo ? 'LUMO ' : '') + occupationMark(r.occ[m], r.occAlpha?.[m]);
  }
  markLevels();
}

function markLevels() {
  for (const b of $('levels').children) b.setAttribute('aria-pressed', String(+b.dataset.orbital === state.selected));
}

function selectOrbital(m) {
  state.selected = m;
  renderer.select(m);
  markLevels();
  refreshPlane();
  dirty = true;
}

// the potential at which the colours are full now
const espFull = () => (state.espRange === 'own' ? state.espScale : ESP_FIXED_SCALE);
// the camera distance that frames what is drawn
const framing = () => renderer.scene[{ esp: 'espDistance', equi: 'equiDistance' }[state.view] ?? 'distance'];

// The charges the potential is drawn from, for what is in the scene now: worked out when the
// potential is on the screen, or (rescale) for a new scene, which also sets the scale of the
// colours. The scale then stays while the nuclei of the scene move.
function refreshPotential(rescale = false) {
  if (!state.result || (!rescale && state.view === 'orbital')) return;
  const m = state.molecule, sites = chargeSites(m.numbers, m.positions, state.result);
  if (rescale) state.espScale = potentialScale(m.numbers, m.positions, sites);
  renderer.setPotential(sites);
  dirty = true;
}

// pushes what is drawn (orbital or potential) to its switch and to the legend
function refreshView() {
  const esp = state.view === 'esp', equi = state.view === 'equi';
  for (const b of $('view-mode').children) b.setAttribute('aria-pressed', String(b.dataset.v === state.view));
  $('body').disabled = esp || equi; // the surface of the cloud is drawn in place of the body
  $('legend-orbital').hidden = esp || equi;
  $('legend-esp').hidden = !esp;
  $('legend-equi').hidden = !equi;
  $('equi-field').hidden = !equi;
  // the slider runs from 0.1 to 10 V, evenly in the logarithm
  const ev = state.equiVolts, shown = ev.toFixed(ev < 1 ? 2 : 1);
  $('equi-value').value = Math.round(50 * Math.log10(ev / 0.1));
  $('equi-out').textContent = `±${shown} V`;
  $('equi-neg').textContent = `−${shown} V`;
  $('equi-pos').textContent = `+${shown} V`;
  $('esp-range-field').hidden = !esp;
  for (const b of $('esp-range').children) b.setAttribute('aria-pressed', String(b.dataset.v === state.espRange));
  const volts = espFull() * HARTREE_EV;
  $('esp-min').textContent = `−${volts.toFixed(volts < 1 ? 2 : 1)} V`;
  $('esp-max').textContent = `+${volts.toFixed(volts < 1 ? 2 : 1)} V`;
  dirty = true;
}

// ---- cutting plane
let planeFromUrlDone = false;
const atomPosition = (k) => Array.from(state.molecule.positions.subarray(3 * k, 3 * k + 3));

// pushes the plane state to the renderer, the controls and the flat plot
function refreshPlane() {
  const pl = state.plane;
  renderer.setPlane(pl && { normal: pl.normal, d: P.planeOffset(pl), mode: state.planeMode, field: state.planeField });
  $('plane-on').checked = !!pl;
  $('plane-controls').hidden = !pl;
  $('slice-box').hidden = !pl;
  for (const [id, value] of [['plane-mode', state.planeMode], ['plane-field', state.planeField], ['plane-mouse', state.mouse], ['plane-snap', state.picking?.kind]])
    for (const b of $(id).children) b.setAttribute('aria-pressed', String(b.dataset.v === value));
  canvas.classList.toggle('picking', !!state.picking);
  if (pl && state.result) drawSlice($('slice'), $('slice-caption'), renderer, pl, state.planeField, state.molecule);
  dirty = true;
}

function setPlane(pl) {
  state.plane = pl;
  if (!pl) state.mouse = 'camera';
  refreshPlane();
}

// keep the plane inside the drawn disc
function movePlane(pl) {
  const limit = renderer.scene.planeRadius - 0.5, off = P.planeOffset(pl);
  setPlane(Math.abs(off) > limit ? P.shifted(pl, Math.sign(off) * limit - off) : pl);
}

const SNAP = {
  three: { need: 3, hint: 'Pick three atoms', make: (a, cam) => P.planeThroughThree(a[0], a[1], a[2], cam) },
  along: { need: 2, hint: 'Pick two atoms: the plane will run along the bond between them', make: (a, cam) => P.planeAlongBond(a[0], a[1], cam) },
  across: { need: 2, hint: 'Pick two atoms: the plane will stand across the bond between them', make: (a, cam) => P.planeAcrossBond(a[0], a[1], cam) },
};

function markPicked() {
  for (let k = 0; k < labels.children.length; k++) labels.children[k].classList.toggle('picked', !!state.picking?.atoms.includes(k));
}

function startPicking(kind) {
  if (state.molecule.elements.length < SNAP[kind].need) { setStatus('This molecule does not have enough atoms for this snap.', true); return; }
  state.picking = { kind, atoms: [] };
  setStatus(`${SNAP[kind].hint}. Click the nuclei (0 of ${SNAP[kind].need}).`);
  markPicked();
  refreshPlane();
}

function cancelPicking() {
  if (!state.picking) return;
  state.picking = null;
  markPicked();
}

function snapTo(kind, atoms) {
  const pl = SNAP[kind].make(atoms.map(atomPosition), cameraBasis(shownCamera));
  if (!pl) { setStatus('These three atoms lie on one line, so no plane through them is defined.', true); return false; }
  setPlane(pl);
  return true;
}

function pickAtom(k) {
  const pk = state.picking;
  if (pk.atoms.includes(k)) return;
  pk.atoms.push(k);
  markPicked();
  if (pk.atoms.length < SNAP[pk.kind].need) {
    setStatus(`${SNAP[pk.kind].hint}. Click the nuclei (${pk.atoms.length} of ${SNAP[pk.kind].need}).`);
    return;
  }
  state.picking = null;
  markPicked();
  if (snapTo(pk.kind, pk.atoms)) setStatus(sceneNote());
  else refreshPlane();
}

// nearest nucleus to a point of the canvas (CSS pixels), within `radius` px
function atomAt(x, y, radius = 28) {
  const w = canvas.clientWidth, h = canvas.clientHeight;
  let best = -1, bestD = radius;
  for (let k = 0; k < state.molecule.elements.length; k++) {
    const [px, py] = project(atomPosition(k), shownCamera, w, h), d = Math.hypot(px - x, py - y);
    if (d < bestD) { bestD = d; best = k; }
  }
  return best;
}

// test hook: ?plane=three:0,1,2 | along:0,1 | across:0,1 | view  and  &poffset=<angstrom>
function planeFromUrl() {
  const spec = params.get('plane');
  if (!spec) return;
  const [kind, list] = spec.split(':');
  if (kind === 'view') setPlane(P.planeFacingCamera(cameraBasis(shownCamera)));
  else if (SNAP[kind]) snapTo(kind, list.split(',').map(Number));
  if (state.plane && params.has('poffset')) movePlane(P.shifted(state.plane, +params.get('poffset') / BOHR_ANGSTROM));
}

function buildLabels() {
  labels.textContent = '';
  for (const el of state.molecule.elements) {
    const s = document.createElement('span');
    s.textContent = el;
    labels.appendChild(s);
  }
}

function placeLabels(camera) {
  const w = canvas.clientWidth, h = canvas.clientHeight, p = state.molecule.positions;
  const ox = canvas.offsetLeft, oy = canvas.offsetTop;
  for (let k = 0; k < labels.children.length; k++) {
    const [x, y] = project(p.subarray(3 * k, 3 * k + 3), camera, w, h);
    labels.children[k].style.transform = `translate(${(ox + x + 7).toFixed(1)}px,${(oy + y - 19).toFixed(1)}px)`;
  }
}

function resize() {
  const w = Math.max(1, Math.round(canvas.clientWidth * scale)), h = Math.max(1, Math.round(canvas.clientHeight * scale));
  if (canvas.width !== w || canvas.height !== h) { canvas.width = w; canvas.height = h; dirty = true; }
}

// exact: the orbital evaluated at every ray step rather than read from its grid (see fog.js)
function render(ts, exact = false) {
  const wob = state.wobble && !drag && !edit.active;
  const camera = wob ? turnCamera(state.camera, 0.22 * Math.sin(ts * 0.0008), 0) : { ...state.camera };
  if (state.result && !(edit.active && !edit.cloud)) renderer.draw(camera, { body: state.body, exact, view: state.view, espScale: state.view === 'equi' ? state.equiVolts / HARTREE_EV : espFull() }); else renderer.clear();
  placeLabels(camera);
  shownCamera = camera;
  if (edit.active) edit.draw(camera);
  // the wall: a sphere, which is (nearly) a circle on the screen. Shown while there is a run
  // for it to act in, or while its setting is in sight. Before a run it stands about the
  // centre of the scene; in a run, where it is in the world.
  {
    const md = state.md, R = state.settings.wall && state.result && !edit.active && (md || $('md-settings').open) ? (md ? md.wallRadius : wallFor(state.molecule.positions)) : 0;
    const at = wallInView(), ro = cameraBasis(camera).ro;
    const D = Math.hypot(at[0] - ro[0], at[1] - ro[1], at[2] - ro[2]), w = canvas.clientWidth, h = canvas.clientHeight, c = $('wall-ring').firstElementChild;
    const [x, y] = project(at, camera, w, h);
    c.setAttribute('r', R && D > 1.02 * R ? 2.3 * h / 2 * R / Math.sqrt(D * D - R * R) : 0);
    c.setAttribute('cx', canvas.offsetLeft + x);
    c.setAttribute('cy', canvas.offsetTop + y);
  }
}

function frame(ts) {
  resize();
  if (cameraTick(ts)) dirty = true;
  const wob = state.wobble && !drag && !edit.active;
  // frames that follow one another: the wobble, the view being turned by hand, the editor at work
  const live = wob || (dirty && (drag || edit.active));
  if ((state.result || edit.active) && (dirty || wob)) {
    // if continuous rendering is too slow (under some 28 frames a second), lower the resolution
    if (live && last) { slow = ts - last > 36 ? slow + 1 : 0; if (slow > 6 && scale > 0.55) { scale *= 0.8; slow = 0; resize(); } }
    last = live ? ts : 0;
    render(ts);
    dirty = false;
    overlay = false;
    drawnAt = ts;
    refined = !renderer.orbGrid || state.view !== 'orbital'; // without the grid the frame is exact already; the potential has no exact frame
  } else if (!refined && !drag && !state.md?.running && ts - drawnAt > STILL_MS) {
    // nothing has changed for a while: the same frame once more, exactly
    last = 0;
    render(ts, true);
    refined = true;
    overlay = false;
  } else {
    last = 0;
    // the editor's skeleton alone (the cursor moved over an atom): the cloud is not redrawn for that
    if (overlay && edit.active) edit.draw(shownCamera);
    overlay = false;
  }
  requestAnimationFrame(frame);
}

// ---- dynamics
const speedFromSlider = (v) => (v >= 100 ? 0 : Math.round(2 * 10 ** (3 * v / 100))); // 2 … 2000 fs/s, then "max"
const sliderFromSpeed = (fs) => (fs <= 0 ? 100 : Math.round(100 * Math.log10(fs / 2) / 3));
const mdParams = () => ({ dt: state.settings.dt, thermostat: state.settings.thermostat, temperature: state.settings.temperature, tau: state.settings.tau });
let sessions = 0;

// pushes the dynamics state to its controls
function refreshMd() {
  const st = state.settings, md = state.md;
  $('md-run').textContent = md?.running ? '⏸ Pause' : '▶ Start';
  $('md-run').setAttribute('aria-pressed', String(!!md?.running));
  $('md-reset').disabled = !md;
  $('md-chart').hidden = !md;
  $('md-temp').value = st.temperature;
  $('md-temp-out').textContent = `${st.temperature} K`;
  $('md-speed').value = sliderFromSpeed(st.speed);
  $('md-speed-out').textContent = st.speed > 0 ? `${st.speed} fs/s` : 'max';
  $('md-thermo').checked = st.thermostat;
  $('md-dt').value = st.dt; $('md-tau').value = st.tau; $('md-etemp').value = st.etemp;
  $('md-wall').checked = st.wall;
  $('md-wall-r').disabled = !st.wall;
  if (state.molecule) $('md-wall-r').value = ((md ? md.wallRadius : wallFor(state.molecule.positions)) * BOHR_ANGSTROM).toFixed(1);
  // unpaired electrons: only the values of the right parity make sense
  const pick = $('unpaired'), n = state.molecule?.electrons ?? 0;
  pick.textContent = '';
  for (let u = n % 2; u <= Math.min(n, 6); u += 2) pick.add(new Option(u === 0 ? '0 — all paired' : String(u), u));
  pick.value = state.unpaired;
}

// how far from a point the farthest nucleus is, bohr (positions and point as the view has them)
function farthest(p, c = [0, 0, 0]) {
  let mr = 0;
  for (let k = 0; k < p.length; k += 3) mr = Math.max(mr, Math.hypot(p[k] - c[0], p[k + 1] - c[1], p[k + 2] - c[2]));
  return mr;
}
// where the wall's centre is in the view: in a run it stays in the world while the view follows the nuclei
const wallInView = () => (state.md ? state.md.wallCenter.map((v, k) => v - state.md.origin[k]) : [0, 0, 0]);
// The radius of the soft wall for nuclei at p, bohr: the one set by hand, but not inside the
// nuclei; otherwise just inside what the camera frames for the molecule at rest.
function wallFor(p) {
  const set = state.settings.wallRadius;
  const far = farthest(p, wallInView());
  return set ? Math.max(set / BOHR_ANGSTROM, far + 0.5) : far + 2.5;
}
// what the dynamics is told: the wall in the world's coordinates, or none
const wallSent = () => (state.settings.wall ? { center: state.md.wallCenter, radius: state.md.wallRadius } : null);
// the wall of the running session has changed: tell the dynamics, keep the drawn region around it
function wallChanged() {
  const md = state.md;
  if (md) {
    if (state.settings.wall) md.extent = md.wallRadius + 1;
    engine.md('set', { session: md.session, wall: wallSent() });
  }
  refreshMd();
  dirty = true;
}
// Without the wall a piece that comes off flies away for good. The view glides after what is
// left (see viewOf), the camera is not touched, and a piece that is DROP bohr from everything
// else is taken out of the run.
const DROP = 10 / BOHR_ANGSTROM;
function followPieces(f) {
  const md = state.md;
  md.extent = Math.max(md.extent, 1.3 * (farthest(f.positions) + 1)); // only the region that is drawn; the zoom stays
  if (md.dropping || md.keepAll || !f.result?.coeff) return;
  const m = state.molecule, n = m.numbers.length, p = f.positions, parts = pieces({ ...m, positions: p });
  if (parts.count < 2) return;
  // pieces closer than DROP to one another stay together; the largest such group is what is kept
  const group = Array.from({ length: parts.count }, (_, k) => k);
  const find = (k) => (group[k] === k ? k : (group[k] = find(group[k])));
  for (let i = 0; i < n; i++) for (let j = 0; j < i; j++) {
    if (parts.piece[i] !== parts.piece[j] && Math.hypot(p[3 * i] - p[3 * j], p[3 * i + 1] - p[3 * j + 1], p[3 * i + 2] - p[3 * j + 2]) < DROP) group[find(parts.piece[i])] = find(parts.piece[j]);
  }
  const size = new Map();
  for (let i = 0; i < n; i++) size.set(find(parts.piece[i]), (size.get(find(parts.piece[i])) ?? 0) + 1);
  if (size.size < 2) return;
  const best = [...size].reduce((a, b) => (b[1] > a[1] ? b : a))[0]; // of equal ones, the one with the first atom
  const keep = [], gone = [];
  for (let i = 0; i < n; i++) (find(parts.piece[i]) === best ? keep : gone).push(i);
  // The charge that leaves: the electrons the engine counts on those atoms, to a whole number.
  // The unpaired electrons that stay: the spin the orbitals put on the atoms kept, to the
  // nearest number of the right parity.
  const r = f.result, charge = m.charge - Math.round(gone.reduce((q, i) => q + r.charges[i], 0));
  const electrons = keep.reduce((e, i) => e + VALENCE[m.numbers[i]], 0) - charge;
  let spin = 0;
  if (state.unpaired) {
    const S = overlapMatrix(r.shells, p), stays = new Uint8Array(n), atomOf = [];
    for (const i of keep) stays[i] = 1;
    for (const sh of r.shells) for (let k = 0; k < 2 * sh.l + 1; k++) atomOf.push(sh.atom);
    for (let o = 0; o < r.nmo; o++) {
      const w = 2 * r.occAlpha[o] - r.occ[o];
      if (Math.abs(w) < 1e-9) continue;
      for (let i = 0; i < r.nao; i++) {
        if (!stays[atomOf[i]]) continue;
        let t = 0;
        for (let j = 0; j < r.nao; j++) t += S[i * r.nao + j] * r.coeff[o * r.nao + j];
        spin += w * r.coeff[o * r.nao + i] * t;
      }
    }
  }
  let unpaired = electrons % 2;
  while (unpaired + 2 <= electrons && Math.abs(unpaired + 2 - Math.abs(spin)) < Math.abs(unpaired - Math.abs(spin))) unpaired += 2;
  md.dropping = pretty(composition({ elements: gone.map((i) => m.elements[i]), positions: Float64Array.from(gone.flatMap((i) => [p[3 * i], p[3 * i + 1], p[3 * i + 2]])) }));
  engine.md('drop', { session: md.session, keep, charge, unpaired });
}

// the worker has left out what flew away: the scene is now the atoms f.kept
function applyDrop(f) {
  const m = state.molecule, md = state.md, keep = f.kept, fragments = Uint8Array.from(keep, (i) => m.fragments[i]);
  const two = fragments.includes(0) && fragments.includes(1), numbers = keep.map((i) => m.numbers[i]);
  state.molecule = {
    ...m, elements: keep.map((i) => m.elements[i]), numbers, positions: f.positions, charge: f.charge,
    fragments: two ? fragments : new Uint8Array(keep.length), nFragments: two ? 2 : 1, parts: two ? m.parts : [m.parts?.[fragments[0]] ?? 'molecule'],
    electrons: numbers.reduce((e, z) => e + VALENCE[z], 0) - f.charge,
  };
  state.unpaired = f.unpaired;
  if (cam.focus?.groups) setFocus(null); // the atoms it followed are numbered anew
  state.result = null; // the orbitals of the smaller scene are new ones
  for (const k of ['t', 'etot', 'epot']) md.history[k] = []; // its energy is another energy
  cancelPicking();
  drag = null;
  buildLabels();
  for (const el of document.querySelectorAll('.two-only')) el.hidden = !two;
  setStatus(`${md.dropping} has flown 10 Å away from the rest and is taken out of the scene. “Reset” brings everything back.`);
  md.dropping = null;
}

// An agent has added or removed atoms: the scene is now what the world has, in its order, so
// that the indices the page uses (a molecule moved by hand, a piece left out) are the world's.
// Two fragments are drawn in two colours where they overlap; one, or more than two, in one.
function applyScene(f) {
  const sc = f.scene, m = state.molecule, md = state.md, n = sc.ids.length;
  const index = new Map(sc.ids.map((id, i) => [id, i])), frag = new Int32Array(n).fill(-1);
  const live = sc.fragments.filter((fr) => fr.atoms.some((id) => index.has(id)));
  live.forEach((fr, k) => { for (const id of fr.atoms) if (index.has(id) && frag[index.get(id)] < 0) frag[index.get(id)] = k; });
  const two = live.length === 2, numbers = sc.elements.map((el) => NUMBERS[el]);
  state.molecule = {
    ...m, elements: [...sc.elements], numbers, positions: f.positions, charge: sc.charge,
    fragments: two ? Uint8Array.from(frag, (k) => (k === 1 ? 1 : 0)) : new Uint8Array(n), nFragments: two ? 2 : 1, parts: live.map((fr) => fr.name),
    electrons: numbers.reduce((e, z) => e + VALENCE[z], 0) - sc.charge,
  };
  state.unpaired = sc.unpaired;
  if (cam.focus?.groups) setFocus(null); // the atoms it followed are numbered anew
  state.result = null; // the orbitals of another set of atoms are new ones
  for (const k of ['t', 'etot', 'epot']) md.history[k] = []; // its energy is another energy
  cancelPicking();
  drag = null;
  buildLabels();
  for (const el of document.querySelectorAll('.two-only')) el.hidden = !two;
  md.extent = Math.max(md.extent, 1.3 * (farthest(f.positions) + 1));
}

// The world of a run starts with the scene as it is: its coordinates are the scene's, about the
// centre, and that is where the view looks and the wall stands.
function mdStart() {
  const m = state.molecule, p = m.positions, wallRadius = wallFor(p);
  state.md = {
    session: ++sessions, running: false, wallRadius, wallCenter: [0, 0, 0], origin: [0, 0, 0], extent: wallRadius + 1, planeRadius: renderer.scene.planeRadius,
    time: 0, steps: 0, epot: state.result.energy, ekin: 0, etot: state.result.energy, temperature: 0, rate: 0,
    history: { t: [], etot: [], epot: [] },
  };
  engine.md('init', {
    session: state.md.session, numbers: m.numbers, positions: p, charge: m.charge, unpaired: state.unpaired,
    fragments: Array.from(m.fragments), names: m.parts ?? ['molecule'],
    etemp: state.settings.etemp, params: mdParams(), speed: state.settings.speed, wall: wallSent(),
    seed: params.has('seed') ? +params.get('seed') : (Math.random() * 2 ** 31) | 0,
  });
}

// The positions of a frame as the view has them: less the point it looks at, the middle of the
// nuclei, approached gradually so that a jump (a piece left out, a molecule moved by hand)
// becomes a glide. While a molecule is being dragged the point stays, so that the picture
// does not slide away under the cursor. The wall stays where it is in the world and is drawn
// where it is.
function viewOf(world) {
  const md = state.md, n = world.length / 3, target = [0, 0, 0];
  if (drag?.mode === 'move' || drag?.mode === 'turn') return Float64Array.from(world, (v, k) => v - md.origin[k % 3]);
  for (let k = 0; k < world.length; k++) target[k % 3] += world[k] / n;
  md.origin = md.origin.map((v, k) => (Math.abs(target[k] - v) < 1e-3 ? target[k] : v + 0.08 * (target[k] - v)));
  return Float64Array.from(world, (v, k) => v - md.origin[k % 3]);
}


// run, pause and step are numbered: a frame tells whether the run goes on only once it
// answers the last of them (frames made before it are still on their way)
function mdCommand(cmd, data = {}) {
  if (!state.md) mdStart();
  const md = state.md, clock = cmd === 'run' || cmd === 'pause' || cmd === 'step';
  if (clock) md.seq = (md.seq ?? 0) + 1;
  engine.md(cmd, { session: md.session, ...(clock ? { seq: md.seq } : {}), ...data });
  if (clock) { md.running = cmd === 'run'; setStatus(sceneNote()); refreshMd(); }
}

function mdStop() {
  if (!state.md) return;
  engine.md('stop', { session: state.md.session });
  state.md = null;
  wake(null); // an agent waiting for this run waits no more
  releaseCamera(true); // the view looks at the middle of the scene again
}

engine.onFrame = (f) => {
  const md = state.md;
  if (f.fatal) { setStatus(f.error, true); if (md) md.running = false; refreshMd(); return; }
  if (!md || f.session !== md.session) return;
  // a frame made before the last run, pause or step does not say whether the run goes on
  const running = f.error || f.seq === (md.seq ?? 0) ? f.running : md.running, changed = running !== md.running;
  md.running = running;
  if (f.error) {
    if (md.dropping) { md.dropping = null; md.keepAll = true; } // what is left cannot be solved alone: nothing is taken out in this run
    setStatus(f.converged === false
      ? `The electronic problem did not converge (${f.error}). The dynamics has been stopped: it cannot go on with unconverged forces. This usually means that atoms came too close together or that an occupied and an empty level have almost the same energy. Raise the electronic temperature under “Settings” (to 1500–3000 K, say) and press “Start” again, or press “Reset”.`
      : `Calculation error: ${f.error}. The dynamics has been stopped.`, true);
    refreshMd();
    return;
  }
  if (f.positions) f.positions = viewOf(f.positions);
  if (f.kept) applyDrop(f);
  if (f.scene) applyScene(f);
  Object.assign(md, { time: f.time, steps: f.steps, epot: f.epot, ekin: f.ekin, etot: f.etot, temperature: f.temperature, rate: f.rate });
  const hist = md.history;
  if (!hist.t.length || f.time > hist.t[hist.t.length - 1]) {
    hist.t.push(f.time); hist.etot.push(f.etot); hist.epot.push(f.epot);
    if (hist.t.length > 1500) for (const k of ['t', 'etot', 'epot']) hist[k] = hist[k].filter((_, i) => i % 2 === 0); // keep it light
  }
  drawEnergy($('md-chart'), hist);
  if (!state.settings.wall) followPieces(f);
  if (f.result?.coeff) { f.result.ms = 0; showMoved(f.positions, f.result); }
  if (f.kept || f.scene) { selectOrbital(firstShown(state.result)); refreshMd(); }
  buildInfo();
  if (changed) refreshMd();
  state.frames++;
  dirty = true;
};

// ---- controls
const leaveExperiment = () => {
  // settings an experiment asked for do not outlive it
  if (state.experiment) Object.assign(state.settings, { etemp: 300, temperature: 300 });
  state.experiment = null;
  $('experiment').value = '';
};
$('mol').addEventListener('change', (e) => { state.mol = e.target.value; params.delete('orb'); leaveExperiment(); mdStop(); recompute(); });
$('mol2').addEventListener('change', (e) => { state.second = e.target.value; params.delete('orb'); leaveExperiment(); mdStop(); recompute(); });
// an experiment sets the molecules and everything the run needs
function startExperiment(key) {
  const e = EXPERIMENTS.find((x) => x.key === key);
  state.experiment = e ?? null;
  $('experiment').value = e ? key : '';
  if (!e) { setStatus(sceneNote()); return; }
  state.mol = e.first; state.second = e.second || '';
  $('mol').value = state.mol; $('mol2').value = state.second;
  Object.assign(state.settings, { temperature: e.temperature ?? 300, etemp: e.etemp ?? 300, speed: e.speed ?? 60, thermostat: true });
  freshScene = true; // the scene's (or the experiment's) number of unpaired electrons is taken afresh
  params.delete('orb');
  mdStop();
  return recompute();
}
$('experiment').addEventListener('change', (e) => startExperiment(e.target.value));
$('body').checked = state.body;
$('wobble').checked = state.wobble;
$('body').addEventListener('change', (e) => { state.body = e.target.checked; dirty = true; });
$('wobble').addEventListener('change', (e) => { state.wobble = e.target.checked; dirty = true; });
for (const b of $('view-mode').children) b.addEventListener('click', () => {
  if (b.dataset.v === state.view) return;
  state.view = b.dataset.v; // the camera stays where it is: the views are compared at one zoom
  refreshPotential();
  refreshView();
});
$('equi-value').addEventListener('input', (e) => { state.equiVolts = 0.1 * 10 ** (+e.target.value / 50); refreshView(); });
for (const b of $('esp-range').children) b.addEventListener('click', () => { state.espRange = b.dataset.v; refreshView(); });
$('about-open').addEventListener('click', () => $('about').showModal());

$('md-run').addEventListener('click', () => mdCommand(state.md?.running ? 'pause' : 'run'));
$('md-step').addEventListener('click', () => mdCommand('step'));
$('md-reset').addEventListener('click', () => { mdStop(); recompute(); });
const setting = (id, key, read, apply) => $(id).addEventListener('input', (e) => {
  const v = read(e.target);
  if (typeof v === 'number' && !Number.isFinite(v)) return;
  state.settings[key] = v;
  refreshMd();
  apply?.();
});
const sendParams = () => { if (state.md) engine.md('set', { session: state.md.session, params: mdParams() }); };
setting('md-temp', 'temperature', (t) => +t.value, sendParams);
setting('md-thermo', 'thermostat', (t) => t.checked, sendParams);
setting('md-speed', 'speed', (t) => speedFromSlider(+t.value), () => { if (state.md) engine.md('set', { session: state.md.session, speed: state.settings.speed }); });
for (const [id, key, lo, hi] of [['md-dt', 'dt', 0.05, 2], ['md-tau', 'tau', 5, 5000], ['md-etemp', 'etemp', 0, 30000]]) {
  $(id).addEventListener('change', (e) => {
    const v = Math.max(lo, Math.min(hi, +e.target.value || state.settings[key]));
    state.settings[key] = v;
    refreshMd();
    if (key !== 'etemp') return sendParams();
    // the electronic temperature also changes the static picture
    if (state.md) engine.md('set', { session: state.md.session, etemp: v }); else recompute();
  });
}

$('md-wall').addEventListener('change', (e) => {
  state.settings.wall = e.target.checked;
  // put back about where the view looks, around pieces that have gone far: the wall must not
  // slam them inwards
  if (state.md && state.settings.wall) {
    state.md.wallCenter = [...state.md.origin];
    state.md.wallRadius = Math.max(state.md.wallRadius, farthest(state.molecule.positions) + 2.5);
  }
  wallChanged();
});
$('md-wall-r').addEventListener('change', (e) => {
  const v = +e.target.value;
  if (Number.isFinite(v) && v > 0) {
    state.settings.wallRadius = Math.min(30, v);
    if (state.md) state.md.wallRadius = wallFor(state.molecule.positions);
    // a wall asked for is a wall to be seen: the camera backs away until its circle is in the picture
    const R = state.md ? state.md.wallRadius : wallFor(state.molecule.positions);
    state.camera.distance = Math.max(state.camera.distance, 2.6 * R);
  }
  wallChanged();
});
$('md-settings').addEventListener('toggle', () => { dirty = true; }); // the wall is shown while the settings are open

$('unpaired').addEventListener('change', (e) => {
  state.unpaired = +e.target.value;
  // the running session goes on with the new spin state, from the same nuclei
  if (state.md) engine.md('set', { session: state.md.session, unpaired: state.unpaired });
  else recomputeMoved(state.molecule.positions);
  buildInfo();
});

$('plane-on').addEventListener('change', (e) => {
  cancelPicking();
  setPlane(e.target.checked ? P.planeFacingCamera(cameraBasis(shownCamera)) : null);
  setStatus(sceneNote());
});
const segmented = (id, onPick) => { for (const b of $(id).children) b.addEventListener('click', () => onPick(b.dataset.v)); };
segmented('plane-mode', (v) => { state.planeMode = v; refreshPlane(); });
segmented('plane-field', (v) => { state.planeField = v; refreshPlane(); });
segmented('plane-mouse', (v) => { state.mouse = v; refreshPlane(); });
segmented('plane-snap', (v) => {
  if (state.picking?.kind === v) { cancelPicking(); setStatus(sceneNote()); refreshPlane(); } else startPicking(v);
});
$('plane-flip').addEventListener('click', () => setPlane(P.flipped(state.plane)));
$('plane-reset').addEventListener('click', () => { cancelPicking(); setPlane(P.planeFacingCamera(cameraBasis(shownCamera))); });
window.addEventListener('keydown', (e) => {
  if (e.key === 'Escape' && state.picking) { cancelPicking(); setStatus(sceneNote()); refreshPlane(); }
});
new ResizeObserver(() => { if (state.plane && state.result) refreshPlane(); }).observe($('slice'));

// ---- the molecule editor (editmode.js): what it needs from the page
let shows = 0;
// The molecule under the editor's hands, with the cloud the engine gives for it (or the one
// that came with a relaxation frame). The camera stays where it is and only backs off when
// the molecule outgrows the view. A structure the engine cannot solve is shown without a
// cloud: the skeleton alone. Resolves with true when the cloud is up to date.
async function showEdited(scene, { result, follow } = {}) {
  const seq = ++shows, n = scene.electrons;
  if ((state.unpaired - n) % 2 !== 0 || state.unpaired > n) state.unpaired = n % 2;
  state.molecule = scene;
  buildLabels();
  dirty = true;
  let res = result;
  if (!res) {
    res = await engine.compute({ numbers: scene.numbers, positions: scene.positions, charge: scene.charge, etemp: state.settings.etemp, unpaired: state.unpaired, forces: false });
    if (!res || seq !== shows) return false; // a newer state is on its way
    if (!res.ok) {
      state.result = null;
      $('levels').textContent = '';
      buildInfo();
      refreshMd();
      setStatus(`${failure(res)}. The cloud is hidden until the structure can be calculated; the structure itself can still be edited.`, true);
      dirty = true;
      return false;
    }
  }
  const prev = state.result, same = follow && prev && prev.nao === res.nao && prev.nmo === res.nmo;
  if (same) state.selected = followOrbitals(prev, res, overlapMatrix(res.shells, scene.positions), state.selected);
  else { fixSigns(res); state.selected = firstShown(res); }
  state.result = res;
  try {
    renderer.setScene(Float32Array.from(scene.positions), res);
    // a molecule being built gets its scale anew whenever its atoms change, not while they only move
    refreshPotential(!same);
    if (!same) refreshView();
    if (framing() > state.camera.distance) state.camera.distance = framing();
  } catch (e) {
    setStatus(e.message, true);
    return false;
  }
  renderer.select(state.selected);
  if (same) updateLevels(); else buildLevels();
  buildInfo();
  refreshMd();
  dirty = true;
  return true;
}

const EDIT_LOCKS = '.bar .field, #edit-open, #edit-new, #find-open, #md-panel, #plane-panel';
const edit = createEditMode({
  state, canvas, engine, setStatus, turnView,
  show: showEdited,
  camera: () => shownCamera,
  // everything, or (cloud: false) only the skeleton over a cloud that has not changed
  redraw: ({ cloud = true } = {}) => { if (cloud) dirty = true; else overlay = true; },
  unproject: (x, y, depth) => unproject(x, y, depth),
  library: () => library,
  name: (scene) => pretty(composition(scene)),
  barHeight: (h) => { statusEl.style.top = h ? `${h + 20}px` : ''; },
  // everything that works on a finished scene stands still while the molecule is being made
  enter() {
    mdStop();
    leaveExperiment();
    cancelPicking();
    setPlane(null);
    for (const el of document.querySelectorAll(EDIT_LOCKS)) el.inert = true;
    for (const el of document.querySelectorAll('.two-only')) el.hidden = true;
    $('stage').classList.add('editing');
  },
  // back to an ordinary scene: the molecule with this key, or the one that was there before
  leave(key) {
    $('stage').classList.remove('editing');
    shows++;
    if (key) { state.mol = key; state.second = ''; }
    if (!library.some((m) => m.key === state.mol)) state.mol = library[0].key;
    if (!library.some((m) => m.key === state.second)) state.second = '';
    $('mol').value = state.mol; $('mol2').value = state.second;
    params.delete('orb');
    // the controls come back once the scene they work on is there
    const unlock = () => { for (const el of document.querySelectorAll(EDIT_LOCKS)) el.inert = false; };
    return recompute().then(unlock, unlock);
  },
  addMolecule(entry) {
    const m = withBohr(entry), k = library.findIndex((x) => x.key === m.key);
    if (k >= 0) library[k] = m; else library.push(m);
    listMolecule(m);
  },
  removeMolecule(key) {
    library = library.filter((m) => m.key !== key);
    for (const select of [$('mol'), $('mol2')]) {
      const o = [...select.options].find((x) => x.value === key), group = o?.parentElement;
      o?.remove();
      if (group?.tagName === 'OPTGROUP' && !group.children.length) group.remove();
    }
  },
});

// ---- mouse on the canvas: rotate the view, move the cutting plane, pick nuclei, and move or
// turn a molecule by one of its nuclei
const local = (e) => { const r = canvas.getBoundingClientRect(); return [e.clientX - r.left, e.clientY - r.top]; };

// dragging by (dx, dy) pixels turns the view about the axes of the screen, without end
function turnView(dx, dy) {
  Object.assign(state.camera, turnCamera(state.camera, -dx * 0.008, -dy * 0.008));
  personTook();
  dirty = true;
}

// the point under the cursor at distance `depth` in front of the camera
function unproject(x, y, depth) {
  const cam = cameraBasis(shownCamera), h = canvas.clientHeight, u = (x - canvas.clientWidth / 2) / (h / 2), v = -(y - h / 2) / (h / 2);
  return [0, 1, 2].map((c) => cam.ro[c] + (cam.fw[c] * 2.3 + cam.rt[c] * u + cam.up[c] * v) * depth / 2.3);
}

// A molecule put somewhere else by hand: positions are where its nuclei go as the page sees
// them now. In a run the dynamics is told what to do, not where to put them (shift by, turn
// by), since the run has gone on since the frame on the screen: the change applies to the
// nuclei where they are by then, and the other molecules are left alone.
function placeNuclei(positions, change) {
  for (let k = 0; k < positions.length; k += 3) if (Math.hypot(positions[k], positions[k + 1], positions[k + 2]) > 16) return; // not out of sight
  if (!state.md) return recomputeMoved(positions);
  const md = state.md, R = Math.max(md.wallRadius, wallFor(positions));
  state.molecule = { ...state.molecule, positions };
  if (R !== md.wallRadius) { md.wallRadius = R; if (state.settings.wall) engine.md('set', { session: md.session, wall: wallSent() }); }
  md.extent = Math.max(md.extent, md.wallRadius + 1);
  engine.md(change.cmd, { session: md.session, ...change });
  dirty = true;
}
const membersOf = (member) => state.molecule.elements.map((_, k) => k).filter(member);

canvas.addEventListener('pointerdown', (e) => {
  if (edit.active) return edit.pointerdown(e);
  const [x, y] = local(e);
  drag = { x: e.clientX, y: e.clientY, moved: 0, mode: 'view' };
  try { canvas.setPointerCapture(e.pointerId); } catch {} // synthetic events in the checks have no real pointer
  const k = state.picking || !state.result ? -1 : atomAt(x, y, 18);
  // what is moved by hand is the piece the nucleus is bonded into right now, not the
  // molecule it once belonged to; with a single piece there is nothing to rearrange
  const parts = k >= 0 ? pieces(state.molecule) : null;
  if (k >= 0 && parts.count > 1) {
    drag.atom = k;
    drag.depth = project(atomPosition(k), shownCamera, canvas.clientWidth, canvas.clientHeight)[2];
    drag.mode = e.shiftKey ? 'turn' : 'move';
    drag.member = (a) => parts.piece[a] === parts.piece[k];
    // A molecule is put somewhere else with the clock stopped, and the run goes on when it is
    // let go: moved while time runs, it would be thrown into the others at every movement of
    // the mouse.
    if (state.md?.running) { drag.resume = true; mdCommand('pause'); }
  }
  if (!state.picking) canvas.style.cursor = 'grabbing';
});
canvas.addEventListener('pointermove', (e) => {
  if (edit.active) return edit.pointermove(e);
  const [x, y] = local(e);
  if (!drag) {
    // show that a nucleus can be taken hold of
    const can = state.result && !state.picking && atomAt(x, y, 18) >= 0 && pieces(state.molecule).count > 1;
    canvas.style.cursor = can ? 'pointer' : '';
    return;
  }
  const dx = e.clientX - drag.x, dy = e.clientY - drag.y;
  drag.x = e.clientX; drag.y = e.clientY; drag.moved += Math.abs(dx) + Math.abs(dy);
  const cam = cameraBasis(shownCamera);
  if (drag.mode === 'move') {
    const perPixel = drag.depth / (2.3 * canvas.clientHeight / 2);
    const by = [0, 1, 2].map((c) => (cam.rt[c] * dx - cam.up[c] * dy) * perPixel);
    placeNuclei(translated(state.molecule, drag.member, by), { cmd: 'shift', atoms: membersOf(drag.member), by });
    return;
  }
  if (drag.mode === 'turn') {
    placeNuclei(rotated(state.molecule, drag.member, cam.up, dx * 0.01, cam.rt, dy * 0.01), { cmd: 'turn', atoms: membersOf(drag.member), turns: [[cam.up, dx * 0.01], [cam.rt, dy * 0.01]] });
    return;
  }
  const action = !state.plane ? 'camera' : e.shiftKey ? 'shift' : e.altKey ? 'tilt' : state.mouse;
  if (action === 'camera') {
    turnView(dx, dy);
    dirty = true;
    return;
  }
  const pl = state.plane;
  if (action === 'shift') {
    // drag along the direction in which the normal points on the screen; if the plane
    // faces the camera, dragging up pulls it towards the viewer
    const nx = P.dot(pl.normal, cam.rt), ny = P.dot(pl.normal, cam.up), len = Math.hypot(nx, ny);
    const perPixel = shownCamera.distance / (2.3 * canvas.clientHeight / 2);
    const pixels = len > 0.35 ? (dx * nx - dy * ny) / len : -dy * Math.sign(P.dot(pl.normal, cam.ro) || 1);
    movePlane(P.shifted(pl, pixels * perPixel));
  } else {
    movePlane(P.tilted(P.tilted(pl, cam.up, dx * 0.008), cam.rt, dy * 0.008));
  }
});
const endDrag = (e) => {
  if (edit.active) return edit.pointerup(e);
  if (drag?.resume && state.md) mdCommand('run');
  if (drag && drag.moved < 4 && state.picking && e.type === 'pointerup') {
    const [x, y] = local(e), k = atomAt(x, y);
    if (k >= 0) pickAtom(k);
  }
  drag = null;
  canvas.style.cursor = '';
  dirty = true;
};
canvas.addEventListener('pointerup', endDrag);
canvas.addEventListener('pointercancel', endDrag);
canvas.addEventListener('wheel', (e) => {
  e.preventDefault();
  // with Ctrl, among the surfaces of equal potential: the wheel changes their value (up: higher)
  if (e.ctrlKey && state.view === 'equi') {
    state.equiVolts = Math.max(0.1, Math.min(10, state.equiVolts * Math.exp(-e.deltaY * 0.001)));
    refreshView();
    return;
  }
  const base = renderer.scene ? framing() : 10;
  // as far out as it takes to see the whole region of a run: the wall, or the pieces flying apart without it
  const out = Math.max(2.5 * base, 2.6 * (state.md?.extent ?? 0));
  state.camera.distance = Math.max(0.5 * base, Math.min(out, state.camera.distance * Math.exp(e.deltaY * 0.001)));
  personTook();
  dirty = true;
}, { passive: false });
window.addEventListener('keydown', (e) => {
  if (!state.result || (e.key !== 'ArrowUp' && e.key !== 'ArrowDown') || !$('levels').contains(document.activeElement)) return;
  e.preventDefault();
  const m = Math.max(0, Math.min(state.result.nmo - 1, state.selected + (e.key === 'ArrowUp' ? 1 : -1)));
  selectOrbital(m);
  $('levels').querySelector(`[data-orbital="${m}"]`)?.focus();
});

// ---- the page's API for agents
// An agent that can run JavaScript in this page (Claude in Chrome, chrome-devtools-mcp,
// Playwright, ...) works with the world through window.chemsim: the requests of the session
// protocol (engine/docs/session.md), answered with JSON. The world is the run of the page:
// a molecule at rest is a run that is paused, started when an agent first asks. What an
// agent does is an action at the next boundary, journalled as 'ai', and the page shows it.
const AGENT_HELP = `chemsim: quantum molecular dynamics (GFN2-xTB) running in this page. You act on the same world the person sees.
Every function is async and resolves with JSON; a failure is { error } (and the world is unchanged).
Ask in bulk: observe and intervene take lists, and batch() makes a whole experiment one call.
The person watches, and chooses how (status() tells you):
- pace "slow" or "normal": your actions are shown one by one as movements with a pause after each, and your runs go at
  most 5 or 20 fs/s, so that they can follow; "fast": as quickly as you ask. The physics is the same.
- ask_first: true: whatever changes the world (intervene, run, step, batch) waits for them to allow it. Name your batches
  (batch(requests, { name })): they see the name and the steps, and allow it whole, go step by step, or refuse.
  Refused: { error, refused: true }. Say in the conversation what you propose and why before you ask.
A request that has not finished within wait_s (25 s by default) answers { awaiting_approval } or { still_running };
call wait() for its answer. One such request at a time.

  status()                       what is in the world: atom ids, fragments, composition, model, time, running
  observe(query | [queries])     answers at one boundary, e.g. ["distance","N1","B1"], ["interaction","nh3","bh3"],
                                 ["composition"], ["bonds"], ["contacts"], ["charges","all"], ["energy"], ["temperature"],
                                 ["angle",p,vertex,p], ["axis","nh3.lp","B1"], ["collision","nh3","bh3"], ["near","B1",3]
  intervene(action | [actions], { wait_s? })
                                 e.g. { op:"place", what:"bh3", at:{ from:"N1", along:"nh3.lp", distance_A:3 } }
                                 { op:"orient", what:"nh3", axis:"nh3.lp", toward:"B1" }
                                 { op:"push", what:"nh3", toward:"bh3", energy_kcal_mol:10, impact_A:0 }
                                 { op:"thermalize", temperature_K:300, seed:1 }
                                 { op:"set", thermostat:{ temperature_K:600 } }   { op:"set", wall:null }
                                 { op:"add", molecule:{ smiles:"CC(=O)O" } }   { op:"add", molecule:{ pubchem:"aspirin" } } (or a CID)
                                 { op:"add", molecule:"h2o" }   a key of the page's small library (molecules())
                                 { op:"add", molecule:{ atoms:[{ element, position_A }], charge?, unpaired? } }
                                 SMILES and PubChem molecules are relaxed with the engine first (relax:false to skip; name: to
                                 name it); optional: center_A (default: beside what is there, along +x), as (the fragment's
                                 name), ids, world_charge, world_unpaired
                                 { op:"remove", what:"h2o" }   world_charge and world_unpaired default to what is left
  run({ for_fs?, until_event?, speed?, wait_s? })
                                 runs the dynamics; with for_fs or until_event (a type: "bond-formed", "bond-broken",
                                 "composition", or { type, atoms }) it answers when the run stops, with the events of the
                                 way; without them, at once. speed: fs of simulation per second, 0 = as fast as it can
  wait({ wait_s? })              the answer of a request that has not finished, or waits for a run that is going
  pause()   step(n?, { wait_s? }) the clock
  events(since?)                 what the engine noticed: bonds formed and broken, compositions; next: the index to ask from
  journal()                      everything done to the world, by whom (user, ai, auto), as a scenario
  save_world()                   the world as a scenario: hand it on, or start from it again
  build(molecule)                a molecule as add would put it in, without adding it: formula, atoms, where it came from
  molecules()                    the page's small library: keys to add by

The person's camera (if they let you: view().agent_may_move). It is their view, not the world: nothing goes into the
journal, and whatever they do with it wins (view().moved_by_person). Say what to show, the page moves there by itself:
  look({ at?, along?, side?, from?, fit?, distance_A?, yaw_deg?, pitch_deg?, follow? })
                                 at: a point to look at ("N1", "mid N1 B1", "nh3", { position_A }); it is followed while the run
                                 goes unless follow:false. From where: along an axis ("nh3.lp": look along it), side (an axis or
                                 ["N1","B1"]: look across it), from a point, or yaw_deg/pitch_deg. fit: atoms that must be in the
                                 frame (sets the distance), or distance_A. What is not given stays. Answers when it has arrived.
                                 e.g. look({ at:"mid N1 B1", side:["N1","B1"], fit:["nh3","bh3"] })
  view()                         where it looks from, at what, how much is visible
  release()                      lets the camera go back to the middle of the scene
  batch([requests], { name?, keep_going?, wait_s? })
                                 several of the above in one call, in order, each seeing what the ones before did:
                                 [{ do:"intervene", action }, { do:"run", for_fs:200 }, { do:"observe", queries:[...] }]
                                 answers in the same order; the first failure ends the batch unless keep_going

Atoms are named by id (element + number: N1, B1, H3), fragments by the molecule they came as. Selectors: "N1", "nh3",
"H from nh3", "H bonded to N1", "nearest H to B1", "piece of N1", "all"; points: a selector (its centroid), "mid A B";
axes: "frag.lp" (lone pair), "frag.normal", { from, to }. Units are in the field names (_A, _fs, _K, _kcal_mol, _Eh).
The format: https://github.com/neoden/chemsim/blob/master/engine/docs/scenario-format.md`;

const waiters = new Set(); // (frame or null when the run ends) → true when done waiting
const wake = (f) => { for (const w of [...waiters]) if (w(f)) waiters.delete(w); };
// a frame of the session that answers the clock command `seq` or a later one, and stands still
function settled(session, seq, ms) {
  return new Promise((resolve) => {
    const timer = setTimeout(() => { waiters.delete(check); resolve({ timeout: true }); }, ms);
    const check = (f) => {
      const done = !f ? { error: 'the run was reset or the scene changed' }
        : f.session === session && (f.error ? { error: f.error } : f.seq >= seq && !f.running ? { frame: f } : null);
      if (done) clearTimeout(timer), resolve(done);
      return !!done;
    };
    waiters.add(check);
  });
}
// the run an agent works with: the page's, started (paused) if there is none
async function agentRun() {
  await ready;
  if (edit.active) return { error: 'the molecule editor is open; the person has to finish editing first' };
  if (!state.result) return { error: 'the scene has not been computed (see the status line of the page)' };
  if (!state.md) { mdStart(); refreshMd(); }
  return { session: state.md.session };
}
const asList = (x) => (Array.isArray(x) && (Array.isArray(x[0]) || x.length === 0) ? x : [x]);
const ask = async (what, data = {}) => {
  const r = await agentRun();
  return r.error ? r : engine.api(what, { session: r.session, ...data });
};
// the model an agent may have changed, into the page's settings and controls
function takeWorld({ model, charge, unpaired, scene_changed }) {
  const st = state.settings, md = state.md, d = model.dynamics, t = d.thermostat;
  st.dt = d.dt_fs;
  st.thermostat = !!t;
  if (t) { st.temperature = t.temperature_K; st.tau = t.tau_fs; }
  st.etemp = model.engine.electronic_temperature_K;
  st.wall = !!model.wall;
  if (model.wall && md) { md.wallRadius = model.wall.radius_bohr; md.wallCenter = [...model.wall.center_bohr]; md.extent = Math.max(md.extent, md.wallRadius + 1); }
  // a new set of atoms comes with its frame (applyScene), with its charge and spin
  if (scene_changed) { refreshMd(); dirty = true; return; }
  state.unpaired = unpaired;
  const m = state.molecule;
  if (charge !== m.charge) state.molecule = { ...m, charge, electrons: m.electrons + m.charge - charge };
  refreshMd();
  dirty = true;
}
// ---- what the person sees of an agent, and what they allow it
// A caption over the scene while it acts, a feed of its steps, a pace, and approval. At the
// slow and normal paces every action is shown as a movement with a pause after it, and the
// agent's runs go at most `speed`; fast, everything goes as quickly as the agent asks. With
// "ask first", whatever changes the world waits for the person: a card over the scene says
// what the agent proposes, and they allow it, refuse it, or go through a batch step by step.
const PACES = {
  slow: { glide_ms: 1500, hold_ms: 1200, found_ms: 3000, speed: 5 },
  normal: { glide_ms: 700, hold_ms: 600, found_ms: 1500, speed: 20 },
  fast: null,
};
let agentPace = 'normal', askFirst = false, captionToken = 0;
const pace = () => PACES[agentPace];
function agentSeen() {
  $('agent-title').hidden = $('agent-panel').hidden = false;
  for (const b of $('agent-pace').children) b.setAttribute('aria-pressed', String(b.dataset.v === agentPace));
  $('agent-ask-first').checked = askFirst;
}
for (const b of $('agent-pace').children) b.addEventListener('click', () => { agentPace = b.dataset.v; agentSeen(); });
$('agent-ask-first').addEventListener('change', (e) => { askFirst = e.target.checked; });
function feed(text, kind = '') {
  agentSeen();
  const li = document.createElement('li'), list = $('agent-feed');
  li.textContent = text;
  if (kind) li.className = kind;
  list.append(li);
  while (list.children.length > 60) list.firstElementChild.remove();
  list.scrollTop = list.scrollHeight;
}
// the caption says what the agent is doing; it goes away `ms` after the last one
function caption(text, ms = 2500) {
  const el = $('agent-caption'), token = ++captionToken;
  el.textContent = `Agent: ${text}`;
  el.hidden = false;
  setTimeout(() => { if (captionToken === token) el.hidden = true; }, ms);
}
const pauseFor = (key) => (pace() ? new Promise((r) => setTimeout(r, pace()[key])) : null);

// actions, questions and answers in words
const said = (x) => (typeof x === 'string' ? x : Array.isArray(x) ? x.map(said).join(', ')
  : x?.from !== undefined && x?.to !== undefined ? `${said(x.from)}→${said(x.to)}`
  : x?.position_A ? `(${x.position_A.map((v) => (+v).toFixed(1)).join(', ')}) Å` : JSON.stringify(x));
function describe(a) {
  switch (a?.op) {
    case 'orient': return `turn ${said(a.what)} so that ${said(a.axis)} points at ${said(a.toward)}`;
    case 'place': {
      const t = a.at ?? {};
      return t.distance_A !== undefined ? `move ${said(a.what)}: ${said(a.anchor ?? a.what)} ${t.distance_A} Å from ${said(t.from)}${t.along ? ` along ${said(t.along)}` : ''}` : `move ${said(a.what)} to ${said(t)}`;
    }
    case 'push': return `push ${said(a.what)} at ${said(a.toward)} with ${a.energy_kcal_mol} kcal/mol${a.impact_A ? `, ${a.impact_A} Å off centre` : ', head on'}`;
    case 'thermalize': return `thermal velocities for ${a.what ? said(a.what) : 'all atoms'}, ${a.temperature_K} K`;
    case 'shake': return `shake ${said(a.what)} at ${a.temperature_K} K for ${a.fs} fs`;
    case 'set': return 'set ' + Object.entries(a).filter(([k]) => k !== 'op').map(([k, v]) => (
      k === 'thermostat' ? (v === null ? 'thermostat off' : `thermostat${v.temperature_K !== undefined ? ` ${v.temperature_K} K` : ''}`)
        : k === 'wall' ? (v === null ? 'wall off' : 'wall') : `${k} ${typeof v === 'object' ? JSON.stringify(v) : v}`)).join(', ');
    case 'mark': return `mark “${a.name}”`;
    case 'add': {
      const mo = a.molecule, name = typeof mo === 'string' ? mo : mo?.name ?? (mo?.smiles ? `${mo.smiles} (SMILES)` : mo?.pubchem !== undefined ? `${mo.pubchem} from PubChem` : `${mo?.atoms?.length ?? '?'} atoms`);
      return `add ${name}${a.as && a.as !== name ? ` as ${a.as}` : ''}${a.center_A ? ` at ${said({ position_A: a.center_A })}` : ''}`;
    }
    case 'remove': return `remove ${said(a.what)}`;
    default: return String(a?.op ?? 'an action without op');
  }
}
const UNIT = { distance: ' Å', angle: '°', dihedral: '°', axis: '°', temperature: ' K' };
const round = (v) => (Math.abs(v) >= 100 ? v.toFixed(0) : Math.abs(v) >= 1 ? v.toFixed(2) : v.toPrecision(2));
function answerOf(q, r) {
  if (r.error) return `error: ${r.error}`;
  const v = r.answer;
  if (typeof v === 'number') return round(v) + (UNIT[q[0]] ?? '');
  if (typeof v === 'string') return v;
  if (typeof v === 'boolean') return v ? 'yes' : 'no';
  if (Array.isArray(v)) return `${v.length} found`;
  if (v && typeof v === 'object') {
    if (v.energy_kcal_mol !== undefined) return `${round(v.energy_kcal_mol)} kcal/mol`;
    if (v.bonded !== undefined) return v.bonded ? 'bonded' : 'not bonded';
    const k = Object.keys(v).find((x) => typeof v[x] === 'number');
    return k ? `${k} ${round(v[k])}` : '…';
  }
  return '—';
}
const asked = (q) => (Array.isArray(q) ? `${q[0]} ${q.slice(1).map(said).join(' ')}`.trim() : said(q));
function eventSaid(e) {
  const pair = e.atoms ? ` ${e.atoms.join('–')}` : '';
  return e.type === 'bond-formed' ? `bond${pair} forms` : e.type === 'bond-broken' ? `bond${pair} breaks` : e.type === 'composition' ? 'the composition changes' : e.type;
}
function happened(e) {
  const pair = e.atoms?.join('–'), when = `at ${round(e.at.time_fs)} fs`;
  return e.type === 'bond-formed' ? `bond ${pair} formed ${when}` : e.type === 'bond-broken' ? `bond ${pair} broke ${when}`
    : e.type === 'composition' ? `now ${e.to} (${when})` : e.type === 'engine-failed' ? `the calculation failed ${when}` : `${e.type} ${when}`;
}
const eventsOf = (until) => (until === undefined ? undefined : (Array.isArray(until) ? until : [until]).map((e) => (typeof e === 'string' ? { type: e } : e)));
function runSaid({ for_fs, until_event } = {}) {
  const events = eventsOf(until_event);
  return `run${events ? ` until ${events.map(eventSaid).join(' or ')}` : ''}${for_fs !== undefined ? `${events ? ', at most' : ' for'} ${for_fs} fs` : ''}`;
}

// ---- the requests themselves
// the clock: run, pause and step through the page's own controls, then wait for the run to
// stand; cmd null only waits for a run that is going
async function clock(cmd, data, ms) {
  const r = await agentRun();
  if (r.error) return r;
  const before = await engine.api('status', { session: r.session });
  if (before.error) return before;
  if (cmd) mdCommand(cmd, data);
  if (cmd === 'run' && !data.stop) return { ...(await engine.api('status', { session: r.session })) };
  const w = !cmd && !state.md.running ? {} : await settled(r.session, state.md.seq, ms);
  if (w.error) return w;
  const after = await engine.api('status', { session: r.session });
  if (after.error) return after;
  const ev = await engine.api('events', { session: r.session, since: before.events });
  return { ...(w.timeout ? { still_running: true } : {}), ...(w.frame?.stopped ? { stopped: w.frame.stopped } : {}), events_on_the_way: ev.events ?? [], ...after };
}
// what a run or a step came to, in the feed; at a watching pace, a pause on what was found
async function told(r, what) {
  if (r.error) { feed(`${what}: ${r.error}`, 'error'); return r; }
  for (const e of r.events_on_the_way ?? []) if (e.type !== 'composition' || !r.events_on_the_way.some((x) => x.type.startsWith('bond'))) feed(happened(e), 'found');
  const t = `${round(r.at.time_fs)} fs`;
  if (r.still_running) feed(`still running at ${t}`);
  else if (r.stopped?.why === 'event') { caption(happened(r.stopped.event), (pace()?.found_ms ?? 1500) + 1000); await pauseFor('found_ms'); }
  else feed(`stopped at ${t}${r.events_on_the_way?.length ? '' : ', nothing happened'}`);
  return r;
}
// ---- molecules an agent asks for: by a key of the library, from SMILES, from PubChem
// What goes to the engine is the molecule itself (atoms with positions). A molecule built from
// SMILES (a rough geometry) or taken from PubChem (a force-field one) is first relaxed with
// the engine, so that it enters the world at rest at its own minimum. Built molecules are kept
// for the page's lifetime, not under "My molecules".
const built = new Map();
const MOLECULE_FORMS = 'a key of the library (molecules()), { smiles: "CCO" }, { pubchem: "aspirin" or a CID }, or { atoms: [{ element, position_A }], charge?, unpaired? }';
const electronCount = (elements, charge) => elements.reduce((e, el) => e + VALENCE[NUMBERS[el]], 0) - charge;
async function buildMolecule(spec) {
  if (typeof spec === 'string') {
    const m = library.find((x) => x.key === spec);
    if (!m) throw new Error(`no molecule "${spec}" in the library; a molecule is ${MOLECULE_FORMS}`);
    return { name: m.key, atoms: m.elements.map((element, i) => ({ element, position_A: [0, 1, 2].map((k) => m.xyz[3 * i + k]) })), charge: m.charge || 0, ...(m.unpaired !== undefined ? { unpaired: m.unpaired } : {}), source: 'library' };
  }
  if (Array.isArray(spec?.atoms)) return spec;
  const smiles = typeof spec?.smiles === 'string' ? spec.smiles.trim() : null, query = spec?.pubchem !== undefined ? String(spec.pubchem).trim() : null;
  if (!smiles && !query) throw new Error(`a molecule is ${MOLECULE_FORMS}`);
  const key = `${smiles ? `smiles:${smiles}` : `pubchem:${query.toLowerCase()}`}|${spec.relax === false ? 'raw' : 'relaxed'}`;
  if (built.has(key)) return { ...built.get(key), ...(spec.name ? { name: spec.name } : {}) };
  let m, name, source;
  if (smiles) { m = fromSMILES(smiles); name = smiles; source = { smiles }; }
  else {
    feed(`asking PubChem for ${query}`);
    const found = await findCompound(query);
    m = found.molecule ?? (found.smiles ? fromSMILES(found.smiles) : null);
    if (!m) throw new Error(`PubChem has ${found.name}, but no structure for it`);
    name = found.name; source = { pubchem_cid: found.cid, name: found.name, smiles: found.smiles, geometry: found.molecule ? 'PubChem 3D' : 'built from its SMILES' };
  }
  const numbers = m.elements.map((el) => NUMBERS[el]), charge = m.charge || 0, unpaired = spec.unpaired ?? electronCount(m.elements, charge) % 2;
  let positions = Array.from(m.positions), relaxed = null;
  if (spec.relax !== false) {
    if (pace()) caption(`relaxing ${name} (${m.elements.length} atoms)`, 4000);
    const r = await engine.api('relax_molecule', { numbers, positions, charge, unpaired });
    if (r.error) throw new Error(r.error);
    positions = r.positions;
    relaxed = { converged: r.converged, steps: r.steps, energy_Eh: r.energy_Eh };
  }
  const mol = {
    name, charge, unpaired, source, relaxed,
    atoms: m.elements.map((element, i) => ({ element, position_A: [0, 1, 2].map((k) => positions[3 * i + k] * BOHR_ANGSTROM) })),
  };
  built.set(key, mol);
  return { ...mol, ...(spec.name ? { name: spec.name } : {}) };
}
// an add with its molecule built: the engine takes the atoms, the rest stays for the answer
async function materialized(a) {
  if (a?.op !== 'add' || a.molecule === undefined) return { action: a };
  const { source, relaxed, ...molecule } = await buildMolecule(a.molecule);
  return { action: { ...a, molecule }, built: { name: molecule.name, atoms: molecule.atoms.length, charge: molecule.charge, source, ...(relaxed ? { relaxed } : {}) } };
}
const LONG = 600; // s: how long a request waits for a run inside an operation, which has its own wait_s
const raw = {
  // at a watching pace the actions go one at a time: a caption, the movement, a pause
  async intervene(list) {
    const made = [];
    try {
      for (const a of list) made.push(await materialized(a));
    } catch (e) {
      const error = String(e?.message ?? e);
      feed(`could not build the molecule: ${error}`, 'error');
      return { results: [{ error }], applied: 0, error };
    }
    list = made.map((m) => m.action);
    const builtOf = new Map(made.map((m) => [m.action, m.built]));
    const parts = pace() ? list.map((a) => [a]) : [list], out = { results: [], applied: 0 };
    for (const part of parts) {
      for (const a of part) { feed(describe(a), 'act'); if (pace()) caption(describe(a)); }
      const r = await ask('intervene', { actions: part, glide_ms: pace()?.glide_ms ?? 0 });
      if (r.world) takeWorld(r.world);
      out.results.push(...(r.results ?? []).map((x, k) => (builtOf.get(part[k]) ? { built: builtOf.get(part[k]), ...x } : x)));
      out.applied += r.applied ?? 0;
      if (r.error) { feed(`refused by the engine: ${r.error}`, 'error'); out.error = r.error; break; }
      await pauseFor('hold_ms');
    }
    return out;
  },
  async run({ for_fs, until_event, speed, wait_s = LONG } = {}) {
    let v = speed !== undefined ? Math.max(0, +speed) : state.settings.speed;
    if (pace() && (v === 0 || v > pace().speed)) v = pace().speed;
    if (v !== state.settings.speed) { state.settings.speed = v; refreshMd(); if (state.md) engine.md('set', { session: state.md.session, speed: v }); }
    const events = eventsOf(until_event);
    const stop = for_fs !== undefined || events ? { ...(for_fs !== undefined ? { for_fs: +for_fs } : {}), ...(events ? { events } : {}) } : null;
    const what = runSaid({ for_fs, until_event });
    feed(`${what} (${v ? `${v} fs/s` : 'full speed'})`, 'act');
    caption(what, 4000);
    const r = await clock('run', stop ? { stop } : {}, wait_s * 1000);
    return stop ? told(r, what) : r;
  },
  async step(n = 1) { feed(`step ${n}`, 'act'); return told(await clock('step', { n: Math.max(1, n | 0) }, LONG * 1000), 'step'); },
};
// ---- the camera, for an agent: where the person's view looks, and from where
// The agent says what it wants to show in the terms of the world (look at the middle of N1–B1,
// from the side of the bond, with both molecules in the frame) and the page does the rest
// here: one request, then the movement and the following of moving atoms run in the page by
// themselves, so that nothing depends on how quickly the agent's messages travel. The camera
// is the person's: they let the agent move it or not, and whatever they do with it wins.
// Nothing of this is an action on the world or goes into the journal.
const cam = { focus: null, anim: null, version: 0, personMoved: false };
let agentCamera = true;
$('agent-camera').addEventListener('change', (e) => { agentCamera = e.target.checked; });
$('agent-release').addEventListener('click', () => releaseCamera());
const unitv = (v) => { const n = Math.hypot(...v); return v.map((x) => x / n); };
const crossv = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const dotv = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
// where the focus is now, in the view's coordinates: the middle of its groups' centroids (they
// move with the run), or a fixed point of the world
function focusPoint() {
  const f = cam.focus;
  if (!f) return [0, 0, 0];
  if (f.groups) {
    const p = state.molecule.positions, c = [0, 0, 0];
    for (const g of f.groups) for (let k = 0; k < 3; k++) c[k] += g.reduce((s, i) => s + p[3 * i + k], 0) / g.length / f.groups.length;
    return c;
  }
  return f.world.map((v, k) => v - (state.md?.origin[k] ?? 0));
}
function setFocus(focus) {
  cam.focus = focus;
  $('agent-focus').hidden = !focus;
  if (focus) $('agent-focus-what').textContent = focus.label;
}
// the person turned or zoomed: the agent's movement stops, the focus stays to turn about
function personTook() {
  if (cam.anim) { cam.anim.done(); cam.anim = null; }
  cam.personMoved = true;
  cam.version++;
}
function releaseCamera(now = false) {
  setFocus(null);
  if (now) { state.camera.target = [0, 0, 0]; if (cam.anim) { cam.anim.done(); cam.anim = null; } }
  cam.version++;
  dirty = true;
}
// a unit vector turned from a to b by the fraction e, along the great circle
function slerp(a, b, e, spare) {
  const d = Math.max(-1, Math.min(1, dotv(a, b))), w = Math.acos(d);
  if (w < 1e-6) return b;
  if (Math.PI - w < 1e-3) { const r = unitv(crossv(a, spare)), q = e * Math.PI; return a.map((v, k) => v * Math.cos(q) + crossv(r, a)[k] * Math.sin(q)); }
  const s = Math.sin(w);
  return a.map((v, k) => (Math.sin((1 - e) * w) * v + Math.sin(e * w) * b[k]) / s);
}
const axesOf = (fw, upHint) => {
  let rt = crossv(fw, upHint);
  if (Math.hypot(...rt) < 1e-6) rt = crossv(fw, Math.abs(fw[1]) < 0.9 ? [0, 1, 0] : [1, 0, 0]);
  rt = unitv(rt);
  return { fw, rt, up: crossv(rt, fw) };
};
// every animation frame: the agent's movement, and the view following its focus; true if the
// picture changed
function cameraTick(now) {
  const c = state.camera, a = cam.anim, want = focusPoint(), t = c.target ?? [0, 0, 0];
  let changed = false;
  if (a) {
    const k = a.ms ? Math.min(1, (now - a.t0) / a.ms) : 1, e = 0.5 - 0.5 * Math.cos(Math.PI * k);
    const fw = unitv(slerp(a.from.fw, a.to.fw, e, a.from.up)), up = unitv(slerp(a.from.up, a.to.up, e, a.from.fw));
    const axes = axesOf(fw, up);
    Object.assign(c, { axes, distance: a.from.distance * (a.to.distance / a.from.distance) ** e, yaw: Math.atan2(-fw[0], -fw[2]), pitch: Math.asin(Math.max(-1, Math.min(1, -fw[1]))) });
    c.target = a.from.target.map((v, j) => v + e * (want[j] - v));
    changed = true;
    if (k >= 1) { cam.anim = null; a.done(); }
  } else if (Math.hypot(want[0] - t[0], want[1] - t[1], want[2] - t[2]) > 1e-4) {
    c.target = t.map((v, j) => v + 0.15 * (want[j] - v)); // glides after what it follows
    changed = true;
  }
  return changed;
}
const BOHR_A = BOHR_ANGSTROM, DEG_ = 180 / Math.PI;
function viewNow() {
  const c = state.camera, b = cameraBasis(c), t = c.target ?? [0, 0, 0], o = state.md?.origin ?? [0, 0, 0];
  return {
    yaw_deg: c.yaw * DEG_, pitch_deg: c.pitch * DEG_, distance_A: c.distance * BOHR_A,
    looking_at: { position_A: t.map((v, k) => (v + o[k]) * BOHR_A), following: cam.focus?.groups ? cam.focus.label : null, ...(cam.focus && !cam.focus.groups ? { fixed: cam.focus.label } : {}) },
    direction: b.fw, up: b.up, visible_height_A: 2 * c.distance / 2.3 * BOHR_A,
    agent_may_move: agentCamera, moved_by_person: cam.personMoved, version: cam.version,
  };
}
function lookSaid(o) {
  const parts = [];
  if (o.at !== undefined) parts.push(`at ${said(o.at)}`);
  if (o.along !== undefined) parts.push(`along ${said(o.along)}`);
  if (o.side !== undefined) parts.push(`from the side of ${said(o.side)}`);
  if (o.from !== undefined) parts.push(`from ${said(o.from)}`);
  if (o.fit !== undefined) parts.push(`with ${said(o.fit)} in the frame`);
  if (o.distance_A !== undefined) parts.push(`from ${o.distance_A} Å`);
  if (o.yaw_deg !== undefined || o.pitch_deg !== undefined) parts.push(`yaw ${o.yaw_deg ?? '·'}°, pitch ${o.pitch_deg ?? '·'}°`);
  return `look ${parts.join(', ') || 'as it is'}`;
}
// The whole movement from one request: where to look (at), from where (along an axis, from
// the side of an axis or a pair of points, from a point, or yaw and pitch), how far (fit these
// atoms, or distance_A), and whether to follow `at` as it moves (follow, default true). What is
// not said stays as it is. Answers when the camera has arrived, with the view.
async function look(o = {}) {
  if (!agentCamera) return { error: 'the person has not let the agent move the camera ("Agent may move the camera" is off)' };
  const r = await agentRun();
  if (r.error) return r;
  const loc = await engine.api('locate', { session: r.session, at: o.at, along: o.along, side: o.side, from: o.from, fit: o.fit });
  if (loc.error) return loc;
  const origin = state.md.origin, toView = (p) => p.map((v, k) => v - origin[k]);
  const label = o.at !== undefined ? said(o.at) : o.fit !== undefined ? said(o.fit) : null;
  if (loc.at) setFocus(o.follow !== false && loc.at.groups ? { groups: loc.at.groups, label } : { world: loc.at.point, label });
  else if (loc.fit && !cam.focus) setFocus(o.follow !== false ? { groups: [loc.fit], label } : null);
  const target = focusPoint(), cur = cameraBasis(state.camera);
  let fw = cur.fw;
  if (o.yaw_deg !== undefined || o.pitch_deg !== undefined) {
    const yaw = (o.yaw_deg ?? state.camera.yaw * DEG_) / DEG_, pitch = Math.max(-89.9, Math.min(89.9, o.pitch_deg ?? state.camera.pitch * DEG_)) / DEG_, cp = Math.cos(pitch);
    fw = [-Math.sin(yaw) * cp, -Math.sin(pitch), -Math.cos(yaw) * cp];
  }
  if (loc.along) { const d = loc.along.dir; fw = loc.along.twoSided && dotv(d, cur.fw) < 0 ? d.map((v) => -v) : d; }
  if (loc.from) { const f = toView(loc.from), d = target.map((v, k) => v - f[k]); if (Math.hypot(...d) > 1e-6) fw = unitv(d); }
  if (loc.side) {
    const d = loc.side.dir, p = fw.map((v, k) => v - d[k] * dotv(fw, d));
    fw = Math.hypot(...p) > 1e-3 ? unitv(p) : unitv(crossv(d, cur.up));
  }
  let distance = state.camera.distance;
  if (o.distance_A !== undefined) distance = Math.max(1, +o.distance_A / BOHR_A);
  else if (loc.fit?.length) {
    // the farthest of them from the point looked at, with room for its cloud, inside 80 % of
    // the shorter side of the picture
    const p = state.molecule.positions, aspect = Math.min(1, canvas.clientWidth / Math.max(1, canvas.clientHeight));
    let R = 0;
    for (const i of loc.fit) R = Math.max(R, Math.hypot(p[3 * i] - target[0], p[3 * i + 1] - target[1], p[3 * i + 2] - target[2]));
    R += 2.5;
    distance = Math.max(4, 2.3 * R / (0.8 * aspect) + R);
  }
  const to = { ...axesOf(unitv(fw), cur.up), distance };
  const ms = pace() ? pace().glide_ms * 1.5 : 0;
  if (cam.anim) cam.anim.done();
  feed(lookSaid(o), 'act');
  if (pace()) caption(lookSaid(o), ms + 1500);
  await new Promise((done) => {
    cam.anim = { t0: performance.now(), ms, from: { fw: cur.fw, up: cur.up, distance: state.camera.distance, target: state.camera.target ?? [0, 0, 0] }, to: { fw: to.fw, up: to.up, distance }, done };
    dirty = true;
  });
  cam.personMoved = false;
  cam.version++;
  return viewNow();
}

// a request of the agent as a step of a proposal: what it says, whether it changes the world
// (and so needs the person's yes), and what doing it is
const GATED = new Set(['intervene', 'run', 'step']);
function stepOf(what, args) {
  const actions = args.actions ?? args.action, queries = args.queries ?? args.query;
  const text = what === 'intervene' ? (Array.isArray(actions) ? actions : [actions]).map(describe).join('; ')
    : what === 'run' ? runSaid(args) : what === 'step' ? `step ${args.n ?? 1}`
    : what === 'observe' ? `look: ${Array.isArray(queries?.[0]) ? queries.map(asked).join('; ') : asked(queries)}` : what;
  const fn = BATCHED[what];
  return { text, gated: GATED.has(what), exec: fn ? () => fn(args) : async () => ({ error: `unknown request "${what}"; known: ${Object.keys(BATCHED).join(', ')}` }) };
}

// ---- the card: what the agent proposes, and the person's answer
// Resolves choose(options) with the button pressed: 'all', 'step', 'refuse' for the whole
// proposal; 'allow', 'rest', 'stop' for one step of it.
function card(title, steps) {
  const el = $('agent-ask'), list = el.querySelector('ol'), buttons = el.querySelector('.buttons');
  el.querySelector('.title').textContent = title;
  list.textContent = '';
  for (const s of steps) {
    const li = document.createElement('li');
    li.textContent = s.text;
    if (!s.gated) li.className = 'look';
    list.append(li);
  }
  el.hidden = false;
  const LABEL = { all: steps.length > 1 ? 'Run all' : 'Allow', step: 'Step by step', refuse: 'Refuse', allow: 'Allow this step', rest: 'Run the rest', stop: 'Stop' };
  return {
    choose(options) {
      buttons.textContent = '';
      return new Promise((resolve) => {
        for (const o of options) {
          const b = document.createElement('button');
          b.type = 'button'; b.dataset.v = o; b.textContent = LABEL[o];
          if (o === 'all' || o === 'allow') b.className = 'yes';
          b.addEventListener('click', () => { buttons.textContent = ''; resolve(o); });
          buttons.append(b);
        }
        buttons.querySelector('.yes')?.focus();
      });
    },
    mark(i, how) { const li = list.children[i]; li.classList.remove('now'); if (how) li.classList.add(how); },
    at(i) { list.children[i].classList.add('now'); list.children[i].scrollIntoView({ block: 'nearest' }); },
    close() { el.hidden = true; buttons.textContent = ''; },
  };
}
// Does the steps, asking first if the person wants that; at most one proposal is open.
// op.phase says what is being waited for: the person ('approval') or the work.
async function perform(op, title, steps, keep_going = false) {
  const gated = steps.some((s) => s.gated), c = askFirst && gated ? card(title, steps) : null;
  let mode = 'all';
  if (c) {
    feed(`asks: ${title}`, 'now');
    op.phase = 'approval';
    mode = await c.choose(steps.length > 1 ? ['all', 'step', 'refuse'] : ['all', 'refuse']);
    op.phase = 'working';
    feed(mode === 'refuse' ? 'you refused' : mode === 'step' ? 'you go step by step' : 'you allowed it', mode === 'refuse' ? 'error' : '');
  }
  const answers = [];
  let failed = null;
  for (let i = 0; i < steps.length; i++) {
    const s = steps[i];
    if (mode === 'refuse' || failed) { answers.push({ skipped: true }); c?.mark(i, 'skipped'); continue; }
    if (mode === 'step' && s.gated) {
      c.at(i);
      op.phase = 'approval';
      const o = await c.choose(['allow', 'rest', 'stop']);
      op.phase = 'working';
      if (o === 'rest') mode = 'all';
      if (o === 'stop') { feed(`you stopped it before: ${s.text}`, 'error'); answers.push({ skipped: true, refused: true }); c.mark(i, 'refused'); failed = 'refused'; continue; }
    }
    c?.at(i);
    const a = await s.exec();
    answers.push(a);
    c?.mark(i, a.error ? 'failed' : 'done');
    if (a.error && !keep_going) failed = 'error';
  }
  c?.close();
  const refused = mode === 'refuse' || failed === 'refused';
  return { answers, ...(refused ? { refused: true, error: 'the person refused' } : failed ? { error: `request ${answers.findIndex((a) => a.error)} failed: ${answers.find((a) => a.error).error}` } : {}) };
}

// An operation: a request that may wait for the person or for a run. The agent gets its answer
// within wait_s; if it is not done by then, it learns what is being waited for and asks wait().
// An answer the agent has not had yet (it came after wait_s) stays for wait() to give.
let current = null, unclaimed = null;
function operation(fn, wait_s = 25) {
  if (current) return Promise.resolve({ error: 'the previous request has not finished (it waits for the person or for a run); call wait()' });
  const op = { phase: 'working', claimed: false };
  unclaimed = null;
  op.promise = fn(op).finally(() => {
    if (current === op) current = null;
    if (!op.claimed) unclaimed = op;
  });
  current = op;
  return within(op, wait_s);
}
async function within(op, wait_s) {
  let timer;
  const r = await Promise.race([op.promise, new Promise((res) => { timer = setTimeout(() => res(null), wait_s * 1000); })]);
  clearTimeout(timer);
  if (r) { op.claimed = true; if (unclaimed === op) unclaimed = null; return r; }
  if (op.phase === 'approval') return { awaiting_approval: true, note: 'the person has not decided yet; call wait() for the answer' };
  const st = state.md ? await engine.api('status', { session: state.md.session }) : {};
  return { still_running: true, note: 'not finished yet; call wait() for the answer', ...st };
}
const one = (r) => (r.refused ? { ...r.answers[0], error: r.error, refused: true } : r.answers[0]);

const agentApi = {
  help: () => AGENT_HELP,
  async status() { const r = await ask('status'); return r.error ? r : { ...r, pace: agentPace, ask_first: askFirst, waiting: current ? current.phase : null }; },
  async observe(query) {
    if (!Array.isArray(query)) return { error: 'observe takes a query, ["distance", "N1", "B1"], or a list of them' };
    const list = asList(query), r = await ask('observe', { queries: list });
    if (r.answers) feed(list.map((q, k) => `${asked(q)} → ${answerOf(q, r.answers[k])}`).join('; '));
    return r.error || Array.isArray(query[0]) || !query.length ? r : r.answers[0];
  },
  intervene(action, { wait_s } = {}) {
    const list = Array.isArray(action) ? action : [action];
    return operation(async (op) => one(await perform(op, 'Agent wants to', [stepOf('intervene', { actions: list })])), wait_s);
  },
  run(o = {}) {
    return operation(async (op) => one(await perform(op, 'Agent wants to', [stepOf('run', o)])), o.wait_s);
  },
  step(n = 1, { wait_s } = {}) {
    return operation(async (op) => one(await perform(op, 'Agent wants to', [stepOf('step', { n })])), wait_s);
  },
  // the answer of the request that has not finished, or of a run that is going
  async wait({ wait_s = 25 } = {}) {
    if (current) return within(current, wait_s);
    if (unclaimed) return within(unclaimed, wait_s);
    if (state.md?.running) return told(await clock(null, {}, wait_s * 1000), 'wait');
    return { nothing_to_wait_for: true };
  },
  async pause() { feed('pause', 'act'); return clock('pause', {}, 10000); },
  events: (since = 0) => ask('events', { since }),
  journal: () => ask('journal'),
  save_world: () => ask('save_world'),
  // a molecule as add would put it in, without adding it: from a key, SMILES or PubChem
  async build(spec) {
    try {
      const { atoms, ...rest } = await buildMolecule(spec);
      return { ...rest, formula: pretty(composition({ elements: atoms.map((a) => a.element), positions: Float64Array.from(atoms.flatMap((a) => a.position_A.map((v) => v / BOHR_ANGSTROM))) })), atoms };
    } catch (e) { return { error: String(e?.message ?? e) }; }
  },
  // the person's camera: what it shows, and showing something (see look above)
  async view() { const r = await agentRun(); return r.error ? r : viewNow(); },
  look: (o) => look(o),
  async release() { releaseCamera(); feed('lets the camera go', 'act'); return viewNow(); },
  // the page's library, for add: key, name, formula, charge
  async molecules() {
    await ready;
    return { molecules: library.map((m) => ({ key: m.key, name: m.name, formula: pretty(composition({ elements: m.elements, positions: m.bohr })), ...(m.charge ? { charge: m.charge } : {}) })) };
  },
  // Several requests in one call, one after another, each seeing what the ones before it did:
  // [{ do: 'intervene', action }, { do: 'run', for_fs: 200 }, { do: 'observe', query }]. The
  // answers come in the same order, each with its `do`. The first that fails ends the batch
  // unless keep_going; the requests after it are not made (skipped: true). With "ask first"
  // the person sees the batch under its name and allows it whole or step by step.
  batch(requests, { name, keep_going = false, wait_s } = {}) {
    if (!Array.isArray(requests)) return Promise.resolve({ error: 'batch takes a list of requests: [{ do: "observe", query }, ...]' });
    const steps = requests.map((q) => { const { do: what, ...args } = q ?? {}; return stepOf(what, args); });
    return operation(async (op) => {
      const r = await perform(op, name ? `Agent proposes “${name}”` : 'Agent proposes', steps, keep_going);
      return { ...r, answers: r.answers.map((a, k) => ({ do: requests[k]?.do, ...a })) };
    }, wait_s);
  },
};
// a request of a batch, by its `do`: the same functions, their arguments as fields; inside an
// operation a run waits as long as it takes, the operation answers the agent in time
const BATCHED = {
  status: () => agentApi.status(),
  observe: ({ query, queries }) => agentApi.observe(queries ?? query),
  intervene: ({ action, actions }) => raw.intervene(Array.isArray(actions ?? action) ? (actions ?? action) : [actions ?? action]),
  run: ({ wait_s, ...o }) => raw.run(o), // the operation around it answers the agent in time
  pause: () => agentApi.pause(),
  step: ({ n }) => raw.step(n),
  events: ({ since }) => agentApi.events(since),
  journal: () => agentApi.journal(),
  save_world: () => agentApi.save_world(),
  molecules: () => agentApi.molecules(),
  build: ({ molecule }) => agentApi.build(molecule),
  view: () => agentApi.view(),
  look: (o) => look(o),
  release: () => agentApi.release(),
};

// an agent waiting for the run to stand sees every frame after the page has taken it
const pageFrame = engine.onFrame;
engine.onFrame = (f) => { pageFrame(f); wake(f); };

// ---- hooks for automated checks (and, above, the agents' API)
window.chemsim = {
  ...agentApi,
  ready,
  state,
  renderer,
  selectOrbital,
  frame: (f) => engine.onFrame(f), // feeds a dynamics frame by hand (checks of the error path)
  startExperiment,
  edit,
  composition: () => pretty(composition(state.molecule)),
  md: { run: () => mdCommand('run'), pause: () => mdCommand('pause'), step: () => mdCommand('step'), reset: () => { mdStop(); return recompute(); } },
  // field values on the cut (size x size, bottom row first) with the geometry needed to
  // recompute them elsewhere; null if the browser cannot read float pixels. field: what the
  // plane shows, or 'esp' for the electrostatic potential as the shader sums it
  sliceField(size = 96, field = state.planeField) {
    const pl = state.plane, centre = P.planeCentre(pl), e2 = P.planeUp(pl), half = renderer.scene.planeRadius;
    const values = renderer.renderSlice(size, centre, pl.e1, e2, half, field, true);
    return values && { size, centre, e1: pl.e1, e2, half, field, values };
  },
  // the flat plot of the cut as a PNG data URL
  sliceSnapshot: () => $('slice').toDataURL('image/png'),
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

await loadLibrary();
if (params.has('experiment')) await startExperiment(params.get('experiment')); // test hook
else await recompute();
if (params.get('md') === 'run') mdCommand('run'); // test hook
if (params.has('edit')) edit.enter(params.get('edit') === 'new'); // test hook: ?edit=1 opens the editor on the scene, ?edit=new on a new molecule
requestAnimationFrame(frame);
