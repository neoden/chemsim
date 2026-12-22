// The page's module as the page uses it: the WebAssembly file through its JavaScript half.
//   node engine/tests/page-module.test.mjs
// The Rust tests of engine/page check what the module computes. This checks that the file
// that was built does the same when JavaScript calls it: text and numbers get in and out of
// its memory whole, and it runs on the few WASI calls it is given.
import { readFileSync } from 'node:fs';
import { Worker, MessageChannel } from 'node:worker_threads';
import { loadPageModule, preparePageModule } from '../src/page-module.js';

const engine = new URL('../', import.meta.url);
const compiled = await preparePageModule(readFileSync(new URL('chemsim_page.wasm', engine)));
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

const axis = module.call('ai', 'query', { ask: { query: 'axis_direction', axis: { lone_pair_of: 'N1' } } }).answer;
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

// What a picture says of a level is what the engine answers the query `orbital` with, of
// the same world at the same moment: one reading, the engine's.
{
  const ids = present.map((index) => frame.ids[index]);
  const nitrogen = ids.indexOf('N1');
  const boron = ids.indexOf('B1');
  const close = (one, other) => Math.abs(one - other) < 1e-8;
  let sharesAgree = true;
  let shellsAgree = true;
  let pairsAgree = true;
  let charactersAgree = true;
  let headerAgrees = true;
  for (let place = 0; place < electrons.nmo; place++) {
    const asked = module.call('ai', 'query', { ask: { query: 'orbital', level: place + 1 } }).answer;
    const picture = module.electronicStructure(molecule, frame.calculator, true, { levelInFull: place, sharesOn: [[nitrogen], [boron]] });
    const told = picture.levelInFull;
    headerAgrees &&= told.level === place && picture.bondOrders === null;
    charactersAgree &&= told.character === asked.character;

    // The engine leaves out atoms and shells with less than 0.01 of the level.
    const shellNames = picture.shells.map((shell, index) => `${told.principalOfShell[index]}${'spd'[shell.l]}`);
    for (let atom = 0; atom < ids.length; atom++) {
      let shareOfAtom = 0;
      const byShell = {};
      picture.shells.forEach((shell, index) => {
        if (shell.atom !== atom) return;
        shareOfAtom += told.shareOfShell[index];
        byShell[shellNames[index]] = told.shareOfShell[index];
      });
      const listed = asked.on_atoms.find((one) => one.atom === ids[atom]);
      sharesAgree &&= listed ? close(listed.share, shareOfAtom) : shareOfAtom < 0.01;
      for (const [name, share] of Object.entries(listed?.shells ?? {})) {
        shellsAgree &&= close(share, byShell[name]);
      }
      if (atom === nitrogen) sharesAgree &&= close(picture.sharesOn.first[place], shareOfAtom);
      if (atom === boron) sharesAgree &&= close(picture.sharesOn.second[place], shareOfAtom);
    }

    pairsAgree &&= told.pairs.length === asked.between_atoms.length;
    told.pairs.forEach((pair, index) => {
      const listed = asked.between_atoms[index];
      pairsAgree &&= listed.atoms[0] === ids[pair.first] && listed.atoms[1] === ids[pair.second] && close(listed.overlap, pair.overlap);
    });
    // The overlap of the two chosen atoms is the one the level tells of them, when it does.
    const ofTheTwo = told.pairs.find((pair) => [pair.first, pair.second].includes(nitrogen) && [pair.first, pair.second].includes(boron));
    if (ofTheTwo) pairsAgree &&= close(ofTheTwo.overlap, picture.sharesOn.between[place]);
    else pairsAgree &&= Math.abs(picture.sharesOn.between[place]) < 0.1;
  }
  check(headerAgrees, 'a picture asked for a level in full says which level it tells, and brings no bond orders');
  check(charactersAgree, 'a picture names the character of each level as the query `orbital` does');
  check(sharesAgree, 'the shares of the atoms in each level are those the query `orbital` answers');
  check(shellsAgree, 'so are the shares of the shells, with their names');
  check(pairsAgree, 'so are the pairs of atoms a level holds together or pushes apart, in the same order');

  const plain = module.electronicStructure(molecule, frame.calculator, true);
  check(plain.sharesOn === null && plain.levelInFull === null, 'a picture asked for nothing more has neither');
  const beyond = module.electronicStructure(molecule, frame.calculator, true, { sharesOn: [[ids.length], []] });
  check(beyond.ok === false && beyond.error.includes('no atom at place'), 'shares on an atom the molecule does not have are refused', JSON.stringify(beyond).slice(0, 200));
}

