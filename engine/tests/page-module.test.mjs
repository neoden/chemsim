// The page's module as the page uses it: the WebAssembly file through its JavaScript half.
//   node engine/tests/page-module.test.mjs
// The Rust tests of engine/page check what the module computes. This checks that the file
// that was built does the same when JavaScript calls it: text and numbers get in and out of
// its memory whole, and it runs on the few WASI calls it is given.
import { readFileSync } from 'node:fs';
import { loadPageModule } from '../src/page-module.js';

const engine = new URL('../', import.meta.url);
const compiled = await WebAssembly.compile(readFileSync(new URL('chemsim_page.wasm', engine)));
const example = JSON.parse(readFileSync(new URL('core/examples/bh3-nh3.json', engine), 'utf8'));
const relaxed = JSON.parse(readFileSync(new URL('relax/tests/reference.json', engine), 'utf8'));

let failed = 0;
let checked = 0;
function check(holds, what, why = '') {
  checked++;
  console.log(`${holds ? '  ok ' : 'FAIL '} ${what}`);
  if (!holds) {
    failed++;
    if (why) console.log(`      ${why}`);
  }
}

const femtoseconds = (amount) => ({ unit: 'fs', amount });

// ---- 1. the run: the door of the engine
const module = await loadPageModule(compiled);

const early = module.call('user', 'frame');
check(early.consequence === 'not_now', 'before a world is loaded the engine says so', JSON.stringify(early));

const described = module.call('user', 'describe', { names: ['axis_direction'] });
check(described.described?.[0]?.name === 'axis_direction', 'the engine describes itself through the door');

const started = module.call('user', 'start', { scenario: example });
check(started.started === true, 'a scenario starts', JSON.stringify(started).slice(0, 300));
check(started.world?.atoms?.length === 8, 'the world has its eight atoms');

const model = module.call('user', 'query', { ask: { query: 'model' } }).answer;
const timeStep = model.dynamics.dt.amount;
const stepNow = () => module.call('user', 'frame').at.step;
const before = stepNow();
module.call('user', 'run', { for: femtoseconds(timeStep) });
check(stepNow() === before + 1, 'a run for one time step takes exactly one step');
module.call('user', 'run', { for: femtoseconds(3 * timeStep) });
check(stepNow() === before + 4, 'a run for three time steps takes exactly three');

const refused = module.call('user', 'query', { ask: { query: 'distance', from: 'N1', to: 'X9' } });
check(typeof refused.error === 'string' && refused.consequence === 'mistake',
  'a refusal comes back as an answer, with its consequence', JSON.stringify(refused));

const unicode = module.call('user', 'query', { ask: { query: 'distance', from: 'N1', to: 'Ångström' } });
check(unicode.error?.includes('Ångström'), 'text that is not ASCII gets in and out whole', JSON.stringify(unicode));

const axis = module.call('ai', 'query', { ask: { query: 'axis_direction', axis: { lone_pair_of: 'nh3' } } }).answer;
check(axis?.direction?.length === 3 && axis.two_sided === false, 'the query `axis_direction` answers an axis', JSON.stringify(axis));

// Two instances of one compiled module are two worlds, and run the same to the bit.
const twin = await loadPageModule(compiled);
twin.call('user', 'start', { scenario: example });
twin.call('user', 'run', { for: femtoseconds(4 * timeStep) });
module.call('user', 'run', { for: femtoseconds(20) });
twin.call('user', 'run', { for: femtoseconds(20) });
const frame = module.call('user', 'frame');
const twinFrame = twin.call('user', 'frame');
check(JSON.stringify(frame.positions) === JSON.stringify(twinFrame.positions) && frame.at.step === twinFrame.at.step,
  'two instances run the same scenario the same to the bit');

// ---- 2. electronic structure, from a frame alone
check(frame.charge === 0 && frame.unpaired === 0 && frame.calculator?.name === 'GFN2-xTB',
  'a frame says the charge, the unpaired electrons and the calculator', JSON.stringify(frame.calculator));
const present = frame.present.map((isPresent, index) => (isPresent ? index : -1)).filter((index) => index >= 0);
const molecule = {
  numbers: present.map((index) => frame.numbers[index]),
  positions: present.flatMap((index) => frame.positions.amount[index]),
  charge: frame.charge,
  unpaired: frame.unpaired,
};
const electrons = module.electronicStructure(molecule, frame.calculator);
check(electrons.ok, 'the electronic structure of a frame is computed', electrons.error);
// GFN2-xTB gives hydrogen one s function, nitrogen and boron an s and three p.
check(electrons.nao === 14 && electrons.nmo === 14 && electrons.coeff.length === 14 * 14, 'fourteen functions, fourteen orbitals');
const electronCount = electrons.occ.reduce((sum, occupation) => sum + occupation, 0);
check(Math.abs(electronCount - 14) < 1e-6, 'fourteen valence electrons', `${electronCount}`);
check(electrons.shells.length === 10 && electrons.shells[1].l === 1 && electrons.shells[1].atom === 0, 'the shells say their atoms and kinds');
check(electrons.charges.length === 8 && electrons.dipoles.length === 24 && electrons.quadrupoles.length === 48, 'charges, dipoles and quadrupoles of the atoms');
// A frame has its energy in hartree, as the module has it.
check(frame.potential_energy.unit === 'Eh' && Math.abs(electrons.energy - frame.potential_energy.amount) < 1e-6,
  'its energy is the energy of the frame', `${electrons.energy} against ${JSON.stringify(frame.potential_energy)}`);

