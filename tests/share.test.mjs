// Shared links (app/src/share.js): a scenario packed into a link and read back, links that
// cannot be read, the scenario of a 'view', and the view a link comes with.
//   node tests/share.test.mjs
import { linkOf, scenarioOfFragment, sharedKindOf, packed, unpacked, lengthSaid, scenarioOfView, viewRead } from '../app/src/share.js';

let failed = 0;
function check(holds, what, why = '') {
  console.log(`${holds ? '  ok ' : 'FAIL '} ${what}`);
  if (!holds) {
    failed += 1;
    if (why) console.log(`      ${why}`);
  }
}

// What reading a link says when it refuses it, or null if it reads it.
async function refusal(fragment) {
  try {
    await scenarioOfFragment(fragment);
    return null;
  } catch (error) {
    return error.message;
  }
}

const MODEL = { calculator: { name: 'GFN2-xTB' }, dynamics: { dt: { unit: 'fs', amount: 0.5 } } };
const SCENARIO = {
  format: 'chemsim-scenario/1',
  model: MODEL,
  world: { positions: { unit: 'bohr', amount: [[0.1234567890123456, -2.5, 3e-9]] } },
  meta: { page: { name: 'Аннулен Мёбиуса · C₁₂H₁₂', shared: 'moment' } },
};

// ---- a link and back
{
  const link = await linkOf('https://chemsim.example/app/index.html?mol=h2o&speed=0#s=old', SCENARIO);
  const [address, letters] = link.split('#s=');
  check(address === 'https://chemsim.example/app/index.html', 'a link is the address of the page without what it had after "?" and "#"', address);
  check(/^[A-Za-z0-9_-]+$/.test(letters), 'the world is written in the letters an address may have');
  const back = await scenarioOfFragment(new URL(link).hash);
  check(JSON.stringify(back) === JSON.stringify(SCENARIO), 'it reads back as the scenario it was made of, every digit and every letter of the name');
  check(sharedKindOf(back) === 'moment', 'and says which kind of link it is');
  check(sharedKindOf({ ...SCENARIO, meta: {} }) === null && sharedKindOf({ ...SCENARIO, meta: { page: { shared: 'all' } } }) === null,
    'a scenario that does not say, or says something else, is of no kind');
  const long = JSON.stringify({ ...SCENARIO, replay: Array.from({ length: 200 }, (_, place) => ({ at: place, do: 'the same action again' })) });
  check((await packed(long)).length < long.length / 5, 'what repeats is packed small');
  check(await unpacked(await packed('')) === '', 'nothing at all packs and unpacks as well');
}

// ---- links that cannot be read
{
  const link = await linkOf('https://chemsim.example/', SCENARIO);
  const fragment = new URL(link).hash;
  check(await scenarioOfFragment('') === null && await scenarioOfFragment('#') === null && await scenarioOfFragment('#about') === null,
    'an address with nothing after "#", or with something else, shares nothing');
  const cutShort = await refusal(fragment.slice(0, -20));
  check(/^The link is damaged/.test(cutShort ?? ''), 'a link cut short is refused in words for the person', cutShort);
  check(/^The link is damaged/.test(await refusal('#s=') ?? ''), 'so is one with nothing in it');
  check(/^The link is damaged/.test(await refusal(`${fragment}%20`) ?? ''), 'and one with letters no link has');
  check(/^The link is damaged/.test(await refusal(`#s=${await packed('BH3')}`) ?? ''), 'and one that holds no JSON');
  const notScenario = await refusal(`#s=${await packed('{"molecules": []}')}`);
  check(/does not hold a scenario of the engine/.test(notScenario ?? ''), 'JSON that is no scenario of the engine is refused as that', notScenario);
  const unnamed = await scenarioOfFragment(`#s=${await packed(JSON.stringify({ format: 'chemsim-scenario/1', model: MODEL }))}`);
  check(unnamed.meta.page.name === 'Shared world', 'a scenario without a name is given one');
  const huge = await packed('0'.repeat(20 * 1024 * 1024));
  check(huge.length < 40000 && /^The link is damaged/.test(await refusal(`#s=${huge}`) ?? ''), 'a short link that unpacks to twenty megabytes is not unpacked to the end');
}

