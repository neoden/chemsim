// What can be done with what is selected (app/src/actions.js), its words
// (app/src/action-words.js), and the names of the pieces of the world (app/src/names.js).
//   node tests/actions.test.mjs
import { actionsRead, offersFor, unitOf, valuesOfExample, written, writtenBare } from '../app/src/actions.js';
import { ONE_AT_A_TIME, inTheOrderOfTheList, labelOfAction, labelOfField, doneTo, titleOf, thermalEnergy, collisionSaid } from '../app/src/action-words.js';
import { createNames, tellingAtomOf } from '../app/src/names.js';

let failed = 0;
function check(holds, what, why = '') {
  console.log(`${holds ? '  ok ' : 'FAIL '} ${what}`);
  if (!holds) {
    failed += 1;
    if (why) console.log(`      ${why}`);
  }
}

// ---- a description as the engine's `describe` answers it: three of its actions, cut to
// what matters here, and one it does not have, which the page has never heard of
const selector = { allOf: [{ $ref: '#/$defs/selector' }], description: 'atoms' };
const amount = (definition, description) => ({ allOf: [{ $ref: `#/$defs/${definition}` }], type: 'object', description });
const DESCRIPTION = {
  described: [
    {
      name: 'remove',
      about: 'Takes atoms out of the world.',
      written: {
        properties: {
          action: { enum: ['remove'] },
          what: selector,
          charge: { type: 'integer', description: 'the charge the atoms take with them' },
          unpaired: { type: 'integer', description: 'the unpaired electrons they take' },
        },
        required: ['action', 'what', 'charge'],
      },
      example: { do: { action: 'remove', what: { fragment_of: 'B1' }, charge: 0 } },
    },
    {
      name: 'place',
      about: 'Moves atoms so that a point of theirs lands at a target.',
      written: {
        properties: {
          action: { enum: ['place'] },
          what: selector,
          at: { anyOf: [{ $ref: '#/$defs/length_xyz' }, { type: 'object' }], description: 'where the anchor lands' },
          may_bond: { type: 'boolean', description: 'the atoms may bond' },
        },
        required: ['action', 'what', 'at'],
      },
      example: { do: { action: 'place', what: { fragment_of: 'B1' }, at: { from: 'N1', distance: { unit: 'A', amount: 4 } } } },
    },
    {
      name: 'push',
      about: 'Sends atoms at a target with a collision energy.',
      written: {
        properties: {
          action: { enum: ['push'] },
          what: selector,
          toward: selector,
          energy: amount('energy', 'the collision energy'),
          impact: amount('length', 'how far off centre'),
          side: { allOf: [{ $ref: '#/$defs/point' }], description: 'which way off centre' },
        },
        required: ['action', 'what', 'toward', 'energy'],
      },
      example: { do: { action: 'push', what: { fragment_of: 'N1' }, toward: { fragment_of: 'B1' }, energy: { unit: 'kcal_mol', amount: 3 } } },
    },
    {
      name: 'thermalize',
      about: 'Gives atoms thermal velocities.',
      written: {
        properties: {
          action: { enum: ['thermalize'] },
          temperature: amount('temperature', 'the temperature'),
          seed: { type: 'integer', minimum: 0, description: 'the same seed gives the same velocities' },
          what: selector,
        },
        required: ['action', 'temperature', 'seed'],
      },
      example: { do: { action: 'thermalize', temperature: { unit: 'K', amount: 300 }, seed: 7 } },
    },
    {
      name: 'shake',
      about: 'Shakes molecules, each on its own.',
      written: {
        properties: {
          action: { enum: ['shake'] },
          molecules: { type: 'array', items: { $ref: '#/$defs/selector' }, description: 'the molecules to shake' },
          temperature: amount('temperature', 'the temperature'),
          duration: amount('time', 'how long'),
          seed: { type: 'integer', minimum: 0, description: 'the seed' },
          charges: { type: 'array', items: { type: 'integer' }, description: 'the charge of each' },
        },
        required: ['action', 'molecules', 'temperature', 'duration', 'seed'],
      },
      example: { do: { action: 'shake', molecules: [{ fragment_of: 'N1' }], temperature: { unit: 'K', amount: 300 }, duration: { unit: 'fs', amount: 20 }, seed: 1 } },
    },
    {
      name: 'set',
      about: 'Changes how the world is computed.',
      written: { properties: { action: { enum: ['set'] }, world_charge: { type: 'integer', description: 'the charge' } }, required: ['action'] },
      example: { do: { action: 'set', world_charge: 0 } },
    },
    {
      name: 'freeze_out',
      about: 'Holds atoms still for a while.',
      written: {
        properties: {
          action: { enum: ['freeze_out'] },
          what: selector,
          hold_for: amount('time', 'how long they are held'),
          gently: { type: 'boolean', description: 'let them go slowly' },
        },
        required: ['action', 'what', 'hold_for'],
      },
      example: { do: { action: 'freeze_out', what: 'N1', hold_for: { unit: 'ps', amount: 2 } } },
    },
  ],
  $defs: {
    selector: { description: 'Atoms.' },
    point: { description: 'A place.' },
    energy: { type: 'object', properties: { unit: { enum: ['kcal_mol', 'kJ_mol', 'eV', 'Eh'] }, amount: { type: 'number' } } },
    length: { type: 'object', properties: { unit: { enum: ['A', 'bohr'] }, amount: { type: 'number' } } },
    length_xyz: { type: 'object', properties: { unit: { enum: ['A', 'bohr'] }, amount: { type: 'array' } } },
    temperature: { type: 'object', properties: { unit: { enum: ['K'] }, amount: { type: 'number' } } },
    time: { type: 'object', properties: { unit: { enum: ['fs', 'ps'] }, amount: { type: 'number' } } },
  },
};

