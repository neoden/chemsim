// The world as the engine holds it: the model (with the state of the thermostat's random
// stream) and the world itself (nuclei, positions, velocities, the charge and unpaired
// electrons of the whole, time, names), plus the engine's own data (forces at the current
// positions, the memory of the bond detector, the calculators). Internal units are atomic:
// bohr, hartree, atomic units of velocity; time in fs.
//
// Atom ids are given by whoever adds the atoms (the scenario says them explicitly); the
// engine only refuses an id that is already in use or was used before in this run. A
// fragment is a historical set: the atoms one `add` brought, under the name it gave.
import { NUMBERS, VALENCE, MASS_AMU, AMU } from '../units.js';
import { ALGORITHM } from './rng.js';
import { ScenarioError } from './params.js';

export const FORMAT = 'chemsim-scenario/1';
const METHODS = ['GFN2-xTB'];

const num = (v) => typeof v === 'number' && Number.isFinite(v);
const vec3 = (v) => Array.isArray(v) && v.length === 3 && v.every(num);

// refuses a model the engine cannot run; returns a copy with the thermostat's seed turned
// into the state of its stream
export function checkModel(model) {
  const bad = (msg) => { throw new ScenarioError(`model: ${msg}`); };
  if (!model || typeof model !== 'object') bad('missing');
  const { engine: e, dynamics: d, wall, rng } = model;
  if (!e || !METHODS.includes(e.method)) bad(`engine.method must be one of ${METHODS.join(', ')}, not ${JSON.stringify(e?.method)}`);
  if (!num(e.scf_accuracy) || e.scf_accuracy <= 0) bad('engine.scf_accuracy must be a positive number');
  if (!num(e.electronic_temperature_K) || e.electronic_temperature_K < 0) bad('engine.electronic_temperature_K must be a number >= 0');
  if (e.solvent !== null) bad('engine.solvent: only null (vacuum) for now');
  if (!d || d.integrator !== 'BAOAB') bad('dynamics.integrator must be "BAOAB"');
  if (!num(d.dt_fs) || d.dt_fs <= 0) bad('dynamics.dt_fs must be a positive number');
  const t = d.thermostat;
  if (t !== null) {
    if (!t || t.type !== 'langevin') bad('dynamics.thermostat must be null or of type "langevin"');
    if (!num(t.temperature_K) || t.temperature_K < 0) bad('dynamics.thermostat.temperature_K must be a number >= 0');
    if (!num(t.tau_fs) || t.tau_fs <= 0) bad('dynamics.thermostat.tau_fs must be a positive number');
    if (typeof t.remove_drift !== 'boolean') bad('dynamics.thermostat.remove_drift must be true or false');
    if (('seed' in t) === ('rng_state' in t)) bad('dynamics.thermostat needs either seed (a new stream) or rng_state (a stream that goes on), not both');
    const s = t.seed ?? t.rng_state;
    if (!Number.isInteger(s) || s < 0 || s > 0xffffffff) bad('dynamics.thermostat seed or rng_state must be a whole number from 0 to 2^32 - 1');
  }
  if (wall !== null) {
    if (!wall || !vec3(wall.center_bohr) || !num(wall.radius_bohr) || wall.radius_bohr <= 0 || !num(wall.k_Eh_per_bohr2) || wall.k_Eh_per_bohr2 <= 0)
      bad('wall must be null or { center_bohr: [x, y, z], radius_bohr > 0, k_Eh_per_bohr2 > 0 }');
  }
  if (!rng || rng.algorithm !== ALGORITHM) bad(`rng.algorithm must be "${ALGORITHM}"`);
  const m = structuredClone(model);
  if (t !== null && 'seed' in t) { m.dynamics.thermostat.rng_state = t.seed >>> 0; delete m.dynamics.thermostat.seed; }
  return m;
}

// electrons the calculator sees: the valence electrons of GFN2-xTB minus the charge
export const electronsOf = (elements, charge) => elements.reduce((s, el) => s + VALENCE[NUMBERS[el]], 0) - charge;

export function checkSpin(elements, charge, unpaired, what = 'the world') {
  if (!Number.isInteger(charge)) throw new ScenarioError(`${what}: charge must be a whole number, not ${charge}`);
  if (!Number.isInteger(unpaired) || unpaired < 0) throw new ScenarioError(`${what}: unpaired must be a whole number >= 0, not ${unpaired}`);
  if (!elements.length) return;
  const n = electronsOf(elements, charge);
  if (n < 0) throw new ScenarioError(`${what}: charge ${charge} leaves ${n} electrons`);
  if (unpaired > n || (n - unpaired) % 2) throw new ScenarioError(`${what}: ${n} electrons cannot have ${unpaired} unpaired (charge ${charge})`);
}