const springs = module.electronicStructure(molecule, { name: 'springs', settings: {} });
check(springs.ok === false && springs.converged === true && springs.error.includes('GFN2-xTB and g-xTB only'),
  'a calculator the module does not know is refused by name', JSON.stringify(springs));

// The other method the module has. Its energy counts from another zero than GFN2-xTB's
// (-83 Eh for this molecule, where GFN2-xTB has -7), and without unpaired electrons its
// levels are for both spins, as many as there are functions.
const gxtb = { name: 'g-xTB', settings: { scf_accuracy: 1, electronic_temperature: { unit: 'K', amount: 0 } } };
const onGxtb = module.electronicStructure(molecule, gxtb, true);
const levelsAreForBothSpins = onGxtb.ok !== false && onGxtb.spin.every((spin) => spin === 0);
check(onGxtb.ok !== false && Math.abs(onGxtb.energy + 83.14) < 0.1 && onGxtb.nmo === onGxtb.nao && levelsAreForBothSpins,
  'a picture asked for on g-xTB is computed with g-xTB', JSON.stringify(onGxtb).slice(0, 200));
const withASolvent = module.electronicStructure(molecule, { name: 'g-xTB', settings: { ...gxtb.settings, solvent: 'water' } }, true);
check(withASolvent.ok === false && withASolvent.error.includes('solvent'), 'g-xTB is given no solvent: it has none', JSON.stringify(withASolvent).slice(0, 200));

const impossible = module.electronicStructure({ ...molecule, unpaired: 1 }, frame.calculator);
check(impossible.ok === false && impossible.error.length > 0, 'a molecule that cannot be computed is a failure with its reason', JSON.stringify(impossible));

// ---- 3. relaxation: where app/src/relax.js arrived (engine/relax/tests/reference.json)
const gfn2 = { name: 'GFN2-xTB', settings: { scf_accuracy: 1, electronic_temperature: { unit: 'K', amount: 300 }, solvent: null } };
check(module.readRelaxation() === null, 'nothing is relaxed before a relaxation is started');
for (const key of ['h2o', 'o2', 'ch3coo-']) {
  const reference = relaxed.cases.find((item) => item.key === key);
  const start = { numbers: reference.atomic_numbers, positions: reference.start, charge: reference.charge, unpaired: reference.unpaired };
  let { state } = module.startRelaxation(start, gfn2, { largestForce: 2e-5, maxSteps: 800 });
  const atStart = module.readRelaxation();
  let readEveryStep = true;
  let stepsTaken = 0;
  while (state === 'going') {
    state = module.stepRelaxation().state;
    stepsTaken += 1;
    readEveryStep = readEveryStep && module.readRelaxation()?.steps === stepsTaken;
  }
  const end = module.readRelaxation();
  let furthest = 0;
  for (let index = 0; index < end.positions.length; index++) {
    furthest = Math.max(furthest, Math.abs(end.positions[index] - reference.positions[index]));
  }
  check(atStart.steps === 0 && Math.abs(atStart.energy - reference.energy_at_start) < 1e-9, `${key}: the relaxation starts where the molecule is`);
  check(state === 'converged' && end.steps === reference.steps, `${key}: it arrives in the ${reference.steps} steps relax.js took`, `${state}, ${end.steps} steps`);
  check(Math.abs(end.energy - reference.energy) < 1e-8 && furthest < 1e-4, `${key}: at the same minimum`, `energy off by ${end.energy - reference.energy}, positions by ${furthest} bohr`);
  check(readEveryStep, `${key}: where it is can be read at every step`);
}
const failedStart = module.startRelaxation({ numbers: [1, 1], positions: [0, 0, 0, 1.4, 0, 0], charge: 0, unpaired: 3 }, gfn2, { largestForce: 2e-5, maxSteps: 10 });
check(failedStart.state === 'failed' && failedStart.error.length > 0, 'a molecule that cannot be relaxed has failed at the start, with its reason', JSON.stringify(failedStart));
module.stopRelaxation();
check(module.readRelaxation() === null, 'a stopped relaxation is gone');

