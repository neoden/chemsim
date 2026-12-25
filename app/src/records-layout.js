// How the charts of the records are arranged: rows from top to bottom, and in a row the
// charts from left to right, each by its name.
//   [['energy', 'spectrum']]     two charts side by side
//   [['energy'], ['spectrum']]   one above the other
// A row is never empty, and a chart is there once. Nothing here changes an arrangement it
// was given: every function answers a new one.

// Where a chart can be put by another one.
export const SIDES = ['left', 'right', 'above', 'below'];

// Where the chart stands: { row, place }, or null when it is not shown.
function placeOf(arrangement, name) {
  for (let row = 0; row < arrangement.length; row += 1) {
    const place = arrangement[row].indexOf(name);
    if (place !== -1) return { row, place };
  }
  return null;
}

export function isShown(arrangement, name) {
  return placeOf(arrangement, name) !== null;
}

// With this chart shown: at the right end of the last row. An arrangement that has it
// already is answered as it is.
export function withShown(arrangement, name) {
  if (isShown(arrangement, name)) return arrangement;
  if (arrangement.length === 0) return [[name]];
  const rowsBefore = arrangement.slice(0, -1);
  const lastRow = arrangement[arrangement.length - 1];
  return [...rowsBefore, [...lastRow, name]];
}

// Without this chart. The row it was alone in goes with it.
export function withHidden(arrangement, name) {
  const rows = [];
  for (const row of arrangement) {
    const others = row.filter((other) => other !== name);
    if (others.length > 0) rows.push(others);
  }
  return rows;
}

// With the chart moved to stand by another one: at its left or right in the row of that
// one, or in a row of its own above or below that row. An arrangement in which this cannot
// be done (the same chart twice, one that is not shown, a side there is not) is answered
// as it is.
export function moved(arrangement, name, target, side) {
  const canBeDone = name !== target && isShown(arrangement, name) && isShown(arrangement, target) && SIDES.includes(side);
  if (!canBeDone) return arrangement;
  const rows = withHidden(arrangement, name);
  const at = placeOf(rows, target);
  if (side === 'above') {
    rows.splice(at.row, 0, [name]);
  } else if (side === 'below') {
    rows.splice(at.row + 1, 0, [name]);
  } else {
    const row = [...rows[at.row]];
    const place = side === 'left' ? at.place : at.place + 1;
    row.splice(place, 0, name);
    rows[at.row] = row;
  }
  return rows;
}

// An arrangement out of something that was written down and read back, which may be
// anything: only the charts there are (names) are kept, each once, and no row is empty.
// Answers null when what was written is not rows at all.
export function arrangementOf(written, names) {
  if (!Array.isArray(written)) return null;
  const taken = new Set();
  const rows = [];
  for (const writtenRow of written) {
    if (!Array.isArray(writtenRow)) return null;
    const row = [];
    for (const name of writtenRow) {
      const isOne = names.includes(name) && !taken.has(name);
      if (!isOne) continue;
      taken.add(name);
      row.push(name);
    }
    if (row.length > 0) rows.push(row);
  }
  return rows;
}
