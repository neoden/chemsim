// The diagram of the energy levels: one line per level at the height of its energy, the
// gap as a band on the axis. Where a line stands is decided by the rules of
// ../levels-layout.js; this module draws them and lets a level be picked.
//
// - The bright part of a line is how full the level is.
// - Where the two spins have levels of their own, a level of spin up is the left half of a
//   line and a level of spin down the right half: each holds one electron.
// - The colour follows what is selected in the world: with one atom or one piece selected,
//   from grey to its colour by the share of the level on it; with two atoms, from the
//   colour of one to the colour of the other by how the level is divided between the two,
//   and to grey by its share on the rest.
// - With two atoms selected the shape of a line says what the level does to the pair: a
//   thick line holds them together, a line broken in the middle pushes them apart, a thin
//   line does neither.
// - In a world of many levels only those at the gap, the one that is drawn and those on
//   the selected atoms are bright; the rest are a background.
// - Nothing is written at the lines. The numbers of a level come with the pointer, and of
//   the level that is drawn they stand under the diagram (level-drawn.js).
// - The wheel moves the window along the energies, as it scrolls a page, and so does a
//   drag; the wheel with Ctrl (a pinch on a touchpad) zooms about the energy under the
//   pointer. The button in the heading puts the window back where the rules have it.
import { createLevelsLayout, written } from '../levels-layout.js';

// The colours, as red, green and blue. The first two are --first and --second of
// style.css: the colours of what is selected.
const OF_FIRST = [46, 196, 182];
const OF_SECOND = [242, 212, 92];
// A level that is on neither of the selected, and every level when nothing is selected.
const ELSEWHERE = [127, 135, 150];
const NOTHING_SELECTED = [201, 206, 216];

// How wide the column of the axis is, px: its numbers, as wide as "−18.5 eV", and the band
// of the gap. style.css places the parts of the diagram by it (--axis).
const AXIS_WIDTH = 54;
// Where the band of lines begins, px from the left edge: after the axis.
const BAND_FROM = AXIS_WIDTH + 8;
const BAND_ENDS_BEFORE = 6;
// How thick a line is, px, by what the level does to the selected pair.
const THICKNESS = { whole: 4, holds: 7, pushes: 4, neither: 2 };
// The overlap of two atoms in a level from which the level holds them together or pushes
// them apart; the engine tells of nothing less (NOTICEABLE_OVERLAP there).
const NOTICEABLE_OVERLAP = 0.1;
// A world with more levels than this has only some of them bright.
const MANY_LEVELS = 40;
// Of those, bright are this many levels on each side of the gap,
const BRIGHT_AT_THE_GAP = 3;
// and the levels with at least this share on what is selected.
const SHARE_THAT_COUNTS = 0.15;
// A click picks the line nearest to it, if it is no farther than this, px.
const PICKS_WITHIN = 9;
// A drag begins after the pointer has moved this far, px.
const DRAG_BEGINS_AFTER = 4;
const LEAST_ZOOM = 0.5;
const MOST_ZOOM = 8;
const ZOOM_PER_NOTCH = 1.25;
// A notch of a wheel that counts in lines moves the window by this much, px a line.
const PIXELS_PER_LINE = 16;
// However far the window is moved, this much of the span of the levels stays in it, px.
const LEVELS_STAY_BY = 40;
// Half the height of a number of the axis, px.
const HALF_A_NUMBER = 7;
// A level that the arrow keys go to is brought at least this far inside the window, px.
const INSIDE_BY = 20;

function clamped(value) {
  return Math.max(0, Math.min(1, value));
}

function mixed(from, to, howFar) {
  const channels = from.map((channel, index) => Math.round(channel + (to[index] - channel) * howFar));
  return `rgb(${channels.join(', ')})`;
}

// The colour of a level between two selected atoms. Mulliken shares can fall a little
// below 0 or above 1, so they are kept within these.
function colourBetween(onFirst, onSecond) {
  const onBoth = clamped(onFirst + onSecond);
  const towardsSecond = onBoth > 0 ? clamped(onSecond / onBoth) : 0;
  const betweenTheTwo = OF_FIRST.map((channel, index) => channel + (OF_SECOND[index] - channel) * towardsSecond);
  return mixed(ELSEWHERE, betweenTheTwo, onBoth);
}