// The run did not notice any of it.
module.call('user', 'run', { for: femtoseconds(5) });
twin.call('user', 'run', { for: femtoseconds(5) });
check(JSON.stringify(module.call('user', 'frame').positions) === JSON.stringify(twin.call('user', 'frame').positions),
  'the run goes the same way whether or not anything was drawn or relaxed beside it');

// ---- 4. the solvent: a setting of the calculator, which the run, the picture and the
// relaxation all take from the same place
const { SOLVENTS } = await import('../../app/src/solvents.js');
const calculatorNow = module.call('user', 'query', { ask: { query: 'calculator' } }).answer;
const solventsOfTheEngine = calculatorNow.may_be_set.properties.solvent.anyOf[0].enum;
const solventsOfThePage = SOLVENTS.map((solvent) => solvent.name);
check(JSON.stringify(solventsOfThePage) === JSON.stringify(solventsOfTheEngine),
  'the solvents the page offers are the ones the engine has, by the same names',
  `${solventsOfThePage} against ${solventsOfTheEngine}`);

const inSolvent = (solvent) => ({ ...gfn2, settings: { ...gfn2.settings, solvent } });
const inVacuum = module.electronicStructure(molecule, inSolvent(null), true);
const inHexane = module.electronicStructure(molecule, inSolvent('hexane'), true);
const inWater = module.electronicStructure(molecule, inSolvent('water'), true);
check(inWater.ok && inHexane.ok && inWater.energy < inHexane.energy && inHexane.energy < inVacuum.energy,
  'the picture of a molecule is computed in its solvent', `${inVacuum.energy}, ${inHexane.energy}, ${inWater.energy}`);
const inVacuumAgain = module.electronicStructure(molecule, inSolvent(null));
check(Math.abs(inVacuumAgain.energy - inVacuum.energy) < 1e-8,
  'a picture asked for in vacuum after one in water is of the molecule in vacuum', `${inVacuumAgain.energy} against ${inVacuum.energy}`);
const inBrine = module.electronicStructure(molecule, inSolvent('brine'));
check(inBrine.ok === false && inBrine.error.startsWith('calculator.settings.solvent: one of acetone, '),
  'a solvent the engine does not have is refused with the names it has', JSON.stringify(inBrine));

const relaxedInWater = module.startRelaxation(molecule, inSolvent('water'), { largestForce: 5e-5, maxSteps: 600 });
check(relaxedInWater.state === 'going' && Math.abs(module.readRelaxation().energy - inWater.energy) < 1e-8,
  'a relaxation in water starts at the energy the picture in water has', `${module.readRelaxation()?.energy} against ${inWater.energy}`);
module.stopRelaxation();

// The run is put into water, and its frames say so: a viewer draws them in water.
const intoWater = module.call('user', 'act', { do: { action: 'set', calculator: { settings: { solvent: 'water' } } } });
// A step, so that the frame has the energy of the world in water.
module.call('user', 'run', { for: femtoseconds(timeStep) });
const frameInWater = module.call('user', 'frame');
check(!intoWater.error && frameInWater.calculator.settings.solvent === 'water',
  'a run is put into a solvent, and its frames say which', JSON.stringify(intoWater).slice(0, 200));
const moleculeInWater = { ...molecule, positions: present.flatMap((index) => frameInWater.positions.amount[index]) };
const drawnInWater = module.electronicStructure(moleculeInWater, frameInWater.calculator, true);
check(drawnInWater.ok && Math.abs(drawnInWater.energy - frameInWater.potential_energy.amount) < 1e-6,
  'the picture of a frame in water has the energy of the frame', `${drawnInWater.energy} against ${JSON.stringify(frameInWater.potential_energy)}`);

// ---- 5. pictures and relaxations on threads of the module's own
// The module starts a thread by asking for a worker. Here the worker is Node's, and sends
// what the thread computes back through a port.
const threadsStarted = [];
const pictured = [];
const relaxations = [];
let waiting = null;

