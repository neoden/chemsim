// The records under the scene, as a frame for charts: which of them are on, how they are
// arranged in rows and side by side, how high the records are, and how they fold to their
// heading. Nothing here knows what a chart shows: a chart is a cell of the page with a name
// (ui/charts.js draws into them).
//
// In the page: a button for each chart turns it on and off ([data-chart-on="name"]); a
// chart is dragged by its name onto another one, to its left or right to stand beside it,
// to its top or bottom for a row of its own; the upper edge of the records is dragged to
// make them higher or lower. The arrangement and the height are remembered by the browser.
import { isShown, withShown, withHidden, moved, arrangementOf } from '../records-layout.js';

// Where the browser keeps the arrangement and the height.
const STORE = 'chemsim.records';
// The height of the charts, px: at first, the least, and how much one press of an arrow
// key changes it.
const HEIGHT_AT_FIRST = 112;
const LOWEST = 64;
const STEP_OF_A_KEY = 16;
// How much height the scene keeps when the records are made higher, px.
const SCENE_KEEPS = 200;

// What the browser kept: { arrangement, height }, or null when it kept nothing that can
// be read.
function kept(names) {
  try {
    const written = JSON.parse(localStorage.getItem(STORE));
    const arrangement = arrangementOf(written?.arrangement, names);
    if (arrangement === null) return null;
    const height = Number.isFinite(written.height) ? written.height : HEIGHT_AT_FIRST;
    return { arrangement, height };
  } catch {
    return null;
  }
}

function keep(arrangement, height) {
  try {
    localStorage.setItem(STORE, JSON.stringify({ arrangement, height }));
  } catch {
    // a browser that keeps nothing: the records are as at first the next time
  }
}

// The side of a box a point is nearest to: 'left', 'right', 'above' or 'below'.
function nearestSide(box, x, y) {
  const across = (x - box.left) / box.width;
  const down = (y - box.top) / box.height;
  const distances = [['left', across], ['right', 1 - across], ['above', down], ['below', 1 - down]];
  distances.sort((one, other) => one[1] - other[1]);
  return distances[0][0];
}

