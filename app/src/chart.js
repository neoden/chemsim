// The plots of a run against time, drawn on a canvas each: the energies (total and
// potential, in eV relative to the potential energy at the first of the moments drawn),
// and the spectrum of the vibrations (frequency upwards, the brighter the stronger).
//
// A plot is drawn from the moments themselves, every time, and keeps no copy of them: a
// stretch of the run of any length is drawn whole. Where more moments fall into one column
// of pixels than can be told apart, the column has its lowest and its highest value, so a
// short swing in a long run is still there.
//
// Both plots have time on the same place of the canvas, so that one stands exactly under
// the other when they are put so.
import { HARTREE_EV } from '../engine/src/units.js';
import { TOP } from './spectrum.js';

const TOTAL = '#6aa9ff';
const POTENTIAL = '#b9bfcc';
const GRID = 'rgba(255,255,255,.10)';
const TEXT = '#9299a8';
const MOMENT = '#e7e9ee';
// what a plot warns of
const WARNING = '#f0b45a';

// The room around the plot itself, px of the page: for the numbers at the left, the words
// above and the time below.
const ROOM = { left: 34, right: 6, top: 18, bottom: 14 };

// Where the plot itself is on a canvas of this size: { left, right, top, bottom }, the
// edges of it, in the same px the size is said in. scale: how many of those px a px of the
// page is.
function plotBox(width, height, scale) {
  return {
    left: ROOM.left * scale,
    right: width - ROOM.right * scale,
    top: ROOM.top * scale,
    bottom: height - ROOM.bottom * scale,
  };
}

// Makes the canvas as sharp as the screen and empty. Answers what a plot is drawn with:
// { context, width, height, pixelRatio, box }, the sizes in px of the canvas, and box the
// edges of the plot itself.
function madeReady(canvas) {
  const pixelRatio = Math.min(window.devicePixelRatio || 1, 2);
  const width = Math.round(canvas.clientWidth * pixelRatio);
  const height = Math.round(canvas.clientHeight * pixelRatio);
  if (canvas.width !== width || canvas.height !== height) {
    canvas.width = width;
    canvas.height = height;
  }
  const context = canvas.getContext('2d');
  context.clearRect(0, 0, width, height);
  context.font = `${Math.round(10 * pixelRatio)}px system-ui, sans-serif`;
  return { context, width, height, pixelRatio, box: plotBox(width, height, pixelRatio) };
}

// Where a time stands across a plot, px: startTime at its left edge, endTime at its right.
function acrossOf(box, startTime, endTime) {
  return (time) => box.left + ((time - startTime) / (endTime - startTime)) * (box.right - box.left);
}

// The time the plot ends at, written under its right end.
function writeEndTime(ready, endTime) {
  const { context, height, pixelRatio, box } = ready;
  context.fillStyle = TEXT;
  context.textBaseline = 'alphabetic';
  context.textAlign = 'right';
  const endText = endTime >= 2000 ? `${(endTime / 1000).toFixed(2)} ps` : `${endTime.toFixed(0)} fs`;
  context.fillText(endText, box.right, height - 2 * pixelRatio);
  context.textAlign = 'left';
}

// A line down the plot at the moment that is looked at, when that is not the last one.
function drawMomentLine(ready, xOf, lookedAt, startTime, endTime) {
  const isOnThePlot = lookedAt !== null && lookedAt >= startTime && lookedAt <= endTime;
  if (!isOnThePlot) return;
  const { context, pixelRatio, box } = ready;
  context.strokeStyle = MOMENT;
  context.lineWidth = 1.5 * pixelRatio;
  context.beginPath();
  context.moveTo(xOf(lookedAt), box.top);
  context.lineTo(xOf(lookedAt), box.bottom);
  context.stroke();
}

// The lowest and the highest of both energies over the moments, hartree.
function rangeOf(energies) {
  let lowest = Infinity;
  let highest = -Infinity;
  for (let number = energies.from; number < energies.to; number += 1) {
    const moment = energies.at(number);
    lowest = Math.min(lowest, moment.epot, moment.etot);
    highest = Math.max(highest, moment.epot, moment.etot);
  }
  return { lowest, highest };
}