function takeFromThread(message) {
  if (message.picture) pictured.push(message.picture);
  if (message.relaxation) relaxations.push(message.relaxation);
  if (waiting && waiting.until()) {
    const { resolve } = waiting;
    waiting = null;
    resolve();
  }
}

// Waits until what the threads have sent makes `until` true.
function arrival(until) {
  if (until()) return Promise.resolve();
  return new Promise((resolve) => { waiting = { until, resolve }; });
}

function startThread(thread) {
  const channel = new MessageChannel();
  channel.port1.on('message', takeFromThread);
  const worker = new Worker(new URL('thread-for-tests.mjs', import.meta.url));
  worker.postMessage({ thread, toTest: channel.port2 }, [channel.port2]);
  threadsStarted.push({ of: thread.of, worker });
}

const pictureNumbered = (number) => pictured.find((picture) => picture.number === number);
const samePicture = (first, second) => first.energy === second.energy
  && first.coeff.every((value, index) => value === second.coeff[index])
  && first.eps.every((value, index) => value === second.eps[index]);

const withThreads = await loadPageModule(compiled, { startThread });
withThreads.call('user', 'start', { scenario: example });
const startFrame = withThreads.call('user', 'frame');
const startMolecule = {
  numbers: startFrame.numbers,
  positions: startFrame.positions.amount.flat(),
  charge: startFrame.charge,
  unpaired: startFrame.unpaired,
};
const pictureHere = withThreads.electronicStructure(startMolecule, startFrame.calculator, true);

check(withThreads.pictureInHand() === null && withThreads.takeBackPicture('of_the_run') === null,
  'before anything is ordered no picture is in hand and none waits');
withThreads.orderPicture('of_the_run', 1, startMolecule, startFrame.calculator, true);
check(threadsStarted.length === 1 && threadsStarted[0].of === 'pictures', 'the first order for a picture starts the thread of pictures');
await arrival(() => pictureNumbered(1));
const fromTheThread = pictureNumbered(1);
check(fromTheThread.ok && fromTheThread.kind === 'of_the_run' && fromTheThread.ms >= 0,
  'the picture comes from the thread with the kind and the number of its order', JSON.stringify(fromTheThread).slice(0, 200));
check(samePicture(fromTheThread, pictureHere), 'a picture computed on the thread of pictures is the same to the bit as one computed on the thread that asks');

withThreads.orderPicture('at_rest', 2, { ...startMolecule, unpaired: 1 }, startFrame.calculator, true);
await arrival(() => pictureNumbered(2));
check(pictureNumbered(2).ok === false && pictureNumbered(2).error.length > 0 && pictureNumbered(2).kind === 'at_rest',
  'a picture that cannot be computed comes from the thread as a failure with its reason', JSON.stringify(pictureNumbered(2)));

// While the threads compute, the world goes on, and goes the same way.
const alone = await loadPageModule(compiled);
alone.call('user', 'start', { scenario: example });
for (let step = 1; step <= 40; step++) {
  withThreads.call('user', 'run', { for: femtoseconds(timeStep) });
  alone.call('user', 'run', { for: femtoseconds(timeStep) });
  const frameNow = withThreads.call('user', 'frame');
  const moleculeNow = { ...startMolecule, positions: frameNow.positions.amount.flat() };
  withThreads.orderPicture('of_the_run', 100 + step, moleculeNow, frameNow.calculator, true);
}
check(JSON.stringify(withThreads.call('user', 'frame').positions) === JSON.stringify(alone.call('user', 'frame').positions),
  'the run goes the same way to the bit while its frames are pictured on another thread');
await arrival(() => pictureNumbered(140));
const lastFrame = withThreads.call('user', 'frame');
const lastHere = withThreads.electronicStructure({ ...startMolecule, positions: lastFrame.positions.amount.flat() }, lastFrame.calculator, true);
check(samePicture(pictureNumbered(140), lastHere), 'the newest frame ordered is pictured, whichever of those before it were skipped',
  `${pictured.filter((picture) => picture.number > 100).length} of 40 frames were pictured`);