const actions = actionsRead(DESCRIPTION);
const AMMONIA = { selector: { fragment_of: 'N1' }, atoms: ['N1', 'H4', 'H5', 'H6'] };
const BORANE = { selector: { fragment_of: 'B1' }, atoms: ['B1', 'H1', 'H2', 'H3'] };
const NITROGEN = { selector: 'N1', atoms: ['N1'] };
const BORON = { selector: 'B1', atoms: ['B1'] };
const NOTHING = { pieces: [], atoms: [] };
const AN_ATOM = { pieces: [AMMONIA], atoms: [NITROGEN] };
const A_PIECE = { pieces: [AMMONIA], atoms: [] };
// boron was selected first, nitrogen second: ammonia is the one that is moved
const A_PAIR = { pieces: [AMMONIA, BORANE], atoms: [NITROGEN, BORON] };
const TWO_IN_ONE = { pieces: [AMMONIA], atoms: [{ selector: 'H5', atoms: ['H5'] }, { selector: 'H4', atoms: ['H4'] }] };

function nameOf(what) {
  if (typeof what === 'string') return what;
  if (Array.isArray(what)) return what.map(nameOf).join(' and ');
  if (what.fragment_of === 'N1') return 'NH₃';
  if (what.fragment_of === 'B1') return 'BH₃';
  return JSON.stringify(what);
}
const named = (subject) => (subject.selector === null ? 'all atoms' : nameOf(subject.selector));
const offers = (selected) => inTheOrderOfTheList(offersFor(actions, selected, ONE_AT_A_TIME));
const listed = (selected) => offers(selected).map((offer) => `${labelOfAction(offer.action.name)} (${doneTo(offer, named)})`).join(' | ');
const offerOf = (selected, name) => offers(selected).find((offer) => offer.action.name === name);
const chosenFirst = (offer) => offer.takes.map((take) => take.chosen);

// ---- how the fields of an action are read
{
  const push = actions.find((action) => action.name === 'push');
  const kinds = push.fields.map((field) => `${field.name}: ${field.kind}${field.required ? '' : '?'}`).join(', ');
  check(kinds === 'what: atoms, toward: atoms, energy: amount, impact: amount?, side: other?', 'a field is atoms, an amount, a whole number, yes or no, or something else', kinds);
  const energy = push.fields.find((field) => field.name === 'energy');
  check(energy.measures === 'energy' && energy.units.join(' ') === 'kcal_mol kJ_mol eV Eh' && energy.about === 'the collision energy', 'an amount has its units and the engine\'s words for it');
  const shake = actions.find((action) => action.name === 'shake');
  check(shake.fields.find((field) => field.name === 'molecules').kind === 'molecules', 'a list of selectors is a list of molecules');
  check(shake.fields.find((field) => field.name === 'seed').minimum === 0, 'a whole number keeps the least it may be');
  check(shake.fields.find((field) => field.name === 'charges').kind === 'other', 'a list of numbers is nothing the page asks for');
}

