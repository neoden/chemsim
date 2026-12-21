// The "Selected" block at the top of the right column: what is selected in the world, and
// what is known of it. Of an atom: its charge and what it is bonded to. Of two atoms: how
// far apart they are, whether they are bonded and since when, the bond order; and, when
// they are in two molecules, two sliders that arrange the molecules. Of a piece: how many
// atoms it has and its charge, and a way to give it a name. In its head: "Do…", the list of
// what can be done with what is selected.
import { fmt, timeText } from './format.js';

// A charge or another number that is read with its sign: +0.24, −0.43.
function signed(value, digits) {
  const written = fmt(value, digits);
  return value > 0 ? `+${written}` : written;
}

function element(tag, className, text = '') {
  const made = document.createElement(tag);
  if (className) made.className = className;
  made.textContent = text;
  return made;
}

// The name of a selected atom or piece with the square of its colour before it. role:
// 'first' or 'second', as the rings in the scene have them.
function named(name, role) {
  const label = element('span', 'selected-name');
  label.append(element('i', role), element('span', '', name));
  return label;
}

// What is said of the bond of two selected atoms.
//   bonded   the engine reads them as bonded at the moment that is looked at
//   since    when the bond formed, fs; null when it is there from the start of the film
//   brokeAt  when a bond between them last broke, fs; null when none has
//   order    the bond order, or null while it is not computed
//   started  time has gone in this world
//   pieces   the names of the pieces the two are in: one name when it is the same piece
function bondSaid({ bonded, since, brokeAt, order, started, pieces }) {
  const parts = [];
  if (bonded) {
    parts.push(since === null ? 'Bonded' : `Bonded since ${timeText(since)}`);
  } else if (brokeAt !== null) {
    parts.push(`Not bonded · broke at ${timeText(brokeAt)}`);
  } else if (pieces.length === 1) {
    parts.push(`Not bonded · both in ${pieces[0]}`);
  } else if (started) {
    parts.push('Not bonded yet');
  } else {
    parts.push(`In two molecules: ${pieces[0]} and ${pieces[1]}`);
  }
  if (order !== null) parts.push(`bond order ${fmt(order, 2)}`);
  return parts.join(' · ');
}

// A slider of the arrangement with its label and its value: { row, input, output }.
function slider(label, title, { min, max, step }) {
  const row = element('label', 'arrange-row');
  row.title = title;
  const input = document.createElement('input');
  input.type = 'range';
  input.min = String(min);
  input.max = String(max);
  input.step = String(step);
  const output = element('output', '');
  row.append(element('span', '', label), input, output);
  return { row, input, output };
}