// scene: the element that gives its height to the records and takes it back.
// changed(): called when the charts have to be drawn again: one came into sight, or their
// sizes changed.
// Returns shows(name): whether this chart is in sight now.
export function createRecords({ scene, changed }) {
  const section = document.getElementById('records');
  const body = document.getElementById('records-body');
  const foldButton = document.getElementById('records-toggle');
  const grip = document.getElementById('records-grip');
  const dropMark = document.getElementById('records-drop');
  const noChart = document.getElementById('records-none');

  // the cells of the charts and the buttons that turn them on, by the name of the chart
  const cells = new Map();
  for (const cell of body.querySelectorAll('[data-chart]')) {
    cells.set(cell.dataset.chart, cell);
  }
  const buttons = new Map();
  for (const button of section.querySelectorAll('[data-chart-on]')) {
    buttons.set(button.dataset.chartOn, button);
  }
  const names = [...cells.keys()];

  // At first: what the browser kept, or the charts whose buttons are pressed in the page.
  const remembered = kept(names);
  let arrangement = remembered ? remembered.arrangement : [];
  let height = remembered ? remembered.height : HEIGHT_AT_FIRST;
  if (!remembered) {
    for (const name of names) {
      if (buttons.get(name).getAttribute('aria-pressed') === 'true') arrangement = withShown(arrangement, name);
    }
  }

  // The highest the charts can be made now: as high as leaves the scene what it keeps.
  function highestNow() {
    const toSpare = Math.max(0, scene.clientHeight - SCENE_KEEPS);
    return Math.max(LOWEST, body.clientHeight + toSpare);
  }

  // Puts the cells into rows as the arrangement says, and the height on the charts.
  function show() {
    for (const row of body.querySelectorAll('.records-row')) {
      row.remove();
    }
    for (const [name, cell] of cells) {
      const isOn = isShown(arrangement, name);
      cell.hidden = !isOn;
      buttons.get(name).setAttribute('aria-pressed', String(isOn));
      if (!isOn) body.append(cell);
    }
    for (const row of arrangement) {
      const rowElement = document.createElement('div');
      rowElement.className = 'records-row';
      for (const name of row) {
        rowElement.append(cells.get(name));
      }
      body.insertBefore(rowElement, noChart);
    }
    noChart.hidden = arrangement.length > 0;
    body.style.height = `${height}px`;
  }

  function arrange(another) {
    if (another === arrangement) return;
    arrangement = another;
    show();
    keep(arrangement, height);
    changed();
  }

  function setHeight(wanted, highest) {
    const within = Math.round(Math.max(LOWEST, Math.min(highest, wanted)));
    if (within === height) return;
    height = within;
    body.style.height = `${height}px`;
    keep(arrangement, height);
    changed();
  }

  // ---- a chart on and off
  for (const [name, button] of buttons) {
    button.addEventListener('click', () => {
      const another = isShown(arrangement, name) ? withHidden(arrangement, name) : withShown(arrangement, name);
      arrange(another);
    });
  }

  // ---- folding: the heading alone, to give the scene the room
  foldButton.addEventListener('click', () => {
    const isFolded = !body.hidden;
    body.hidden = isFolded;
    section.classList.toggle('folded', isFolded);
    foldButton.setAttribute('aria-expanded', String(!isFolded));
    if (!isFolded) changed();
  });

  // ---- the height: the upper edge is dragged, or moved with the arrow keys
  // While it is dragged: { fromY, fromHeight, highest }.
  let resizing = null;
  grip.addEventListener('pointerdown', (event) => {
    resizing = { fromY: event.clientY, fromHeight: height, highest: highestNow() };
    grip.setPointerCapture(event.pointerId);
    grip.classList.add('dragged');
    event.preventDefault();
  });
  grip.addEventListener('pointermove', (event) => {
    if (!resizing) return;
    const raised = resizing.fromY - event.clientY;
    setHeight(resizing.fromHeight + raised, resizing.highest);
  });
  const endResizing = () => {
    resizing = null;
    grip.classList.remove('dragged');
  };
  grip.addEventListener('pointerup', endResizing);
  grip.addEventListener('pointercancel', endResizing);
  grip.addEventListener('keydown', (event) => {
    const steps = { ArrowUp: 1, ArrowDown: -1 }[event.key];
    if (!steps) return;
    event.preventDefault();
    setHeight(height + steps * STEP_OF_A_KEY, highestNow());
  });

  // ---- a chart dragged by its name to a side of another one
  // While one is dragged: { name, target, side }; target and side are null while the
  // pointer is on no other chart.
  let carried = null;

  // The chart under a point and the side of it the point is nearest to, or null.
  function placeAt(x, y) {
    for (const [name, cell] of cells) {
      if (name === carried.name || cell.hidden) continue;
      const box = cell.getBoundingClientRect();
      const isInside = x >= box.left && x <= box.right && y >= box.top && y <= box.bottom;
      if (isInside) return { target: name, side: nearestSide(box, x, y) };
    }
    return null;
  }

  // Marks where the chart would come to stand: the half of the other chart at that side,
  // or, for a row of its own, the half of the whole row.
  function markPlace(place) {
    dropMark.hidden = place === null;
    if (place === null) return;
    const cell = cells.get(place.target);
    const ofRow = place.side === 'above' || place.side === 'below';
    const box = (ofRow ? cell.parentElement : cell).getBoundingClientRect();
    const bodyBox = body.getBoundingClientRect();
    const half = { left: box.left, top: box.top, width: box.width, height: box.height };
    if (ofRow) {
      half.height = box.height / 2;
      if (place.side === 'below') half.top += half.height;
    } else {
      half.width = box.width / 2;
      if (place.side === 'right') half.left += half.width;
    }
    dropMark.style.left = `${half.left - bodyBox.left}px`;
    dropMark.style.top = `${half.top - bodyBox.top}px`;
    dropMark.style.width = `${half.width}px`;
    dropMark.style.height = `${half.height}px`;
  }

  function endCarrying() {
    if (!carried) return;
    cells.get(carried.name).classList.remove('dragged');
    carried = null;
    markPlace(null);
  }

  for (const [name, cell] of cells) {
    const title = cell.querySelector('.records-title');
    title.addEventListener('pointerdown', (event) => {
      carried = { name, target: null, side: null };
      title.setPointerCapture(event.pointerId);
      cell.classList.add('dragged');
      event.preventDefault();
    });
    title.addEventListener('pointermove', (event) => {
      if (!carried) return;
      const place = placeAt(event.clientX, event.clientY);
      carried.target = place ? place.target : null;
      carried.side = place ? place.side : null;
      markPlace(place);
    });
    title.addEventListener('pointerup', () => {
      if (!carried) return;
      const { target, side } = carried;
      endCarrying();
      if (target) arrange(moved(arrangement, name, target, side));
    });
    title.addEventListener('pointercancel', endCarrying);
  }

  height = Math.max(LOWEST, height);
  show();

  return {
    shows: (name) => !body.hidden && isShown(arrangement, name),
  };
}