// Asked for from scratch, as the page asks, a picture is of its frame alone: what was
// computed before, here or anywhere, leaves no trace in it.
const elsewhere = { ...molecule, positions: molecule.positions.map((value, index) => value + 0.3 * Math.sin(index)) };
module.electronicStructure(elsewhere, frame.calculator, true);
const afterOther = module.electronicStructure(molecule, frame.calculator, true);
const onANewModule = (await loadPageModule(compiled)).electronicStructure(molecule, frame.calculator, true);
check(afterOther.energy === onANewModule.energy && afterOther.coeff.every((value, index) => value === onANewModule.coeff[index]),
  'a picture computed from scratch is the same to the bit whatever was computed before it');

const springs = module.electronicStructure(molecule, { name: 'springs', settings: {} });
check(springs.ok === false && springs.converged === true && springs.error.includes('GFN2-xTB only'),
  'a calculator the module does not know is refused by name', JSON.stringify(springs));

const impossible = module.electronicStructure({ ...molecule, unpaired: 1 }, frame.calculator);
check(impossible.ok === false && impossible.error.length > 0, 'a molecule that cannot be computed is a failure with its reason', JSON.stringify(impossible));

// ---- 3. relaxation: where app/src/relax.js arrived (engine/relax/tests/reference.json)
const gfn2 = { name: 'GFN2-xTB', settings: { scf_accuracy: 1, electronic_temperature: { unit: 'K', amount: 300 }, solvent: null } };
check(module.readRelaxation() === null, 'nothing is relaxed before a relaxation is started');
for (const key of ['h2o', 'o2', 'ch3coo-']) {
  const reference = relaxed.cases.find((item) => item.key === key);
  const start = { numbers: reference.atomic_numbers, positions: reference.start, charge: reference.charge, unpaired: reference.unpaired };
  let { state } = module.startRelaxation(start, gfn2, { largestForce: 2e-5, maxSteps: 800, keepOrbitals: true });
  const atStart = module.readRelaxation();
  let drawnEveryStep = true;
  while (state === 'going') {
    state = module.stepRelaxation().state;
    drawnEveryStep = drawnEveryStep && module.relaxationElectrons()?.nao > 0;
  }
  const end = module.readRelaxation();
  let furthest = 0;
  for (let index = 0; index < end.positions.length; index++) {
    furthest = Math.max(furthest, Math.abs(end.positions[index] - reference.positions[index]));
  }
  check(atStart.steps === 0 && Math.abs(atStart.energy - reference.energy_at_start) < 1e-9, `${key}: the relaxation starts where the molecule is`);
  check(state === 'converged' && end.steps === reference.steps, `${key}: it arrives in the ${reference.steps} steps relax.js took`, `${state}, ${end.steps} steps`);
  check(Math.abs(end.energy - reference.energy) < 1e-8 && furthest < 1e-4, `${key}: at the same minimum`, `energy off by ${end.energy - reference.energy}, positions by ${furthest} bohr`);
  check(drawnEveryStep, `${key}: the orbitals are there at every step`);
}
const failedStart = module.startRelaxation({ numbers: [1, 1], positions: [0, 0, 0, 1.4, 0, 0], charge: 0, unpaired: 3 }, gfn2, { largestForce: 2e-5, maxSteps: 10, keepOrbitals: false });
check(failedStart.state === 'failed' && failedStart.error.length > 0, 'a molecule that cannot be relaxed has failed at the start, with its reason', JSON.stringify(failedStart));
module.stopRelaxation();
check(module.readRelaxation() === null, 'a stopped relaxation is gone');

// The run did not notice any of it.
module.call('user', 'run', { for: femtoseconds(5) });
twin.call('user', 'run', { for: femtoseconds(5) });
check(JSON.stringify(module.call('user', 'frame').positions) === JSON.stringify(twin.call('user', 'frame').positions),
  'the run goes the same way whether or not anything was drawn or relaxed beside it');

console.log(failed ? `\n${failed} of ${checked} checks failed` : `\n${checked} checks passed`);
process.exit(failed ? 1 : 0);