// ---- what is offered for what is selected
{
  check(listed(NOTHING) === 'Heat (all atoms)', 'with nothing selected: what needs no atoms named', listed(NOTHING));
  check(listed(A_PIECE) === 'Heat (NH₃) | Shake (NH₃) | Freeze out (NH₃) | Remove (NH₃)', 'for a molecule', listed(A_PIECE));
  check(listed(AN_ATOM) === 'Heat (NH₃ or N1) | Shake (NH₃) | Freeze out (NH₃ or N1) | Remove (NH₃ or N1)', 'for an atom: its molecule or itself; only a molecule is shaken', listed(AN_ATOM));
  check(listed(A_PAIR) === 'Push together (NH₃ → BH₃) | Heat (both) | Shake (each) | Freeze out (both) | Remove (NH₃ or BH₃)',
    'for two atoms in two molecules: one pushed at the other, both heated, each shaken, one taken out', listed(A_PAIR));
  check(listed(TWO_IN_ONE).startsWith('Push together (H5 → H4) | Heat (NH₃ or H5)'), 'for two atoms of one molecule: one atom pushed at the other', listed(TWO_IN_ONE));
  const names = offers(A_PAIR).map((offer) => offer.action.name);
  check(!names.includes('place') && !names.includes('set'), 'an action that must have what no form asks for, or takes no atoms, is not offered');
  check(names.includes('freeze_out') && names.indexOf('freeze_out') < names.indexOf('remove'), 'an action the page has never heard of is offered, before what takes things out');
  check(labelOfAction('freeze_out') === 'Freeze out' && labelOfField('freeze_out', 'hold_for') === 'Hold for', 'and is called by the engine\'s names for it and its fields');
}

// ---- the form, and the action that is written from it
{
  const push = offerOf(A_PAIR, 'push');
  check(push.values.map((field) => field.name).join(' ') === 'energy impact', 'the form of a push asks for its energy and how far off centre; not for a point');
  check(unitOf(push, push.values[0]) === 'kcal_mol' && valuesOfExample(push).energy === '3' && valuesOfExample(push).impact === '',
    'a field is asked in the unit of the engine\'s example and starts with its value; one the example lacks is empty');
  const asked = written(push, [0, 1], { energy: ' 5,5 ', impact: '' });
  check(JSON.stringify(asked.action) === '{"action":"push","what":{"fragment_of":"N1"},"toward":{"fragment_of":"B1"},"energy":{"unit":"kcal_mol","amount":5.5}}',
    'the action is written as the engine takes it; what may be left out and is empty is not written', JSON.stringify(asked));
  const swapped = written(push, [1, 0], { energy: '1' }).action;
  check(swapped.what.fragment_of === 'B1' && swapped.toward.fragment_of === 'N1', 'what is pushed and at what can be the other way round');
  check(written(push, [0, 1], { energy: 'much' }).problem.why === 'is not a number', 'what is not a number is a problem of its field');
  check(written(push, [0, 1], { energy: '' }).problem.why === 'is needed', 'and so is a field that must be there and is empty');

  const heat = offerOf(A_PAIR, 'thermalize');
  check(JSON.stringify(written(heat, [0], { temperature: '450', seed: '12' }).action)
    === '{"action":"thermalize","what":[{"fragment_of":"N1"},{"fragment_of":"B1"}],"temperature":{"unit":"K","amount":450},"seed":12}', 'both molecules heated are one selector of two');
  check(written(heat, [0], { temperature: '450', seed: '-1' }).problem.why === 'is at least 0' && written(heat, [0], { temperature: '450', seed: '1.5' }).problem.why === 'is a whole number',
    'a whole number is held to what the engine says of it');
  const heatAll = offerOf(NOTHING, 'thermalize');
  check(written(heatAll, [0], { temperature: '300', seed: '1' }).action.what === undefined, 'with nothing selected the atoms are not written: the engine takes all');

  const shake = offerOf(A_PAIR, 'shake');
  check(JSON.stringify(writtenBare(shake, [0]).molecules) === '[{"fragment_of":"N1"},{"fragment_of":"B1"}]' && JSON.stringify(writtenBare(shake, [1]).molecules) === '[{"fragment_of":"N1"}]',
    'molecules shaken are a list, each an item of its own; or one');

  const remove = offerOf(A_PAIR, 'remove');
  check(JSON.stringify(writtenBare(remove, chosenFirst(remove))) === '{"action":"remove","what":{"fragment_of":"N1"}}', 'taking out is of one thing unless the person chooses several');
  check(remove.takes[0].choices.length === 5 && remove.takes[0].choices[4].isSeveral, 'both at once is the last choice');

  const freeze = offerOf(AN_ATOM, 'freeze_out');
  check(JSON.stringify(written(freeze, [1], { hold_for: '2', gently: 'yes' }).action) === '{"action":"freeze_out","what":"N1","hold_for":{"unit":"ps","amount":2},"gently":true}',
    'the unknown action is written from its form like any other');
}

