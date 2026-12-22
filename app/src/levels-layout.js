// Where the levels of a world stand in the diagram of levels.
//
// The rules:
// - A level stands at the height of its energy, always. The scale is the same for every
//   world (PIXELS_PER_VOLT), unless the person zooms: a gap of 3 eV looks the same everywhere.
// - The diagram shows a window of energies with the gap in its middle. If the whole spectrum
//   fits into the window, the window moves to hold all of it. Levels outside are counted at
//   the edge they are beyond.
// - Levels too close to draw one above another stand side by side: each takes the first
//   column in which it does not touch the level below it. Sideways is only for keeping them
//   apart; it means nothing else.
// - While the nuclei move, the diagram keeps still where it can. A level keeps the column
//   it has, as long as it does not touch the level below it there; the lines only get
//   narrower, never wider again. The window is placed for the energies the levels have
//   lain between since the world was first shown, not only for where they are now, and
//   stays where it is while it still does its work: while it holds all of those energies
//   if they fit, or while the middle of the gap has not gone far from its middle if they
//   do not. So levels that swing with the nuclei move the window a few times at the start
//   and then no more.
//
// A level is known by its place among the levels, the lowest being 0. Two levels that
// cross swap their places, and each line goes on where the other was: on the diagram
// nothing jumps.

export const PIXELS_PER_VOLT = 10.6;
// Two lines in one column are at least this far apart, px: a line and the space under it.
const ROOM_OF_A_LINE = 6;
const WIDEST_LINE = 56;
const NARROWEST_LINE = 2;
// The space between two columns, px; a spectrum of many columns has less.
const BETWEEN_COLUMNS = 3;
const BETWEEN_MANY_COLUMNS = 1;
const MANY_COLUMNS = 20;
// The levels of a spectrum that fits stay this far from the edges of the window, px.
const MARGIN = 12;
// A window around the gap stays where it is while the rules would put it no farther than
// this, px.
const WINDOW_HOLDS_WITHIN = 24;
// A window that holds every level stays where it is while each is at least this far
// inside it, px.
const HELD_INSIDE_BY = 3;
// A level has electrons, or room, when it has at least this much of one, as the engine has
// it: its highest level with electrons has at least half of one, its lowest with room has
// room for at least half of one more.
const HALF_AN_ELECTRON = 0.5;
// A level holds two electrons unless it says otherwise: a level of one spin holds one.
const HOLDS_UNLESS_SAID = 2;

// How many electrons a level holds when it is full.
function holdsOf(level) {
  return level.holds ?? HOLDS_UNLESS_SAID;
}

// The levels at the gap, by their places: { homo, lumo, halfFull }. homo: the highest
// level with electrons, or -1; lumo: the lowest with room, or -1; halfFull: the places of
// the levels that are both. levels: [{ energy, electrons, holds? }], the lowest first.
export function atTheGap(levels) {
  let homo = -1;
  let lumo = -1;
  const halfFull = [];
  levels.forEach((level, place) => {
    const hasElectrons = level.electrons >= HALF_AN_ELECTRON;
    const hasRoom = level.electrons <= holdsOf(level) - HALF_AN_ELECTRON;
    if (hasElectrons) homo = place;
    if (hasRoom && lumo < 0) lumo = place;
    if (hasElectrons && hasRoom) halfFull.push(place);
  });
  return { homo, lumo, halfFull };
}

// Whether everything between two energies fits into a diagram this high, with its margins.
// extent: { lowest, highest }, eV.
function fits(extent, scale, height) {
  return (extent.highest - extent.lowest) * scale + 2 * MARGIN <= height;
}

// The energy at the upper edge of the window the rules give, for levels on this scale
// (px per eV) in a diagram this high (px). extent: the energies the levels lie between.
function topByTheRules(levels, gap, extent, scale, height) {
  const span = height / scale;
  const margin = MARGIN / scale;
  // The middle of the window: the middle of the gap, or of all the levels.
  let middle = (extent.lowest + extent.highest) / 2;
  if (gap.homo >= 0 && gap.lumo >= 0) {
    middle = (levels[gap.homo].energy + levels[gap.lumo].energy) / 2;
  }
  let top = middle + span / 2;
  if (fits(extent, scale, height)) {
    if (top < extent.highest + margin) top = extent.highest + margin;
    if (top - span > extent.lowest - margin) top = extent.lowest - margin + span;
  }
  return top;
}

// Whether a window kept from before (its upper edge, eV) still does its work, where the
// rules would now put it at `byTheRules`. It does while it holds everything between the
// two energies of the extent. When it does not, a spectrum that fits is to be shown whole,
// so the window moves; one that does not fit keeps its window while the gap has not gone
// far.
function windowStillHolds(keptTop, byTheRules, extent, scale, height) {
  const highestAt = (keptTop - extent.highest) * scale;
  const lowestAt = (keptTop - extent.lowest) * scale;
  const holdsEverything = highestAt >= HELD_INSIDE_BY && lowestAt <= height - HELD_INSIDE_BY;
  if (holdsEverything) return true;
  if (fits(extent, scale, height)) return false;
  return Math.abs(byTheRules - keptTop) * scale <= WINDOW_HOLDS_WITHIN;
}

// How far apart the round marks of the axis are, eV, on this scale: far enough for their
// numbers not to touch.
function stepOfMarks(scale) {
  const closest = 28 / scale;
  for (const step of [0.5, 1, 2, 5, 10]) {
    if (step >= closest) return step;
  }
  return 20;
}

// A number as the diagram writes it, with a real minus sign.
export function written(value, digits = 2) {
  return value.toFixed(digits).replace('-', '−');
}