// One series as a line. xOf(time), yOf(energy): where a value stands on the canvas, px.
// The moments of one column of pixels are drawn as a stroke from the lowest of them to the
// highest, joined to the columns beside it.
function drawSeries(context, energies, valueOf, xOf, yOf) {
  context.beginPath();
  let column = null;
  let lowest = 0;
  let highest = 0;
  let last = 0;
  let isFirstColumn = true;
  // Draws the column gathered so far: to its lowest, to its highest, and on from where
  // its last moment stands.
  const drawColumn = () => {
    if (isFirstColumn) context.moveTo(column, yOf(lowest));
    else context.lineTo(column, yOf(lowest));
    context.lineTo(column, yOf(highest));
    context.lineTo(column, yOf(last));
    isFirstColumn = false;
  };
  for (let number = energies.from; number < energies.to; number += 1) {
    const moment = energies.at(number);
    const value = valueOf(moment);
    const columnOfMoment = Math.round(xOf(moment.time));
    if (columnOfMoment !== column) {
      if (column !== null) drawColumn();
      column = columnOfMoment;
      lowest = value;
      highest = value;
    }
    lowest = Math.min(lowest, value);
    highest = Math.max(highest, value);
    last = value;
  }
  if (column !== null) drawColumn();
  context.stroke();
}

// energies: the moments to draw, { from, to, at(number) }: at(number) for from <= number <
// to gives a moment { time (fs), etot, epot (hartree) }, in the order of time.
// lookedAt: the time of the moment that is looked at, fs, when it is not the last one: a
// line is drawn there.
export function drawEnergy(canvas, energies, lookedAt = null) {
  const ready = madeReady(canvas);
  const { context, pixelRatio, box } = ready;
  if (energies.to - energies.from < 2) return;

  const first = energies.at(energies.from);
  const final = energies.at(energies.to - 1);
  const inVolts = (energy) => (energy - first.epot) * HARTREE_EV;
  const range = rangeOf(energies);
  let low = inVolts(range.lowest);
  let high = inVolts(range.highest);
  // A run that hardly changes its energy is not blown up to fill the plot.
  if (high - low < 0.02) {
    const middle = (high + low) / 2;
    low = middle - 0.01;
    high = middle + 0.01;
  }

  const startTime = first.time;
  const endTime = final.time;
  const xOf = acrossOf(box, startTime, endTime);
  const yOfVolts = (volts) => box.top + ((high - volts) / (high - low)) * (box.bottom - box.top);
  const yOf = (energy) => yOfVolts(inVolts(energy));

  // the lowest and the highest value, with a line each, and the line of zero between them
  context.fillStyle = TEXT;
  context.strokeStyle = GRID;
  context.lineWidth = pixelRatio;
  context.textBaseline = 'middle';
  context.textAlign = 'right';
  const gridLine = (volts) => {
    context.beginPath();
    context.moveTo(box.left, yOfVolts(volts));
    context.lineTo(box.right, yOfVolts(volts));
    context.stroke();
  };
  for (const volts of [low, high]) {
    gridLine(volts);
    context.fillText(volts.toFixed(2).replace('-', '−'), box.left - 4 * pixelRatio, yOfVolts(volts));
  }
  if (low < 0 && high > 0) gridLine(0);

  writeEndTime(ready, endTime);

  context.lineJoin = 'round';
  context.strokeStyle = POTENTIAL;
  context.lineWidth = pixelRatio;
  drawSeries(context, energies, (moment) => moment.epot, xOf, yOf);
  context.strokeStyle = TOTAL;
  context.lineWidth = 1.6 * pixelRatio;
  drawSeries(context, energies, (moment) => moment.etot, xOf, yOf);

  drawMomentLine(ready, xOf, lookedAt, startTime, endTime);

  // direct labels instead of a legend box
  context.fillStyle = TEXT;
  context.fillText('eV', 2 * pixelRatio, box.top - 4 * pixelRatio);
  context.fillStyle = TOTAL;
  context.fillText('total', box.left + 4 * pixelRatio, box.top - 4 * pixelRatio);
  context.fillStyle = POTENTIAL;
  context.fillText('potential', box.left + 52 * pixelRatio, box.top - 4 * pixelRatio);
}

// ---- the spectrum