function element(tag, className, text = '') {
  const made = document.createElement(tag);
  if (className) made.className = className;
  if (text) made.textContent = text;
  return made;
}

function percent(share) {
  return `${Math.round(100 * clamped(share))} %`;
}

function signed(value) {
  return (value > 0 ? '+' : '') + written(value, 2);
}

export function electronsSaid(electrons) {
  if (electrons > 1.995) return '2 electrons';
  if (electrons < 0.005) return 'empty';
  if (Math.abs(electrons - 1) < 0.005) return '1 electron';
  return `${electrons.toFixed(2)} electrons`;
}

// The name of a level: its number, the lowest being 1, its spin if it is a level of one
// spin, and whether it is one of the two at the gap. gap: as atTheGap of the layout answers.
// spin: 'both', 'up' or 'down' (nothing said: both).
export function nameOfLevel(place, gap, spin = 'both') {
  const isHomo = place === gap.homo;
  const isLumo = place === gap.lumo;
  let role = '';
  if (isHomo && isLumo) role = ' · HOMO, half full';
  else if (isHomo) role = ' · HOMO';
  else if (isLumo) role = ' · LUMO';
  const ofSpin = spin === 'both' ? '' : ` · spin ${spin}`;
  return `Level ${place + 1}${ofSpin}${role}`;
}

