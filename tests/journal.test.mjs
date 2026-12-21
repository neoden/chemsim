// The journal of the page (app/src/journal.js) and its words (app/src/journal-words.js):
// what is one row, in what order the rows stand, how they are said and counted.
//   node tests/journal.test.mjs
import { createJournal, authorOf, actionsCounted, severalSaid, noteInShort, PERSON, AGENT, PAGE, SOMEONE_ELSE } from '../app/src/journal.js';
import { rowSaid, whatItRepeats, eventRowSaid } from '../app/src/journal-words.js';

let failed = 0;
function check(holds, what, why = '') {
  console.log(`${holds ? '  ok ' : 'FAIL '} ${what}`);
  if (!holds) {
    failed += 1;
    if (why) console.log(`      ${why}`);
  }
}

const kelvin = (amount) => ({ unit: 'K', amount });
const bohr = (amount) => ({ unit: 'bohr', amount });
const AMMONIA = ['N1', 'H4', 'H5', 'H6'];
// The page's names: an atom by its id, two atoms by both, more by a formula; a whole piece
// by the formula of the piece.
function nameOf(what) {
  if (typeof what === 'string') return what;
  if (Array.isArray(what)) return what.length > 2 ? 'NH₃' : what.join(' and ');
  if (what?.fragment_of === 'N1') return 'NH₃';
  if (what?.fragment_of === 'B1') return 'BH₃';
  return JSON.stringify(what);
}
const say = (actions) => rowSaid(actions, nameOf);
const one = (action) => say([action]);

// ---- the words of an action
{
  check(one({ action: 'push', what: { fragment_of: 'N1' }, toward: { fragment_of: 'B1' }, energy: { unit: 'kcal_mol', amount: 5 } }) === 'Pushed NH₃ at BH₃ · 5 kcal/mol',
    'a push says what was pushed at what, and how hard');
  check(one({ action: 'place', what: { fragment_of: 'N1' }, anchor: 'N1', at: { distance: { unit: 'A', amount: 4.23 }, from: 'B1' } }) === 'Placed N1 4.23 Å from B1',
    'a placing says the distance between the two atoms it was given');
  check(one({ action: 'thermalize', temperature: kelvin(300), seed: 7 }) === 'Thermal velocities 300 K', 'thermal velocities say their temperature');
  check(one({ action: 'set', thermostat: { temperature: kelvin(600), tau: { unit: 'fs', amount: 100 } } }) === 'Thermostat 600 K', 'a thermostat that is set says its temperature');
  check(one({ action: 'set', thermostat: null }) === 'Thermostat off', 'and one that is switched off says so');
  check(one({ action: 'set', wall: { center: bohr([0, 0, 0]), radius: bohr(10), k: { unit: 'Eh_bohr2', amount: 0.1 } } }) === 'Wall 5.29 Å', 'the wall says its radius in angstrom, in whatever unit it came');
  check(one({ action: 'set', dynamics: { dt: { unit: 'fs', amount: 0.25 } }, calculator: { settings: { solvent: 'water' } } }) === 'Time step 0.25 fs, solvent water',
    'several settings changed at once are one row', one({ action: 'set', dynamics: { dt: { unit: 'fs', amount: 0.25 } }, calculator: { settings: { solvent: 'water' } } }));
  check(one({ action: 'set', calculator: { settings: { solvent: null } } }) === 'No solvent', 'the solvent taken away');
  check(one({ action: 'remove', what: ['H1'] }) === 'Removed H1', 'a removal names what left');
  check(one({ action: 'add', molecule: 'water' }) === 'Added water', 'an addition names the molecule');
  check(one({ action: 'set_state', atoms: AMMONIA, velocities: { unit: 'au', amount: [] } }) === 'Velocities set for NH₃', 'a resolved action of a replayed journal is said as what it is');
  check(one({ action: 'something_new', with: 1 }) === 'Something new', 'an action the page does not know is named by its name');
}

// ---- what is one row
{
  const carried = { action: 'translate', atoms: AMMONIA, by: bohr([0.1, 0, 0]) };
  const turned = { action: 'rotate', atoms: AMMONIA, center: bohr([0, 0, 0]), axis: [0, 0, 1], angle: { unit: 'rad', amount: 0.1 } };
  check(whatItRepeats(carried) === whatItRepeats(turned), 'moving and turning the same atoms repeat one another');
  check(whatItRepeats(carried) !== whatItRepeats({ ...carried, atoms: ['B1', 'H1', 'H2', 'H3'] }), 'moving other atoms does not');
  check(whatItRepeats({ action: 'push' }) === null, 'a push repeats nothing: each is a row');
  check(say([carried, carried, carried]) === 'Moved NH₃', 'a molecule carried in many small moves was moved');
  check(say([turned, turned]) === 'Turned NH₃', 'one turned in many was turned');
  check(say([carried, turned, carried]) === 'Moved and turned NH₃', 'and one that was both says both');
  const cooler = { action: 'set', thermostat: { temperature: kelvin(200) } };
  const warmer = { action: 'set', thermostat: { temperature: kelvin(450) } };
  check(whatItRepeats(cooler) === whatItRepeats(warmer) && say([cooler, warmer]) === 'Thermostat 450 K', 'a setting changed twice at one moment has its last value');
  check(whatItRepeats(cooler) !== whatItRepeats({ action: 'set', wall: null }), 'another setting is another row');
}

