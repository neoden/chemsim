// A scenario put on another method (app/src/methods.js), without a browser:
//   node tests/methods.test.mjs
//  1. the calculator is the other method's, with the accuracy and the electronic temperature
//     the scenario had, and with its solvent only if the method has one;
//  2. what was done in the scenario stays, less what the method cannot be told: a solvent;
//  3. the scenario given is not changed, and going there and back gives a world in vacuum.
// That the engine starts what comes out is checked in the browser (tests/gxtb-check.html).
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { METHODS, methodNamed, scenarioOnMethod, GFN2_XTB, G_XTB } from '../app/src/methods.js';

let checks = 0;
function ok(condition, message) {
  assert.ok(condition, message);
  checks += 1;
  console.log('  ok  ' + message);
}

const example = JSON.parse(readFileSync(new URL('../engine/core/examples/bh3-nh3.json', import.meta.url)));
// The example as a world in water, with things done in it later: the solvent changed, the
// thermostat and the solvent changed together, a molecule pushed.
const inWater = structuredClone(example);
inWater.model.calculator.settings.solvent = 'water';
inWater.meta = { ...(inWater.meta ?? {}), check: { energy: -7.1 } };
const fs = (amount) => ({ unit: 'fs', amount });
inWater.replay = [
  { at: fs(10), by: 'person', do: { action: 'set', calculator: { settings: { solvent: 'hexane' } } } },
  { at: fs(20), by: 'person', do: { action: 'set', thermostat: null, calculator: { settings: { solvent: null, electronic_temperature: { unit: 'K', amount: 600 } } } } },
  { at: fs(30), by: 'agent', do: { action: 'translate', atoms: ['N1'], by: { unit: 'A', amount: [0.1, 0, 0] } } },
];
const untouched = JSON.stringify(inWater);

console.log('the methods');
ok(METHODS.map((method) => method.name).join() === 'GFN2-xTB,g-xTB', 'the page offers GFN2-xTB and g-xTB');
ok(methodNamed('g-xTB').hasSolvent === false && methodNamed('GFN2-xTB').hasSolvent === true, 'g-xTB has no solvent, GFN2-xTB has');
ok(methodNamed('something else').name === GFN2_XTB && methodNamed(null).name === GFN2_XTB, 'a name the page does not know is GFN2-xTB');

console.log('a scenario on g-xTB');
const onGxtb = scenarioOnMethod(inWater, G_XTB);
ok(JSON.stringify(inWater) === untouched, 'the scenario given is not changed');
ok(onGxtb.model.calculator.name === 'g-xTB', 'its calculator is g-xTB');
ok(JSON.stringify(Object.keys(onGxtb.model.calculator.settings)) === '["scf_accuracy","electronic_temperature"]',
  'with the accuracy and the electronic temperature, and no solvent');
ok(onGxtb.model.calculator.settings.scf_accuracy === inWater.model.calculator.settings.scf_accuracy, 'the accuracy is the one it had');
ok(JSON.stringify(onGxtb.model.dynamics) === JSON.stringify(inWater.model.dynamics) && JSON.stringify(onGxtb.setup) === JSON.stringify(inWater.setup),
  'the dynamics and the setup are as they were');
ok(onGxtb.replay.length === 2, 'the action that only changed the solvent is left out');
ok(onGxtb.replay[0].do.thermostat === null && JSON.stringify(onGxtb.replay[0].do.calculator) === '{"settings":{"electronic_temperature":{"unit":"K","amount":600}}}',
  'the action that changed more keeps the rest: the thermostat and the electronic temperature');
ok(JSON.stringify(onGxtb.replay[1]) === JSON.stringify(inWater.replay[2]) && onGxtb.replay[0].at.amount === 20, 'the other actions stay at their times');
ok(onGxtb.meta.check === undefined && onGxtb.meta.about === inWater.meta.about, 'the energy recorded for the start is left out, the rest of the notes stay');

console.log('and back');
const back = scenarioOnMethod(onGxtb, GFN2_XTB);
ok(back.model.calculator.name === 'GFN2-xTB' && back.model.calculator.settings.solvent === null, 'back on GFN2-xTB the world is in vacuum');
const same = scenarioOnMethod(inWater, GFN2_XTB);
ok(same.model.calculator.settings.solvent === 'water' && same.replay.length === 3, 'a scenario put on the method it has keeps its solvent and all its actions');

console.log(`${checks} checks passed`);