// box: the element of the diagram. select(place): the person picks the level at this
// place among the levels, the lowest being 0.
//
// show(what):
//   levels     [{ energy (eV), electrons, holds, spin }], the lowest first; spin: 'both',
//              'up' or 'down'; holds: the electrons the level has when full, 2 or 1
//   drawn      the place of the level drawn in the scene
//   selected   what in the world is selected, with the shares of the levels on it, or
//              null when nothing is or the shares are not computed yet:
//                { names: [name], onFirst }                        an atom or a piece
//                { names: [first, second], onFirst, onSecond, between }   two atoms
//              onFirst, onSecond: of every level, its share on the selected; between: the
//              overlap of the two atoms in it
//   isAnother  these are the levels of another world: nothing of the layout is kept
// clear(): there are no levels to show.
export function createLevels(box, { select }) {
  const head = element('div', 'levels-head');
  const key = element('span', 'levels-key');
  const keyBefore = element('span');
  const keyBar = element('i');
  const keyAfter = element('span');
  key.append(keyBefore, keyBar, keyAfter);
  const fitButton = element('button', 'icon-button small', '⤢');
  fitButton.type = 'button';
  fitButton.title = 'Window back around the gap';
  fitButton.setAttribute('aria-label', 'Window back around the gap');
  head.append(element('span', 'heading', 'Energy levels'), key, fitButton);

  const diagram = element('div', 'levels-diagram');
  diagram.style.setProperty('--axis', `${AXIS_WIDTH}px`);
  const gapBand = element('span', 'levels-gap');
  const axis = element('div', 'levels-axis');
  const band = element('div', 'levels-band');
  const noteAbove = element('span', 'levels-beyond above');
  const noteBelow = element('span', 'levels-beyond below');
  const tip = element('div', 'levels-tip');
  tip.id = 'levels-tip';
  tip.setAttribute('role', 'tooltip');
  tip.hidden = true;
  diagram.append(gapBand, axis, band, noteAbove, noteBelow, tip);
  box.append(head, diagram);

  const layout = createLevelsLayout();
  let shown = null;
  let laid = null;
  // The window the person has moved to: { zoom, top (eV) }, or null: by the rules.
  let ownWindow = null;
  // The lines as they stand: of each place, { button, pale, bright, as: what was written }.
  const lineOf = new Map();
  let marksWritten = '';
  let hovered = -1;

  function makeLine(place) {
    const button = element('button', 'level-line');
    button.type = 'button';
    button.dataset.orbital = String(place);
    button.setAttribute('aria-label', `Level ${place + 1}`);
    button.setAttribute('aria-describedby', tip.id);
    // The line itself: its pale whole and its bright part.
    const stroke = element('span', 'stroke');
    const pale = element('i', 'pale');
    const bright = element('i', 'bright');
    stroke.append(pale, bright);
    button.append(stroke);
    // A key or a script presses the button itself; the pointer goes through the diagram,
    // which finds the nearest line.
    button.addEventListener('click', () => select(place));
    button.addEventListener('focus', () => showTip(place));
    button.addEventListener('blur', () => hideTip());
    band.append(button);
    const made = { button, pale, bright, as: '' };
    lineOf.set(place, made);
    return made;
  }

  // What the level at a place does to the two selected atoms.
  function doesToPair(place) {
    const between = shown.selected.between[place];
    if (between >= NOTICEABLE_OVERLAP) return 'holds';
    if (between <= -NOTICEABLE_OVERLAP) return 'pushes';
    return 'neither';
  }

  // Which levels of a world of many are bright: answers a function of the place.
  function brightOnes() {
    if (shown.levels.length <= MANY_LEVELS) return () => true;
    const gap = laid.atTheGap;
    const selected = shown.selected;
    return (place) => {
      if (place === shown.drawn) return true;
      const belowTheGap = gap.homo - place;
      const aboveTheGap = place - gap.lumo;
      if (belowTheGap >= 0 && belowTheGap < BRIGHT_AT_THE_GAP) return true;
      if (aboveTheGap >= 0 && aboveTheGap < BRIGHT_AT_THE_GAP) return true;
      if (!selected) return false;
      const onSelected = selected.onFirst[place] + (selected.onSecond ? selected.onSecond[place] : 0);
      return onSelected >= SHARE_THAT_COUNTS;
    };
  }

  function colourOf(place) {
    const selected = shown.selected;
    if (!selected) return mixed(NOTHING_SELECTED, NOTHING_SELECTED, 0);
    if (selected.onSecond) return colourBetween(selected.onFirst[place], selected.onSecond[place]);
    return mixed(ELSEWHERE, OF_FIRST, clamped(selected.onFirst[place]));
  }

  function drawLines() {
    const isBright = brightOnes();
    const ofTwo = Boolean(shown.selected?.onSecond);
    const used = new Set();
    for (const line of laid.lines) {
      used.add(line.place);
      const made = lineOf.get(line.place) ?? makeLine(line.place);
      const shape = ofTwo ? doesToPair(line.place) : 'whole';
      const colour = colourOf(line.place);
      const isDrawn = line.place === shown.drawn;
      const dim = isBright(line.place) ? '' : ' dim';
      const as = `${line.centre.toFixed(1)} ${line.left} ${line.width} ${line.bright.toFixed(3)} ${shape} ${colour} ${isDrawn}${dim} ${shown.levels[line.place].spin ?? 'both'}`;
      if (as === made.as) continue;
      made.as = as;
      const thickness = THICKNESS[shape];
      const { button, pale, bright } = made;
      button.hidden = false;
      button.className = `level-line ${shape}${dim}${line.place === hovered ? ' hover' : ''}`;
      // A level of one spin is half a line: spin up the left half, spin down the right.
      const spin = shown.levels[line.place].spin ?? 'both';
      const halfWidth = Math.max(2, Math.floor(line.width / 2) - 1);
      const width = spin === 'both' ? line.width : halfWidth;
      const left = spin === 'down' ? line.left + line.width - halfWidth : line.left;
      button.style.top = `${(line.centre - 6).toFixed(1)}px`;
      button.style.left = `${left}px`;
      button.style.width = `${width}px`;
      button.style.setProperty('--thickness', `${thickness}px`);
      // The break of a line that pushes apart: a third of a narrow line, no more than 8 px.
      button.style.setProperty('--break', `${Math.min(8, Math.round(width / 3))}px`);
      button.setAttribute('aria-pressed', String(isDrawn));
      button.tabIndex = isDrawn ? 0 : -1;
      pale.style.background = colour;
      bright.style.background = colour;
      bright.style.width = `${Math.round(width * line.bright)}px`;
    }
    for (const [place, made] of lineOf) {
      if (used.has(place) || made.button.hidden) continue;
      made.button.hidden = true;
      made.as = '';
    }
  }

  function drawAxis() {
    const asText = laid.marks.map((mark) => `${mark.text}@${mark.height.toFixed(1)}`).join(' ');
    if (asText !== marksWritten) {
      marksWritten = asText;
      axis.textContent = '';
      const height = diagram.clientHeight;
      for (const mark of laid.marks) {
        const grid = element('span', 'levels-grid');
        grid.style.top = `${mark.height}px`;
        axis.append(grid);
        // A number that would be cut by an edge of the diagram is not written.
        const isCut = mark.height < HALF_A_NUMBER || mark.height > height - HALF_A_NUMBER;
        if (isCut) continue;
        const text = element('span', 'levels-mark', mark.text);
        text.style.top = `${mark.height - HALF_A_NUMBER}px`;
        axis.append(text);
      }
    }

    // The gap: a band on the axis from the lowest level with room down to the highest with
    // electrons. With half-full levels there is no gap: a thin mark at the first of them.
    const gap = laid.atTheGap;
    gapBand.hidden = !laid.gap && !laid.halfFull.length;
    if (laid.gap) {
      const size = shown.levels[gap.lumo].energy - shown.levels[gap.homo].energy;
      gapBand.classList.remove('half-full');
      gapBand.style.top = `${laid.gap.lumo}px`;
      gapBand.style.height = `${laid.gap.homo - laid.gap.lumo}px`;
      gapBand.title = `Gap between the highest level with electrons (HOMO) and the lowest empty one (LUMO): ${written(size, 2)} eV`;
    } else if (laid.halfFull.length) {
      gapBand.classList.add('half-full');
      gapBand.style.top = `${laid.halfFull[0] - 1}px`;
      gapBand.style.height = '';
      gapBand.title = 'No gap: a level here is half full';
    }
  }

  function noteBeyond(note, beyond, direction) {
    note.hidden = !beyond;
    if (!beyond) return;
    const hasDrawn = shown.drawn >= beyond.places[0] && shown.drawn <= beyond.places[1];
    const where = direction === 'above' ? 'above, up to' : 'below, down to';
    const text = `${beyond.count} more ${where} ${written(beyond.energy, 2)} eV${hasDrawn ? ' · the drawn one among them' : ''}`;
    if (note.textContent !== text) note.textContent = text;
    note.classList.toggle('has-drawn', hasDrawn);
  }

  // The key over the diagram: what the colours stand for.
  function drawKey() {
    const selected = shown?.selected;
    key.hidden = !selected;
    if (!selected) return;
    const ofTwo = Boolean(selected.onSecond);
    const before = ofTwo ? selected.names[0] : '';
    const after = ofTwo ? selected.names[1] : selected.names[0];
    if (keyBefore.textContent === before && keyAfter.textContent === after) return;
    keyBefore.textContent = before;
    keyAfter.textContent = after;
    keyBar.className = ofTwo ? 'of-two' : 'of-one';
    key.title = ofTwo
      ? `The colours follow the selected atoms: from all on ${selected.names[0]} to all on ${selected.names[1]}, grey for what sits on other atoms. A thick line holds the two together, a broken one pushes them apart, a thin one does neither. The bright part of a line is how full the level is.`
      : `The colours follow what is selected: from grey, nothing of the level on ${selected.names[0]}, to all of it there. The bright part of a line is how full the level is.`;
  }

  function draw() {
    if (!shown) return;
    const height = diagram.clientHeight;
    const bandWidth = diagram.clientWidth - BAND_FROM - BAND_ENDS_BEFORE;
    // Not in sight: there is nothing to lay out in.
    if (height <= 0 || bandWidth <= 0) return;
    laid = layout.layOut(shown.levels, {
      height,
      bandWidth,
      zoom: ownWindow ? ownWindow.zoom : 1,
      top: ownWindow ? ownWindow.top : null,
    });
    drawAxis();
    drawLines();
    noteBeyond(noteAbove, laid.beyond.above, 'above');
    noteBeyond(noteBelow, laid.beyond.below, 'below');
    fitButton.hidden = !ownWindow;
    if (hovered >= 0) showTip(hovered);
  }

  // ---- the numbers of a level, with the pointer or the focus on its line

  function tipLines(place) {
    const level = shown.levels[place];
    const lines = [`${nameOfLevel(place, laid.atTheGap, level.spin)} · ${written(level.energy, 2)} eV · ${electronsSaid(level.electrons)}`];
    const selected = shown.selected;
    if (selected?.onSecond) {
      let onThem = `${percent(selected.onFirst[place])} on ${selected.names[0]}, ${percent(selected.onSecond[place])} on ${selected.names[1]}`;
      const does = doesToPair(place);
      if (does !== 'neither') {
        const inWords = does === 'holds' ? 'holds them together' : 'pushes them apart';
        onThem += ` · ${inWords} (overlap ${signed(selected.between[place])})`;
      }
      lines.push(onThem);
    } else if (selected) {
      lines.push(`${percent(selected.onFirst[place])} on ${selected.names[0]}`);
    }
    return lines;
  }

  function showTip(place) {
    const line = laid?.lines.find((one) => one.place === place);
    if (!line) {
      hideTip();
      return;
    }
    if (hovered !== place) {
      lineOf.get(hovered)?.button.classList.remove('hover');
      lineOf.get(place)?.button.classList.add('hover');
      hovered = place;
    }
    const text = tipLines(place).join('\n');
    if (tip.textContent !== text) tip.textContent = text;
    tip.hidden = false;
    // Over the line, or under it when the line is near the top.
    const over = line.centre - 10 - tip.offsetHeight;
    tip.style.top = `${over >= 0 ? over : line.centre + 10}px`;
  }

  function hideTip() {
    if (hovered < 0) return;
    lineOf.get(hovered)?.button.classList.remove('hover');
    hovered = -1;
    tip.hidden = true;
  }

  // The line nearest to a point of the diagram (px from its left and top), or null.
  function lineAt(x, y) {
    if (!laid) return null;
    const inBand = x - BAND_FROM;
    let nearest = null;
    let nearestDistance = PICKS_WITHIN;
    for (const line of laid.lines) {
      const beside = Math.max(line.left - inBand, inBand - line.left - line.width, 0);
      const distance = Math.hypot(beside, y - line.centre);
      if (distance <= nearestDistance) {
        nearest = line;
        nearestDistance = distance;
      }
    }
    return nearest;
  }

  // ---- the pointer: picks a level, moves the window, zooms

  function placeOfPointer(event) {
    const rect = diagram.getBoundingClientRect();
    return { x: event.clientX - rect.left, y: event.clientY - rect.top };
  }

  // The press that is going on: { y (px), top (eV, of the window when it began), moved }.
  let press = null;

  diagram.addEventListener('pointerdown', (event) => {
    if (event.button !== 0 || !laid) return;
    press = { y: event.clientY, top: laid.top, moved: false };
    diagram.setPointerCapture(event.pointerId);
  });

  diagram.addEventListener('pointermove', (event) => {
    if (!laid) return;
    if (!press) {
      const { x, y } = placeOfPointer(event);
      const line = lineAt(x, y);
      if (line) showTip(line.place);
      else hideTip();
      diagram.classList.toggle('over-a-line', Boolean(line));
      return;
    }
    const dragged = event.clientY - press.y;
    if (!press.moved && Math.abs(dragged) < DRAG_BEGINS_AFTER) return;
    press.moved = true;
    hideTip();
    diagram.classList.add('dragged');
    ownWindow = { zoom: ownWindow ? ownWindow.zoom : 1, top: withinTheLevels(press.top + dragged / laid.scale, laid.scale) };
    draw();
  });

  diagram.addEventListener('pointerup', (event) => {
    if (!press) return;
    const wasDrag = press.moved;
    press = null;
    diagram.classList.remove('dragged');
    if (wasDrag) return;
    const { x, y } = placeOfPointer(event);
    const line = lineAt(x, y);
    if (line) select(line.place);
  });

  diagram.addEventListener('pointercancel', () => {
    press = null;
    diagram.classList.remove('dragged');
  });

  diagram.addEventListener('pointerleave', () => {
    if (!press) hideTip();
  });

  // The upper edge of a window (eV) kept where some of the levels are still in it.
  function withinTheLevels(top, scale) {
    const lowest = shown.levels[0].energy;
    const highest = shown.levels[shown.levels.length - 1].energy;
    const height = diagram.clientHeight;
    const lowestTop = lowest + LEVELS_STAY_BY / scale;
    const highestTop = highest + (height - LEVELS_STAY_BY) / scale;
    return Math.max(lowestTop, Math.min(highestTop, top));
  }

  // The wheel moves the window along the energies, as it scrolls a page: down, towards the
  // lower levels. With Ctrl it zooms about the energy under the pointer; a pinch on a
  // touchpad comes as the same.
  diagram.addEventListener('wheel', (event) => {
    if (!laid) return;
    event.preventDefault();
    const zoomNow = ownWindow ? ownWindow.zoom : 1;
    if (!event.ctrlKey) {
      const isInLines = event.deltaMode === WheelEvent.DOM_DELTA_LINE;
      const scrolled = isInLines ? event.deltaY * PIXELS_PER_LINE : event.deltaY;
      const top = withinTheLevels(laid.top - scrolled / laid.scale, laid.scale);
      if (top === laid.top) return;
      ownWindow = { zoom: zoomNow, top };
      hideTip();
      draw();
      return;
    }
    const { y } = placeOfPointer(event);
    const factor = event.deltaY < 0 ? ZOOM_PER_NOTCH : 1 / ZOOM_PER_NOTCH;
    const zoom = Math.max(LEAST_ZOOM, Math.min(MOST_ZOOM, zoomNow * factor));
    if (zoom === zoomNow) return;
    const energyUnderPointer = laid.top - y / laid.scale;
    const scale = (laid.scale / zoomNow) * zoom;
    ownWindow = { zoom, top: energyUnderPointer + y / scale };
    hideTip();
    draw();
  }, { passive: false });

  fitButton.addEventListener('click', () => {
    ownWindow = null;
    draw();
  });

  // The arrows go a level up or down from the one that is drawn. A level outside the
  // window is brought into it.
  box.addEventListener('keydown', (event) => {
    if (!shown || !laid) return;
    if (event.key !== 'ArrowUp' && event.key !== 'ArrowDown') return;
    if (!diagram.contains(document.activeElement)) return;
    event.preventDefault();
    const step = event.key === 'ArrowUp' ? 1 : -1;
    const place = Math.max(0, Math.min(shown.levels.length - 1, shown.drawn + step));
    const energy = shown.levels[place].energy;
    const centre = (laid.top - energy) * laid.scale;
    const height = diagram.clientHeight;
    if (centre < INSIDE_BY || centre > height - INSIDE_BY) {
      const wanted = centre < INSIDE_BY ? INSIDE_BY : height - INSIDE_BY;
      ownWindow = { zoom: ownWindow ? ownWindow.zoom : 1, top: energy + wanted / laid.scale };
      draw();
    }
    select(place);
    lineOf.get(place)?.button.focus();
  });

  new ResizeObserver(() => draw()).observe(diagram);

  function show(what) {
    if (what.isAnother) {
      layout.forget();
      ownWindow = null;
      // The lines of the world before are not kept: it may have had many more.
      hideTip();
      band.textContent = '';
      lineOf.clear();
    }
    shown = what;
    box.classList.remove('empty');
    drawKey();
    draw();
  }

  function clear() {
    shown = null;
    laid = null;
    hideTip();
    box.classList.add('empty');
    key.hidden = true;
    fitButton.hidden = true;
    for (const made of lineOf.values()) {
      made.button.hidden = true;
      made.as = '';
    }
    // the scale is of the levels there were
    axis.textContent = '';
    marksWritten = '';
    gapBand.hidden = true;
    noteAbove.hidden = true;
    noteBelow.hidden = true;
  }

  clear();
  return { show, clear };
}
