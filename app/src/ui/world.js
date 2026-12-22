// The "World" tab of the left panel: the tree of what is in the world. The pieces (the
// atoms that bonds join: molecules while they hold together), in each its atoms with their
// names and charges, and under them the bonds with their orders. A row can be clicked to
// select what it stands for, and the rows of what is selected are marked.
import { fmt } from './format.js';

function signed(value, digits) {
  const written = fmt(value, digits);
  return value > 0 ? `+${written}` : written;
}

function row(className) {
  const button = document.createElement('button');
  button.type = 'button';
  button.className = className;
  const name = document.createElement('span');
  const note = document.createElement('span');
  note.className = 'tree-note';
  button.append(name, note);
  return { button, name, note };
}

function setText(element, text) {
  if (element.textContent !== text) element.textContent = text;
}

// pane: the element of the tab. What a click asks for:
//   atom(id, withShift)   the atom, or with Shift the atom as the second of two
//   piece(id)             the piece that has this atom in it
//   pair(first, second)   the two atoms of a bond
// and what the pointer tells: point(ids) when it is on the heading of a piece, with the
// ids of the atoms of the piece; point(null) when it has left.
//
// show({ pieces, bonds, selected }):
//   pieces    [{ name, atoms: [{ id, charge }] }], charge null while it is not computed;
//             name: the full name of the piece
//   bonds     [{ ids: [first, second], order }], order null while it is not computed
//   selected  { atoms: the ids of the selected atoms, pieceOf: the id that names the
//             selected piece or null, isPair: two atoms are selected }
// show(null, whyNot): there is nothing to list (whyNot: what the tab says then; not given:
// that nothing is computed).
export function createWorldTree(pane, { atom, piece, pair, point }) {
  const list = document.createElement('div');
  list.className = 'tree';
  const NOTHING_COMPUTED = 'Nothing is computed to list here.';
  const empty = document.createElement('p');
  empty.className = 'note';
  empty.textContent = NOTHING_COMPUTED;
  pane.textContent = '';
  pane.append(list, empty);

  // The rows as they stand, and what they were built for: the same pieces, atoms and
  // bonds only have their numbers written anew.
  let builtFor = '';
  let pieceRows = [];
  let atomRows = new Map();
  let bondRows = [];

  function build(pieces, bonds) {
    list.textContent = '';
    pieceRows = [];
    atomRows = new Map();
    bondRows = [];
    for (const one of pieces) {
      const head = row('tree-piece');
      const anchor = one.atoms[0].id;
      head.button.addEventListener('click', () => piece(anchor));
      const atomsOfThePiece = one.atoms.map((each) => each.id);
      head.button.addEventListener('pointerenter', () => point(atomsOfThePiece));
      head.button.addEventListener('pointerleave', () => point(null));
      list.append(head.button);
      pieceRows.push(head);
      for (const { id } of one.atoms) {
        const made = row('tree-item');
        made.button.addEventListener('click', (event) => atom(id, event.shiftKey));
        setText(made.name, id);
        list.append(made.button);
        atomRows.set(id, made);
      }
    }
    if (!bonds.length) return;
    const head = row('tree-piece tree-heading');
    head.button.disabled = true;
    setText(head.name, 'Bonds');
    setText(head.note, 'order');
    list.append(head.button);
    for (const { ids } of bonds) {
      const made = row('tree-item');
      made.button.addEventListener('click', () => pair(ids[0], ids[1]));
      setText(made.name, `${ids[0]}–${ids[1]}`);
      list.append(made.button);
      bondRows.push(made);
    }
  }

  function show(world, whyNot = NOTHING_COMPUTED) {
    list.hidden = !world;
    empty.hidden = Boolean(world);
    if (!world) {
      if (empty.textContent !== whyNot) empty.textContent = whyNot;
      return;
    }
    const { pieces, bonds, selected } = world;
    const structure = JSON.stringify([pieces.map((one) => one.atoms.map((each) => each.id)), bonds.map((bond) => bond.ids)]);
    if (structure !== builtFor) {
      builtFor = structure;
      build(pieces, bonds);
    }

    pieces.forEach((one, index) => {
      const head = pieceRows[index];
      const count = one.atoms.length;
      setText(head.name, one.name);
      setText(head.note, `${count} ${count === 1 ? 'atom' : 'atoms'}`);
      const isSelected = selected.pieceOf !== null && one.atoms.some((each) => each.id === selected.pieceOf);
      head.button.classList.toggle('selected', isSelected);
      for (const { id, charge } of one.atoms) {
        const made = atomRows.get(id);
        setText(made.note, charge === null ? '' : signed(charge, 2));
        made.button.classList.toggle('selected', selected.atoms.includes(id));
      }
    });
    bonds.forEach(({ ids, order }, index) => {
      const made = bondRows[index];
      setText(made.note, order === null ? '' : fmt(order, 2));
      const isThePair = selected.isPair && selected.atoms.includes(ids[0]) && selected.atoms.includes(ids[1]);
      made.button.classList.toggle('selected', isThePair);
    });
  }

  show(null);
  return { show };
}
