// The elements of the molecule editor: their colours, the row of them on its toolbar, and
// the periodic table behind the last button of the row.
import { SYMBOLS } from '../../engine/src/units.js';

// The elements always at hand. The rest are in the periodic table, and the ones taken from
// there most recently stand next to these.
const ALWAYS_AT_HAND = ['H', 'C', 'N', 'O', 'F', 'P', 'S', 'Cl'];
const RECENT_KEPT = 3;

// The usual colours of the elements (those of Jmol), in the order of the atomic numbers.
const JMOL = ('ffffff d9ffff cc80ff c2ff00 ffb5b5 909090 3050f8 ff0d0d 90e050 b3e3f5 ab5cf2 8aff00 bfa6a6 f0c8a0 ff8000 ffff30 1ff01f 80d1e3 '
  + '8f40d4 3dff00 e6e6e6 bfc2c7 a6a6ab 8a99c7 9c7ac7 e06633 f090a0 50d050 c88033 7d80b0 c28f8f 668f8f bd80e3 ffa100 a62929 5cb8d1 '
  + '702eb0 00ff00 94ffff 94e0e0 73c2c9 54b5b5 3b9e9e 248f8f 0a7d8c 006985 c0c0c0 ffd98f a67573 668080 9e63b5 d47a00 940094 429eb0 '
  + '57178f 00c900 70d4ff ffffc7 d9ffc7 c7ffc7 a3ffc7 8fffc7 61ffc7 45ffc7 30ffc7 1fffc7 00ff9c 00e675 00d452 00bf38 00ab24 '
  + '4dc2ff 4da6ff 2194d6 267dab 266696 175487 d0d0e0 ffd123 b8b8d0 a6544d 575961 9e4fb5 ab5c00 754f45 428296').split(' ');

// The ones the editor had from the start are its own, a little softer on the dark background.
const OWN_COLOURS = {
  H: '#e9ebf0', C: '#8f96a3', N: '#5f84ff', O: '#ff5f52', F: '#86e36f', P: '#ff9d42', S: '#f2da46', Cl: '#4fd98a', B: '#f0b6a0', Si: '#d9c29a', Br: '#c0603c',
};

const COLOURS = { ...OWN_COLOURS };
JMOL.forEach((colour, index) => {
  const symbol = SYMBOLS[index + 1];
  COLOURS[symbol] ??= `#${colour}`;
});

// The colour an atom of an element is drawn in.
export function colourOf(element) {
  return COLOURS[element] ?? '#c99be0';
}

// Where an element stands in the periodic table: [row, column], the lanthanides in a row of
// their own under the rest.
function placeInTable(number) {
  if (number === 1) return [1, 1];
  if (number === 2) return [1, 18];
  if (number <= 18) {
    const inPeriod = (number - 3) % 8;
    return [number <= 10 ? 2 : 3, inPeriod < 2 ? inPeriod + 1 : inPeriod + 11];
  }
  if (number <= 54) return [number <= 36 ? 4 : 5, ((number - 19) % 18) + 1];
  if (number <= 56) return [6, number - 54];
  if (number <= 71) return [8, number - 54];
  return [6, number - 68];
}

function buttonOf(element) {
  const button = document.createElement('button');
  button.type = 'button';
  button.dataset.v = element;
  button.textContent = element;
  button.style.setProperty('--dot', colourOf(element));
  return button;
}

// row: the element that holds the buttons of the elements at hand; dialog, table, close: the
// window of the periodic table, the element its cells go into, and its button "Close".
// picked(element): the person took an element.
// Returns show(element): marks the element that is chosen now; one that is not in the row
// takes a place there.
export function createElementPicker({ row, dialog, table, close }, { picked }) {
  const recent = [];
  let chosen = null;

  function buildRow() {
    const more = document.createElement('button');
    more.type = 'button';
    more.id = 'edit-more';
    more.textContent = '…';
    more.title = 'Any other element: the periodic table';
    row.replaceChildren(...[...ALWAYS_AT_HAND, ...recent].map(buttonOf), more);
  }

  function mark() {
    for (const button of row.children) {
      button.setAttribute('aria-pressed', String(button.dataset.v === chosen));
    }
  }

  function show(element) {
    const isInTheRow = ALWAYS_AT_HAND.includes(element) || recent.includes(element);
    if (!isInTheRow) {
      recent.push(element);
      if (recent.length > RECENT_KEPT) recent.shift();
      buildRow();
    }
    chosen = element;
    mark();
  }

  buildRow();
  for (let number = 1; number in SYMBOLS; number += 1) {
    const cell = buttonOf(SYMBOLS[number]);
    const [tableRow, column] = placeInTable(number);
    cell.style.gridRow = tableRow;
    cell.style.gridColumn = column;
    cell.title = `${SYMBOLS[number]}, number ${number}`;
    table.append(cell);
  }

  table.addEventListener('click', (event) => {
    const cell = event.target.closest('button');
    if (!cell) return;
    dialog.close();
    picked(cell.dataset.v);
  });
  close.addEventListener('click', () => dialog.close());
  row.addEventListener('click', (event) => {
    const button = event.target.closest('button');
    if (!button) return;
    if (button.id !== 'edit-more') {
      picked(button.dataset.v);
      return;
    }
    for (const cell of table.children) {
      cell.setAttribute('aria-pressed', String(cell.dataset.v === chosen));
    }
    dialog.showModal();
  });

  return { show };
}