// ---- how long a link is said to be
{
  check(lengthSaid(840) === '840' && lengthSaid(1000) === '1.0k' && lengthSaid(3249) === '3.2k' && lengthSaid(12434) === '12.4k', 'lengths are said in characters, and in thousands from a thousand on');
}

// ---- a 'view'
{
  const atoms = [
    { id: 'O1', element: 'O', position: [0, 0, 0.22166367612345678] },
    { id: 'H1', element: 'H', position: [0, 1.4309012345678901, -0.88665470449382713] },
    { id: 'H2', element: 'H', position: [-1e-9, -1.4309012345678901, -0.88665470449382713] },
  ];
  const scenario = scenarioOfView({ model: MODEL, atoms, charge: -1, unpaired: 1, temperature: 250, seed: 77 });
  const [build, warm] = scenario.setup;
  check(scenario.format === 'chemsim-scenario/1' && scenario.model === MODEL && scenario.setup.length === 2 && !scenario.world,
    'a view is a scenario that builds its world: it has the model and two actions');
  check(build.action === 'add_atoms' && JSON.stringify(build.atoms) === '[{"id":"O1","element":"O"},{"id":"H1","element":"H"},{"id":"H2","element":"H"}]'
    && build.world_charge === -1 && build.world_unpaired === 1, 'the first puts the atoms in, under their names, with the charge and the spin of the world');
  check(JSON.stringify(build.positions) === '{"unit":"A","amount":[[0,0,0.1173],[0,0.7572,-0.4692],[0,-0.7572,-0.4692]]}',
    'where they stand is written in angstrom to four digits, and a minus zero as zero', JSON.stringify(build.positions));
  check(JSON.stringify(warm) === '{"action":"thermalize","temperature":{"unit":"K","amount":250},"seed":77}', 'the second gives them thermal velocities from the seed');
  check(!JSON.stringify(scenario).includes('velocities'), 'no velocity is written');
}

// ---- the view a link comes with
{
  const now = {
    camera: { yaw: 0.6, pitch: 0.3, distance: 10 }, cut: { on: false, depth: 0, field: 'psi' }, selection: { atoms: ['N1'] },
    orbital: 3, mode: 'orbital', body: true, names: true, charges: false, skeleton: false, wallRing: true, equiVolts: 1, espRange: 'fixed',
  };
  const shared = {
    camera: { yaw: 1.1, pitch: -0.4, distance: 23 }, cut: { on: true, depth: 1.5, field: 'rho' }, selection: { pieceOf: 'B1' },
    orbital: 5, mode: 'esp', body: false, names: false, charges: true, skeleton: true, wallRing: false, equiVolts: 2.5, espRange: 'own',
  };
  check(JSON.stringify(viewRead(shared, now)) === JSON.stringify(shared), 'a view that is written right is read as it is written');
  check(viewRead(undefined, now) === null && viewRead('front', now) === null, 'a link with no view has none');
  const wrong = {
    camera: { yaw: 'left', pitch: Infinity, distance: -4, target: 'elsewhere' }, cut: { on: 1, depth: null, field: 'phi' },
    selection: { atoms: ['N1', 'B1', 'H1'] }, orbital: -2, mode: 'x-ray', body: 'yes', names: 0, charges: null, skeleton: 'on', wallRing: {},
    equiVolts: 1000, espRange: 'wide', more: 'of what a view does not have',
  };
  check(JSON.stringify(viewRead(wrong, now)) === JSON.stringify({ ...now, selection: null }),
    'whatever is not written right is taken from the view of the page, and what a view does not have is left out', JSON.stringify(viewRead(wrong, now)));
  check(JSON.stringify(viewRead({ selection: { atoms: ['N1', 'B1'] } }, now).selection) === '{"atoms":["N1","B1"]}'
    && viewRead({ selection: { atoms: [] } }, now).selection === null && viewRead({ selection: { pieceOf: 7 } }, now).selection === null,
    'a selection is one atom, two atoms or a piece, or nothing');
  check(viewRead({ camera: { yaw: 2 } }, now).camera.pitch === 0.3 && viewRead({ camera: { yaw: 2 } }, now).camera.yaw === 2, 'a view written in part is read in part');
}

console.log(failed ? `\n${failed} failed` : '\nall passed');
process.exitCode = failed ? 1 : 0;