// The colours of a strength, from none to the strongest there is, as sound is drawn in
// audio editors: from a dark purple through red and orange to a light yellow, each lighter
// than the one before. The first is a little apart from the dark of the page, so that a
// time with a spectrum and nothing vibrating can be told from a time without one.
// SHADES[shade] is [red, green, blue], for shade from 0 to 255.
const SHADES = [];
{
  // [how strong (0 to 1), red, green, blue]
  const stops = [
    [0, 24, 12, 48], [0.2, 66, 10, 104], [0.4, 120, 28, 109], [0.55, 165, 44, 96],
    [0.7, 207, 68, 70], [0.82, 237, 105, 37], [0.92, 251, 155, 6], [1, 252, 240, 120],
  ];
  for (let shade = 0; shade < 256; shade += 1) {
    const strength = shade / 255;
    let upper = 1;
    while (stops[upper][0] < strength) {
      upper += 1;
    }
    const below = stops[upper - 1];
    const above = stops[upper];
    const share = (strength - below[0]) / (above[0] - below[0]);
    SHADES.push([1, 2, 3].map((part) => Math.round(below[part] + share * (above[part] - below[part]))));
  }
}

// How many times weaker than the strongest a vibration may be and still be drawn, as a
// power of ten: two is a hundred times.
const DECADES_DRAWN = 2;

// The shade of a strength among the strongest there is. The shades go by how many times
// weaker a vibration is, not by how much: each ten times weaker is half of the way down
// to nothing. So a vibration with a tenth of the energy of the strongest one is still
// plain to see, as sound is drawn in decibels.
function shadeOf(strength, strongest) {
  if (strength <= 0 || strongest <= 0) return 0;
  const decadesBelow = Math.log10(strongest / strength);
  const level = 1 - decadesBelow / DECADES_DRAWN;
  if (level <= 0) return 0;
  return Math.round(255 * level);
}

// ---- the scale of the frequencies
// 'linear': from 0 to TOP, a step of a thousand everywhere the same height, as tables and
// printed spectra of vibrations have it. 'log': from LOWEST_ON_LOG to TOP, each doubling
// the same height, as audio editors have it: the slow vibrations get more room and the
// fast ones less.
const LOWEST_ON_LOG = 50;
const NUMBERS_ON_LOG = [100, 200, 500, 1000, 2000, 4000];

// How far up the plot a frequency stands, as a share of its height: 0 at the bottom, 1 at
// the top.
function shareOf(wavenumber, scale) {
  if (scale === 'log') {
    const raised = Math.max(wavenumber, LOWEST_ON_LOG);
    return Math.log(raised / LOWEST_ON_LOG) / Math.log(TOP / LOWEST_ON_LOG);
  }
  return wavenumber / TOP;
}

// The frequency that stands this far up the plot: what shareOf is asked backwards.
function wavenumberAt(share, scale) {
  if (scale === 'log') return LOWEST_ON_LOG * (TOP / LOWEST_ON_LOG) ** share;
  return share * TOP;
}

// The numbers written along the frequencies, cm⁻¹, from the bottom up: those that have
// the room, each at least this many px from the one before.
function numbersAlong(scale, plotHeight, roomOfANumber) {
  const wanted = [];
  if (scale === 'log') {
    wanted.push(...NUMBERS_ON_LOG);
  } else {
    for (let wavenumber = 0; wavenumber <= TOP; wavenumber += 1000) {
      wanted.push(wavenumber);
    }
  }
  const written = [];
  let heightOfLast = -Infinity;
  for (const wavenumber of wanted) {
    const height = shareOf(wavenumber, scale) * plotHeight;
    if (height - heightOfLast < roomOfANumber) continue;
    written.push(wavenumber);
    heightOfLast = height;
  }
  return written;
}

// The spectrum as an image: across, a pixel for every window; down, a pixel for every px
// of the height of the plot, each with the colour of the row whose frequency stands
// there. Nothing where a window has no picture. It is painted anew for every drawing,
// which takes no time to speak of, and then stretched across the plot in one go. It is
// made when the first spectrum is drawn.
let sheet = null;

function paintSheet(picture, height, scale) {
  if (sheet === null) sheet = document.createElement('canvas');
  const width = picture.columns.length;
  sheet.width = width;
  sheet.height = height;
  const { rows, rowStep } = picture.measures;

  // The rows that are drawn at each px down the plot: from rowFrom[down] up to, and not
  // with, rowTo[down]. Where the rows are closer than a px, a px has several, and shows
  // the strongest of them: a thin line is not lost between two px.
  const rowFrom = new Uint16Array(height);
  const rowTo = new Uint16Array(height);
  for (let down = 0; down < height; down += 1) {
    const lowerEdge = wavenumberAt(1 - (down + 1) / height, scale);
    const upperEdge = wavenumberAt(1 - down / height, scale);
    const first = Math.min(rows - 1, Math.round(lowerEdge / rowStep));
    const afterLast = Math.min(rows, Math.round(upperEdge / rowStep));
    rowFrom[down] = first;
    rowTo[down] = Math.max(first + 1, afterLast);
  }

  const context = sheet.getContext('2d');
  const image = context.createImageData(width, height);
  for (let number = 0; number < width; number += 1) {
    const strengths = picture.columns[number].strengths;
    if (!strengths) continue;
    for (let down = 0; down < height; down += 1) {
      let strength = 0;
      for (let row = rowFrom[down]; row < rowTo[down]; row += 1) {
        strength = Math.max(strength, strengths[row]);
      }
      const colour = SHADES[shadeOf(strength, picture.strongest)];
      const pixel = 4 * (down * width + number);
      image.data[pixel] = colour[0];
      image.data[pixel + 1] = colour[1];
      image.data[pixel + 2] = colour[2];
      image.data[pixel + 3] = 255;
    }
  }
  context.putImageData(image, 0, 0);
}