// Relaxation: the same molecules as above, on the thread of relaxations.
const relaxationNumbered = (number) => relaxations.filter((relaxation) => relaxation.number === number);
const endOf = (number) => relaxationNumbered(number).find((relaxation) => relaxation.state !== 'going');
const limits = { largestForce: 2e-5, maxSteps: 800 };
const startOf = (key) => {
  const reference = relaxed.cases.find((item) => item.key === key);
  return { numbers: reference.atomic_numbers, positions: reference.start, charge: reference.charge, unpaired: reference.unpaired };
};
const relaxedHere = (key) => {
  let { state } = withThreads.startRelaxation(startOf(key), gfn2, limits);
  while (state === 'going') state = withThreads.stepRelaxation().state;
  return { state, ...withThreads.readRelaxation() };
};
const sameNumbers = (first, second) => first.length === second.length && first.every((value, index) => value === second[index]);

withThreads.orderRelaxation('hidden', 201, startOf('h2o'), gfn2, limits);
check(threadsStarted.length === 2 && threadsStarted[1].of === 'relaxations', 'the first order for a relaxation starts the thread of relaxations');
withThreads.orderRelaxation('shown', 202, startOf('ch3coo-'), gfn2, limits);
await arrival(() => endOf(201) && endOf(202));
const waterHere = relaxedHere('h2o');
const hidden = endOf(201);
check(relaxationNumbered(201).length === 1 && hidden.kind === 'hidden' && hidden.state === 'converged',
  'a hidden relaxation is told of once, where it arrives');
check(hidden.reached.steps === waterHere.steps && hidden.reached.energy === waterHere.energy && sameNumbers(hidden.reached.positions, waterHere.positions),
  'a molecule relaxed on the thread of relaxations arrives where it does on the thread that asks, to the bit');
const acetateHere = relaxedHere('ch3coo-');
const shown = relaxationNumbered(202);
const stepsShown = shown.map((relaxation) => relaxation.reached.steps);
check(shown.length === acetateHere.steps + 1 && stepsShown.every((steps, index) => steps === index),
  'a shown relaxation is told of after every step, from the start', `${stepsShown}`);
check(sameNumbers(endOf(202).reached.positions, acetateHere.positions), 'and arrives at the same place to the bit');

withThreads.orderRelaxation('hidden', 203, startOf('h2so4'), gfn2, limits);
withThreads.orderRelaxation('hidden', 204, startOf('h2o'), gfn2, limits);
withThreads.orderRelaxation('hidden', 205, startOf('o2'), gfn2, limits);
check(withThreads.cancelRelaxation(204) === true && withThreads.cancelRelaxation(999) === false,
  'a relaxation is called off by its number, and one that is not there is not');
await arrival(() => endOf(203) && endOf(205));
check(endOf(204) === undefined, 'nothing is told of a relaxation that was called off');

const noStart = { ...startOf('h2o'), unpaired: 1 };
withThreads.orderRelaxation('hidden', 206, noStart, gfn2, limits);
await arrival(() => endOf(206));
check(endOf(206).state === 'failed' && endOf(206).error.length > 0, 'a relaxation that cannot start is told of as failed, with its reason', JSON.stringify(endOf(206)).slice(0, 200));

// A thread that is gone (here its worker is ended from outside) is said to be gone, and
// the next order starts another.
await threadsStarted[0].worker.terminate();
withThreads.pictureThreadIsGone();
withThreads.orderPicture('at_rest', 3, startMolecule, startFrame.calculator, true);
check(threadsStarted.length === 3 && threadsStarted[2].of === 'pictures', 'after the thread of pictures is gone the next order starts a new one');
await arrival(() => pictureNumbered(3));
check(samePicture(pictureNumbered(3), pictureHere), 'and the new thread computes the same picture to the bit');

// A module loaded without a way to start threads refuses an order, and computes on the
// thread that asks as before.
let refusedOrder = null;
try {
  alone.orderPicture('at_rest', 1, startMolecule, startFrame.calculator, true);
} catch (error) {
  refusedOrder = error.message;
}
check(typeof refusedOrder === 'string' && refusedOrder.includes('could not be started'),
  'a module loaded without threads refuses an order for a picture and says why', String(refusedOrder));

console.log(failed ? `\n${failed} of ${checked} checks failed` : `\n${checked} checks passed`);
process.exit(failed ? 1 : 0);
