// The "Selected" block at the top of the right column: what is selected in the world, and
// what is known of it. Of an atom: its charge and what it is bonded to. Of two atoms: how
// far apart they are, whether they are bonded and since when, the bond order. Of a piece:
// how many atoms it has and its charge.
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

// box: the element of the block. clear(): the person takes the selection away.
// show(what): what is selected, as main.js describes it:
//   { kind: 'none' }
//   { kind: 'missing', names }                     the selected atoms are not in the world at this moment
//   { kind: 'atom', name, charge, bondedTo: [{ name, order }] }
//   { kind: 'pair', names: [first, second], distance (A), bond: see bondSaid }
//   { kind: 'piece', name, atomCount, charge }
// A number that is not computed yet is null.
export function createSelected(box, { clear }) {
  const head = element('div', 'selected-head');
  const clearButton = element('button', 'icon-button small', '×');
  clearButton.type = 'button';
  clearButton.title = 'Select nothing';
  clearButton.setAttribute('aria-label', 'Select nothing');
  clearButton.addEventListener('click', clear);
  head.append(element('span', 'heading', 'Selected'), clearButton);
  const line = element('div', 'selected-line');
  const note = element('span', 'selected-note');
  box.append(head, line, note);
  // What was shown last, as text: the block is written again only when it changes.
  let shownAs = '';

  function show(what) {
    const asText = JSON.stringify(what);
    if (asText === shownAs) return;
    shownAs = asText;
    clearButton.hidden = what.kind === 'none';
    line.textContent = '';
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
    note.textContent = what.charge === null ? '' : `Charge ${signed(what.charge, 2)}`;
  }

  show({ kind: 'none' });
  return { show };
}