// The layout of one diagram, which remembers what it has to keep still: the columns of
// the levels, the width of the lines, the window.
//
// layOut(levels, { height, bandWidth, zoom, top }):
//   levels     [{ energy (eV), electrons, holds? }], the lowest first; holds: the electrons
//              the level has when it is full, 2 unless it is said
//   height     of the diagram, px
//   bandWidth  how wide the band of lines is, px
//   zoom       how many times the usual scale
//   top        the energy at the upper edge, when the person has moved the window; not
//              given: the window is found by the rules and kept still
// answers what to draw:
//   lines      [{ place, centre (px from the top), left (px from the left of the band),
//              width, bright (0..1: how much of the line is bright) }]
//   gap        { homo, lumo } as heights, px, when there is a gap; null otherwise
//   halfFull   the heights of the half-full levels
//   marks      [{ energy, height, text }], the round marks of the axis
//   beyond     { above, below }: of the levels beyond each edge, { count, energy (the
//              farthest of them, eV), places: [first, last] }, or null
//   top, scale the window as it is drawn: energy = top - height / scale
//   atTheGap   as the function above answers
// forget(): another world is coming: nothing is kept.
export function createLevelsLayout() {
  let keptTop = null;
  let columnOfLevel = [];
  let mostColumns = 1;
  // The energies the levels have lain between since the world was first shown, eV.
  let seen = null;
  // What the kept things were made for.
  let levelCount = 0;
  let zoomKept = 0;
  let heightKept = 0;

  function forget() {
    keptTop = null;
    columnOfLevel = [];
    mostColumns = 1;
    seen = null;
    levelCount = 0;
  }

  // Columns for lines at these heights, the lowest level first. A line stays in the column
  // it had if the line placed last there is far enough below; otherwise it takes the first
  // column where that is so.
  function intoColumns(lines) {
    const lastHeightOfColumn = [];
    const fitsInto = (column, height) => {
      const below = lastHeightOfColumn[column];
      return below === undefined || below - height >= ROOM_OF_A_LINE;
    };
    for (const line of lines) {
      let column = columnOfLevel[line.place];
      if (column === undefined || !fitsInto(column, line.centre)) {
        column = 0;
        while (!fitsInto(column, line.centre)) column += 1;
      }
      lastHeightOfColumn[column] = line.centre;
      columnOfLevel[line.place] = column;
      line.column = column;
    }
    mostColumns = Math.max(mostColumns, lastHeightOfColumn.length);
  }

  function layOut(levels, { height, bandWidth, zoom = 1, top = null }) {
    const scale = PIXELS_PER_VOLT * zoom;
    const gap = atTheGap(levels);

    // The columns were for this many levels on this scale; the window, also for a diagram
    // this high.
    if (levels.length !== levelCount || zoom !== zoomKept) {
      columnOfLevel = [];
      mostColumns = 1;
      keptTop = null;
    }
    if (levels.length !== levelCount) seen = null;
    if (height !== heightKept) keptTop = null;
    levelCount = levels.length;
    zoomKept = zoom;
    heightKept = height;

    const lowest = levels[0].energy;
    const highest = levels[levels.length - 1].energy;
    seen = seen
      ? { lowest: Math.min(seen.lowest, lowest), highest: Math.max(seen.highest, highest) }
      : { lowest, highest };

    let windowTop = top;
    if (windowTop === null) {
      const byTheRules = topByTheRules(levels, gap, seen, scale, height);
      const holds = keptTop !== null && windowStillHolds(keptTop, byTheRules, seen, scale, height);
      if (!holds) keptTop = byTheRules;
      windowTop = keptTop;
    }
    const heightOf = (energy) => (windowTop - energy) * scale;

    const lines = [];
    const above = { count: 0, energy: 0, places: [0, 0] };
    const below = { count: 0, energy: 0, places: [0, 0] };
    levels.forEach((level, place) => {
      const centre = heightOf(level.energy);
      if (centre > height) {
        if (below.count === 0) {
          below.energy = level.energy;
          below.places[0] = place;
        }
        below.places[1] = place;
        below.count += 1;
        return;
      }
      if (centre < 0) {
        if (above.count === 0) above.places[0] = place;
        above.places[1] = place;
        above.energy = level.energy;
        above.count += 1;
        return;
      }
      lines.push({ place, centre, bright: Math.max(0, Math.min(1, level.electrons / holdsOf(level))) });
    });

    intoColumns(lines);
    const between = mostColumns > MANY_COLUMNS ? BETWEEN_MANY_COLUMNS : BETWEEN_COLUMNS;
    const fitting = Math.floor((bandWidth - between * (mostColumns - 1)) / mostColumns);
    const width = Math.max(NARROWEST_LINE, Math.min(WIDEST_LINE, fitting));
    for (const line of lines) {
      line.left = line.column * (width + between);
      line.width = width;
    }

    const hasHalfFull = gap.halfFull.length > 0;
    const hasGap = !hasHalfFull && gap.homo >= 0 && gap.lumo >= 0;
    const step = stepOfMarks(scale);
    const marks = [];
    const bottom = windowTop - height / scale;
    for (let energy = Math.ceil(bottom / step) * step; energy <= windowTop; energy += step) {
      marks.push({ energy, height: heightOf(energy), text: `${written(energy, step < 1 ? 1 : 0)} eV` });
    }

    return {
      lines,
      gap: hasGap ? { homo: heightOf(levels[gap.homo].energy), lumo: heightOf(levels[gap.lumo].energy) } : null,
      halfFull: gap.halfFull.map((place) => heightOf(levels[place].energy)),
      marks,
      beyond: { above: above.count ? above : null, below: below.count ? below : null },
      top: windowTop,
      scale,
      atTheGap: gap,
    };
  }

  return { layOut, forget };
}