// box: the element of the block. What the person does in it:
//   clear()                   takes the selection away
//   slide(which, value, from) moves a slider of the arrangement of two molecules; which:
//                             'distance' (value in angstrom) or 'twist' (degrees); from: the
//                             value the slider had when it was taken. Answers whether the
//                             world took it: a value it did not take is put back
//   letGo(which)              lets the slider go
//   rename(label)             calls the selected piece by a label of their own
//   point(isOn)               the pointer is on the name of the selected piece, or has left
// The "Do…" button and its list (ui/do-list.js) are made here and stand in the head:
// doButton and doMenu of what is returned.
//
// show(what): what is selected, as main.js describes it:
//   { kind: 'none' }
//   { kind: 'missing', names }                     the selected atoms are not in the world at this moment
//   { kind: 'atom', name, charge, bondedTo: [{ name, order }] }
//   { kind: 'pair', names: [first, second], distance (A), bond: see bondSaid,
//     arrange: null or { moved: the name of the molecule the sliders move } }
//   { kind: 'piece', name, fullName, label, atomCount, charge, canRename }
// A number that is not computed yet is null.
export function createSelected(box, { clear, slide, letGo, rename, point }) {
  const head = element('div', 'selected-head');
  const clearButton = element('button', 'icon-button small', '×');
  clearButton.type = 'button';
  clearButton.title = 'Select nothing';
  clearButton.setAttribute('aria-label', 'Select nothing');
  clearButton.addEventListener('click', clear);
  const doButton = element('button', 'do-button', 'Do… ▾');
  doButton.type = 'button';
  doButton.setAttribute('aria-haspopup', 'menu');
  doButton.setAttribute('aria-expanded', 'false');
  const doMenu = element('div', 'do-menu');
  doMenu.setAttribute('role', 'menu');
  doMenu.hidden = true;
  const headButtons = element('span', 'selected-buttons');
  headButtons.append(doButton, clearButton);
  head.append(element('span', 'heading', 'Selected'), headButtons);
  const line = element('div', 'selected-line');
  const note = element('span', 'selected-note');

  // ---- the two molecules of two selected atoms are arranged with two sliders. They stay
  // what they are while the block is written anew: a slider that is held is not replaced.
  const arrange = element('div', 'arrange');
  arrange.setAttribute('role', 'group');
  arrange.setAttribute('aria-label', 'Arrange the two molecules');
  arrange.hidden = true;
  const distance = slider('Distance', '', { min: 0.8, max: 10, step: 0.01 });
  const twist = slider('Twist', '', { min: 0, max: 360, step: 1 });
  arrange.append(distance.row, twist.row);
  twist.input.value = '0';
  twist.output.textContent = '0°';
  // Which slider the person holds, and the value it had when they took it.
  let held = null;
  // The pair the twist is counted for: for another pair it starts from nothing.
  let twistIsOf = '';

  function holdSlider(which, one, written) {
    // the value the slider had before the person moved it
    let before = Number(one.input.value);
    one.remember = () => {
      before = Number(one.input.value);
    };
    one.input.addEventListener('input', () => {
      // the first movement takes the slider: of the pointer, or of a key
      if (!held) held = { which, from: before, last: before };
      const value = Number(one.input.value);
      if (slide(which, value, held.from)) held.last = value;
      else one.input.value = String(held.last);
      one.output.textContent = written(Number(one.input.value));
    });
    one.input.addEventListener('change', () => {
      if (!held) return;
      held = null;
      before = Number(one.input.value);
      letGo(which);
    });
  }
  holdSlider('distance', distance, (value) => `${fmt(value, 2)} Å`);
  holdSlider('twist', twist, (value) => `${value.toFixed(0)}°`);

  // ---- a label of the person's own for the selected piece
  const renameButton = element('button', 'ghost rename-open', 'Rename');
  renameButton.type = 'button';
  renameButton.title = 'Call this molecule by a name of your own; an empty name takes yours away';
  renameButton.hidden = true;
  const renameRow = element('form', 'rename-row');
  renameRow.hidden = true;
  const renameInput = document.createElement('input');
  renameInput.type = 'text';
  renameInput.maxLength = 24;
  renameInput.setAttribute('aria-label', 'Your name for the selected molecule');
  const renameDone = element('button', '', 'OK');
  renameDone.type = 'submit';
  renameRow.append(renameInput, renameDone);
  renameButton.addEventListener('click', () => {
    renameRow.hidden = !renameRow.hidden;
    if (!renameRow.hidden) {
      renameInput.focus();
      renameInput.select();
    }
  });
  renameRow.addEventListener('submit', (event) => {
    event.preventDefault();
    renameRow.hidden = true;
    rename(renameInput.value);
  });
  renameInput.addEventListener('keydown', (event) => {
    if (event.key === 'Escape') renameRow.hidden = true;
  });

  line.addEventListener('pointerenter', () => point(true));
  line.addEventListener('pointerleave', () => point(false));

  const noteRow = element('div', 'selected-note-row');
  noteRow.append(note, renameButton);
  box.append(head, doMenu, line, noteRow, renameRow, arrange);
  // What was shown last, as text: the block is written again only when it changes.
  let shownAs = '';

  // The sliders of the arrangement, for what is selected now.
  function showArrange(what) {
    const arranged = what.kind === 'pair' ? what.arrange : null;
    arrange.hidden = !arranged;
    if (!arranged) {
      twistIsOf = '';
      return;
    }
    const pair = what.names.join(' ');
    if (pair !== twistIsOf) {
      twistIsOf = pair;
      twist.input.value = '0';
      twist.output.textContent = '0°';
      twist.remember();
    }
    distance.row.title = `Moves ${arranged.moved} along the line from ${what.names[0]} to ${what.names[1]}`;
    twist.row.title = `Turns ${arranged.moved} about the line from ${what.names[0]} to ${what.names[1]}`;
    // The slider follows the world, except while the person holds it.
    if (held?.which === 'distance') return;
    distance.input.max = String(Math.max(10, Math.ceil(what.distance + 1)));
    distance.input.value = String(what.distance);
    distance.output.textContent = `${fmt(what.distance, 2)} Å`;
    distance.remember();
  }

  function show(what) {
    const asText = JSON.stringify(what);
    if (asText === shownAs) return;
    shownAs = asText;
    showArrange(what);
    clearButton.hidden = what.kind === 'none';
    renameButton.hidden = !(what.kind === 'piece' && what.canRename);
    if (renameButton.hidden) renameRow.hidden = true;
    if (what.kind === 'piece' && renameRow.hidden) renameInput.value = what.label;
    line.textContent = '';
    line.title = '';
    note.textContent = '';
    if (what.kind === 'none') {
      note.textContent = 'Nothing. With the Select tool, click an atom, Shift-click a second one, double-click for a whole molecule. Or take a row of the World tab.';
      return;
    }
    if (what.kind === 'missing') {
      line.append(element('span', 'selected-name', what.names.join(' and ')));
      note.textContent = what.names.length > 1 ? 'Not in the world at this moment.' : 'Is not in the world at this moment.';
      return;
    }
    if (what.kind === 'atom') {
      const charge = what.charge === null ? '' : `charge ${signed(what.charge, 2)}`;
      line.append(named(what.name, 'first'), element('span', 'selected-value', charge));
      if (!what.bondedTo.length) {
        note.textContent = 'Bonded to nothing';
        return;
      }
      const partners = what.bondedTo.map((partner) => (partner.order === null ? partner.name : `${partner.name} ${fmt(partner.order, 2)}`));
      note.textContent = `Bonded to ${partners.join(' · ')}`;
      return;
    }
    if (what.kind === 'pair') {
      const names = element('span', 'selected-name');
      names.append(named(what.names[0], 'first'), element('span', 'muted', 'and'), named(what.names[1], 'second'));
      line.append(names, element('span', 'selected-value', `${fmt(what.distance, 2)} Å`));
      note.textContent = bondSaid(what.bond);
      return;
    }
    const count = `${what.atomCount} ${what.atomCount === 1 ? 'atom' : 'atoms'}`;
    line.append(named(what.name, 'first'), element('span', 'selected-value', count));
    line.title = what.fullName;
    note.textContent = what.charge === null ? '' : `Charge ${signed(what.charge, 2)}`;
  }

  show({ kind: 'none' });
  return { show, doButton, doMenu };
}