export function emptyWorld(model) {
  return {
    model, time_fs: 0, step: 0, charge: 0, unpaired: 0,
    atoms: [], // { id, element }
    x: new Float64Array(0), // bohr
    v: new Float64Array(0), // atomic units
    fragments: [], // { name, atoms: [ids], charge?, unpaired? (of the molecule it was added as) }
    // the engine's own data, not saved
    f: null, // forces at x, hartree/bohr (velocity Verlet carries them from step to step)
    epot: null, // hartree at x: calculator energy plus the wall
    bonds: null, // the bond graph, with the hysteresis it remembers; null: judge afresh
    mass: null, // masses of the atoms, atomic units; null: not worked out yet
    used: new Set(), // every atom id this world has had
  };
}

export const ID = /^[A-Za-z][A-Za-z0-9_#+-]*$/;

// a world from the `world` section of a scenario (atomic units), loaded to the bit
export function worldFrom(sec, model) {
  const w = emptyWorld(model);
  if (!num(sec.time_fs)) throw new ScenarioError('world.time_fs must be a number');
  w.time_fs = sec.time_fs;
  w.charge = sec.charge; w.unpaired = sec.unpaired;
  const n = sec.atoms.length;
  w.x = new Float64Array(3 * n); w.v = new Float64Array(3 * n);
  sec.atoms.forEach((a, i) => {
    if (!(a.element in NUMBERS)) throw new ScenarioError(`world: atom ${a.id}: unknown element ${JSON.stringify(a.element)}`);
    if (!ID.test(a.id) || w.used.has(a.id)) throw new ScenarioError(`world: atom id ${JSON.stringify(a.id)} is not valid or not unique`);
    if (!vec3(a.position_bohr) || !vec3(a.velocity_au)) throw new ScenarioError(`world: atom ${a.id} needs position_bohr and velocity_au, three numbers each`);
    w.atoms.push({ id: a.id, element: a.element });
    w.used.add(a.id);
    for (let k = 0; k < 3; k++) { w.x[3 * i + k] = a.position_bohr[k]; w.v[3 * i + k] = a.velocity_au[k]; }
  });
  for (const f of sec.fragments ?? []) {
    for (const id of f.atoms) if (!w.used.has(id)) throw new ScenarioError(`world: fragment ${f.name} names atom ${id}, which is not there`);
    w.fragments.push({ name: f.name, atoms: [...f.atoms] });
  }
  checkNames(w);
  checkSpin(w.atoms.map((a) => a.element), w.charge, w.unpaired);
  return w;
}

// fragment names and atom ids share one space of names (selectors take either)
export function checkNames(w) {
  const ids = new Set(w.atoms.map((a) => a.id)), seen = new Set();
  for (const f of w.fragments) {
    if (ids.has(f.name)) throw new ScenarioError(`fragment name ${f.name} is also an atom id`);
    if (seen.has(f.name)) throw new ScenarioError(`two fragments are called ${f.name}`);
    if (!ID.test(f.name) || /[.\s]/.test(f.name)) throw new ScenarioError(`fragment name ${JSON.stringify(f.name)} is not valid`);
    seen.add(f.name);
  }
}

// the `world` section of a scenario: JSON numbers keep doubles exactly, so it loads to the bit
export function worldSection(w) {
  return {
    time_fs: w.time_fs, charge: w.charge, unpaired: w.unpaired,
    atoms: w.atoms.map((a, i) => ({ id: a.id, element: a.element, position_bohr: [w.x[3 * i], w.x[3 * i + 1], w.x[3 * i + 2]], velocity_au: [w.v[3 * i], w.v[3 * i + 1], w.v[3 * i + 2]] })),
    fragments: w.fragments.map((f) => ({ name: f.name, atoms: [...f.atoms] })),
  };
}

export const numbersOf = (w) => w.atoms.map((a) => NUMBERS[a.element]);
export const massesOf = (w) => Float64Array.from(w.atoms, (a) => MASS_AMU[NUMBERS[a.element]] * AMU);
export const indexOf = (w, id) => w.atoms.findIndex((a) => a.id === id);
export const at = (w) => ({ step: w.step, time_fs: w.time_fs });