// moments: the moments the spectrum is of, { from, to, at(number) }: their first and last
// time are the ends of the plot, as on the plot of the energies.
// picture: the spectrum of them, as spectrum.js answers it: { columns, strongest, measures }.
// lookedAt: the time of the moment that is looked at, fs, or null.
// warning: a few words written over the plot in the colour of a warning, or ''.
// scale: of the frequencies, 'linear' or 'log'.
export function drawSpectrum(canvas, moments, picture, { lookedAt = null, warning = '', scale = 'linear' } = {}) {
  const ready = madeReady(canvas);
  const { context, pixelRatio, box } = ready;
  if (moments.to - moments.from < 2) return;

  const startTime = moments.at(moments.from).time;
  const endTime = moments.at(moments.to - 1).time;
  const xOf = acrossOf(box, startTime, endTime);
  const plotHeight = box.bottom - box.top;
  const yOf = (wavenumber) => box.bottom - shareOf(wavenumber, scale) * plotHeight;

  if (picture.columns.length > 0 && plotHeight >= 1) {
    paintSheet(picture, Math.round(plotHeight), scale);
    // The windows follow each other without a gap, the first and the last a little beyond
    // the ends of the plot: the image is cut off there.
    const left = xOf(picture.columns[0].from);
    const right = xOf(picture.columns[picture.columns.length - 1].to);
    context.save();
    context.beginPath();
    context.rect(box.left, box.top, box.right - box.left, plotHeight);
    context.clip();
    context.imageSmoothingEnabled = false;
    context.drawImage(sheet, left, box.top, right - left, plotHeight);
    context.restore();
  }

  // the numbers along the frequencies, each with a short mark
  context.fillStyle = TEXT;
  context.strokeStyle = GRID;
  context.lineWidth = pixelRatio;
  context.textBaseline = 'middle';
  context.textAlign = 'right';
  for (const wavenumber of numbersAlong(scale, plotHeight, 14 * pixelRatio)) {
    context.beginPath();
    context.moveTo(box.left - 3 * pixelRatio, yOf(wavenumber));
    context.lineTo(box.left, yOf(wavenumber));
    context.stroke();
    context.fillText(String(wavenumber), box.left - 5 * pixelRatio, yOf(wavenumber));
  }

  writeEndTime(ready, endTime);
  drawMomentLine(ready, xOf, lookedAt, startTime, endTime);

  context.fillStyle = TEXT;
  context.fillText('cm⁻¹', 2 * pixelRatio, box.top - 4 * pixelRatio);
  context.fillStyle = WARNING;
  if (warning) context.fillText(warning, box.left + 4 * pixelRatio, box.top - 4 * pixelRatio);
}

// What of the spectrum is at a point of its canvas: { time (fs), wavenumber (cm⁻¹) }, or
// null beside the plot. x, y: the point, px of the page from the left top corner of the
// canvas. moments and scale: as drawSpectrum takes them.
export function spectrumAt(canvas, moments, x, y, scale = 'linear') {
  if (moments.to - moments.from < 2) return null;
  const box = plotBox(canvas.clientWidth, canvas.clientHeight, 1);
  const isOnThePlot = x >= box.left && x <= box.right && y >= box.top && y <= box.bottom;
  if (!isOnThePlot) return null;
  const startTime = moments.at(moments.from).time;
  const endTime = moments.at(moments.to - 1).time;
  const across = (x - box.left) / (box.right - box.left);
  const up = (box.bottom - y) / (box.bottom - box.top);
  return { time: startTime + across * (endTime - startTime), wavenumber: wavenumberAt(up, scale) };
}