// ---- the words of the card
{
  const push = offerOf(A_PAIR, 'push');
  check(titleOf(writtenBare(push, [0, 1]), nameOf) === 'Push NH₃ at BH₃', 'the title of a push');
  check(titleOf(writtenBare(offerOf(NOTHING, 'thermalize'), [0]), nameOf) === 'Heat all atoms', 'of heating everything');
  check(titleOf(writtenBare(offerOf(A_PAIR, 'shake'), [0]), nameOf) === 'Shake NH₃ and BH₃', 'of shaking two');
  check(titleOf(writtenBare(offerOf(A_PIECE, 'freeze_out'), [0]), nameOf) === 'Freeze out NH₃', 'of an action the page has no words for');
  check(labelOfField('push', 'energy') === 'Collision energy' && labelOfField('push', 'impact') === 'Aim off centre by', 'the fields of a push have the page\'s words');
  check(Math.abs(thermalEnergy(300) - 0.894) < 0.001, 'a thermal collision at 300 K is 0.9 kcal/mol');
  check(collisionSaid(0.9, 300) === 'Typical thermal collision at 300 K' && collisionSaid(5, 300) === '5.6 × a thermal collision at 300 K'
    && collisionSaid(0.3, 300) === '0.3 × a thermal collision at 300 K' && collisionSaid(null, 300) === '', 'a collision energy is said against the thermal one');
}

// ---- the names of the pieces
{
  const formulaSaid = (elements) => {
    const counts = {};
    for (const element of elements) counts[element] = (counts[element] ?? 0) + 1;
    return Object.keys(counts).sort().map((element) => element + (counts[element] > 1 ? counts[element] : '')).join('');
  };
  const names = createNames({ formulaSaid });
  const water = (number, hydrogens) => ({ atoms: [`O${number}`, ...hydrogens], elements: ['O', 'H', 'H'] });
  const ammonia = { atoms: ['N1', 'H5', 'H6', 'H7'], elements: ['N', 'H', 'H', 'H'] };
  const complex = { atoms: ['Ru1', 'C1', 'C2', 'O3', 'O4'], elements: ['Ru', 'C', 'C', 'O', 'O'] };
  names.register('H₂O, water', water(1, ['H1', 'H2']).atoms);
  names.register('NH₃, ammonia', ammonia.atoms);
  names.register('dicarbonylruthenium', complex.atoms);
  const said = (pieces) => names.of(pieces).map((one) => `${one.short} / ${one.full}`).join(' | ');

  check(said([water(1, ['H1', 'H2']), ammonia]) === 'H₂O / H₂O, water | NH₃ / NH₃, ammonia', 'a molecule that came under a name: its short name is the part before the comma', said([water(1, ['H1', 'H2']), ammonia]));
  check(said([complex]) === 'molecule Ru1 / dicarbonylruthenium', 'a name that is long: "molecule" and the atom that tells it best', said([complex]));
  check(tellingAtomOf(water(1, ['H1', 'H2'])) === 'O1' && tellingAtomOf({ atoms: ['C1', 'O1'], elements: ['C', 'O'] }) === 'O1', 'that atom is of the rarest element, of the heavier of two as rare');

  names.register('H₂O, water', water(2, ['H3', 'H4']).atoms);
  check(said([water(1, ['H1', 'H2']), water(2, ['H3', 'H4'])]) === 'H₂O (O1) / H₂O, water (O1) | H₂O (O2) / H₂O, water (O2)', 'two of one name are told apart by an atom');

  const joined = { atoms: ['O1', 'H1', 'H2', 'N1', 'H5', 'H6', 'H7'], elements: ['O', 'H', 'H', 'N', 'H', 'H', 'H'] };
  check(said([joined]) === 'H5NO (O1) / H5NO (O1)', 'what a reaction made is its formula with an atom', said([joined]));
  check(said([{ atoms: ['H9'], elements: ['H'] }]) === 'H9 / H9', 'a lone atom is its id');

  names.rename(water(2, ['H3', 'H4']).atoms, ' guest ');
  check(said([water(1, ['H1', 'H2']), water(2, ['H3', 'H4'])]) === 'H₂O / H₂O, water | guest / guest · H₂O, water' && names.labelOf(water(2, ['H3', 'H4']).atoms) === 'guest',
    'a label of the person\'s own is the short name, and the other water needs no atom', said([water(1, ['H1', 'H2']), water(2, ['H3', 'H4'])]));
  names.rename(joined.atoms, 'adduct');
  check(said([joined]) === 'adduct / adduct', 'what a reaction made can be given a label too');
  names.rename(joined.atoms, '');
  check(said([joined]) === 'H5NO (O1) / H5NO (O1)', 'an empty label takes it away');
  const before = names.changes();
  names.clear();
  check(said([ammonia]) === 'H3N (N1) / H3N (N1)' && names.changes() > before, 'another world knows none of the names');
}

console.log(failed ? `\n${failed} checks FAILED` : '\nall checks passed');
process.exit(failed ? 1 : 0);