// ---- the journal: rows, their order, their counts
{
  const journal = createJournal();
  const carried = { action: 'translate', atoms: AMMONIA, by: bohr([0.1, 0, 0]) };
  const wall = (radius) => ({ action: 'set', wall: { radius: bohr(radius) } });
  const add = (step, time, by, action) => journal.addAction({ time, step, by, action, repeats: whatItRepeats(action) }, say);

  add(0, 0, PAGE, { action: 'thermalize', temperature: kelvin(300), seed: 7 });
  // a molecule carried by hand: a move and the wall that follows it, eight times
  for (let move = 0; move < 8; move += 1) {
    add(0, 0, PERSON, carried);
    add(0, 0, PAGE, wall(10 + move));
  }
  const atZero = journal.entries();
  check(atZero.length === 3 && atZero.map((entry) => entry.text).join(' | ') === 'Thermal velocities 300 K | Moved NH₃ | Wall 9.00 Å',
    'eight moves of one drag are one row, and so are the eight walls that followed them', atZero.map((entry) => entry.text).join(' | '));
  check(atZero[1].actions.length === 8 && atZero[1].by === PERSON, 'the row keeps the actions it stands for');

  const rearrangedBefore = journal.rearranged();
  add(0, 0, AGENT, carried);
  check(journal.entries().length === 4 && journal.entries()[3].by === AGENT, 'the same move by another author is a row of its own');
  journal.addEvent({ time: 199.5, step: 399, text: 'Bond B1–N1 formed' });
  add(800, 400, PERSON, carried);
  check(journal.entries().length === 6 && journal.entries()[5].text === 'Moved NH₃', 'and the same move at a later moment is another row');
  check(journal.rearranged() === rearrangedBefore, 'entries at the end do not rearrange the journal');

  const note = journal.addNote({ time: 199.5, step: 399, by: AGENT, text: 'The lone pair reaches into boron here.', view: { selection: null } });
  const order = journal.entries().map((entry) => `${entry.time} ${entry.kind}`).join(', ');
  check(order === '0 action, 0 action, 0 action, 0 action, 199.5 event, 199.5 note, 400 action', 'a note pinned to a past moment stands after what happened at that moment', order);
  check(journal.rearranged() === rearrangedBefore + 1, 'which rearranges the journal');
  check(journal.note(note.id)?.view.selection === null, 'a note is found by its id, with what it remembers');
  journal.removeNote(note.id);
  check(journal.note(note.id) === null && journal.entries().length === 6, 'and can be taken away');

  const all = journal.entries();
  const actionsAtZero = all.filter((entry) => entry.kind === 'action' && entry.time === 0);
  check(actionsCounted(actionsAtZero) === '2 actions', 'actions of two authors are counted without an author; what the page did by itself is not counted', actionsCounted(actionsAtZero));
  check(actionsCounted(actionsAtZero.filter((entry) => entry.by !== AGENT)) === '1 action by you', 'actions of the person alone are theirs');
  check(actionsCounted(actionsAtZero.filter((entry) => entry.by === AGENT)) === '1 agent action', 'and those of the agent alone, the agent\'s');
  check(actionsCounted(actionsAtZero.filter((entry) => entry.by === PAGE)) === '2 page actions', 'what the page did is counted where nothing else was done');

  journal.clear();
  check(journal.entries().length === 0, 'another world has an empty journal');
}

// ---- a mark of the strip that stands for several things
{
  const formed = { kind: 'event', text: 'Bond B1–N1 formed' };
  const broke = { kind: 'event', text: 'Bond B1–N1 broke' };
  const pushed = { kind: 'action', by: AGENT, text: 'Pushed NH₃ at BH₃ · 5 kcal/mol' };
  const moved = { kind: 'action', by: PERSON, text: 'Moved NH₃' };
  const note = { kind: 'note', by: AGENT, text: 'The lone pair of nitrogen reaches into boron here. From now on one level holds them.' };
  check(severalSaid([formed]) === 'Bond B1–N1 formed', 'one event is said by its own words');
  check(severalSaid([note]) === '“The lone pair of nitrogen reaches in…”', 'one note by its beginning', severalSaid([note]));
  check(noteInShort('Short.') === '“Short.”', 'a short note whole');
  check(severalSaid([formed, note]) === 'Bond B1–N1 formed · 1 note', 'an event and a note: the event first');
  check(severalSaid([formed, broke, formed]) === 'Bond B1–N1 formed · and 2 more', 'several events: the first, and how many more');
  check(severalSaid([pushed, pushed, pushed]) === '3 agent actions', 'actions of one author are counted with the author');
  check(severalSaid([pushed, moved, note, note]) === '2 actions · 2 notes', 'actions of two authors and notes are counted');
}

// ---- events, and the names of authors
{
  const at = { step: 399, time: { unit: 'fs', amount: 199.5 } };
  check(eventRowSaid({ type: 'bond-formed', atoms: ['N1', 'B1'], at }) === 'Bond B1–N1 formed', 'a bond has one name whichever atom the engine names first');
  check(eventRowSaid({ type: 'bond-broken', atoms: ['B1', 'N1'], at }) === 'Bond B1–N1 broke', 'when it forms and when it breaks');
  check(eventRowSaid({ type: 'composition', to: 'BH6N', at }) === null, 'a change of composition is no row: the bond that made it is');
  check(authorOf('user') === PERSON && authorOf('ai') === AGENT && authorOf('auto') === PAGE && authorOf('scenario') === SOMEONE_ELSE,
    'the authors of the engine\'s journal are the person, the agent, the page, or someone else');
}

console.log(failed ? `\n${failed} checks FAILED` : '\nall checks passed');
process.exit(failed ? 1 : 0);
