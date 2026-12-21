// Energy against time during the dynamics: total and potential energy, in eV relative to
// the potential energy at the first of the moments drawn.
//
// The plot is drawn from the moments themselves, every time, and keeps no copy of them: a
// stretch of the run of any length is drawn whole. Where more moments fall into one column
// of pixels than can be told apart, the column has its lowest and its highest value, so a
// short swing in a long run is still there.
import { HARTREE_EV } from '../engine/src/units.js';

const TOTAL = '#6aa9ff';
const POTENTIAL = '#b9bfcc';
const GRID = 'rgba(255,255,255,.10)';
const TEXT = '#9299a8';
const MOMENT = '#e7e9ee';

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
  const pixelRatio = Math.min(window.devicePixelRatio || 1, 2);
  const width = Math.round(canvas.clientWidth * pixelRatio);
  const height = Math.round(canvas.clientHeight * pixelRatio);
  if (canvas.width !== width || canvas.height !== height) {
    canvas.width = width;
    canvas.height = height;
  }
  const context = canvas.getContext('2d');
  context.clearRect(0, 0, width, height);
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

  const pad = { left: 34 * pixelRatio, right: 6 * pixelRatio, top: 18 * pixelRatio, bottom: 14 * pixelRatio };
  const startTime = first.time;
  const endTime = final.time;
  const xOf = (time) => pad.left + ((time - startTime) / (endTime - startTime)) * (width - pad.left - pad.right);
  const yOfVolts = (volts) => pad.top + ((high - volts) / (high - low)) * (height - pad.top - pad.bottom);
  const yOf = (energy) => yOfVolts(inVolts(energy));

  // the lowest and the highest value, with a line each, and the line of zero between them
  context.font = `${Math.round(10 * pixelRatio)}px system-ui, sans-serif`;
  context.fillStyle = TEXT;
  context.strokeStyle = GRID;
  context.lineWidth = pixelRatio;
  context.textBaseline = 'middle';
  context.textAlign = 'right';
  const gridLine = (volts) => {
    context.beginPath();
    context.moveTo(pad.left, yOfVolts(volts));
    context.lineTo(width - pad.right, yOfVolts(volts));
    context.stroke();
  };
  for (const volts of [low, high]) {
    gridLine(volts);
    context.fillText(volts.toFixed(2).replace('-', '−'), pad.left - 4 * pixelRatio, yOfVolts(volts));
  }
  if (low < 0 && high > 0) gridLine(0);

  // the time the plot ends at
  context.textBaseline = 'alphabetic';
  const endText = endTime >= 2000 ? `${(endTime / 1000).toFixed(2)} ps` : `${endTime.toFixed(0)} fs`;
  context.fillText(endText, width - pad.right, height - 2 * pixelRatio);
  context.textAlign = 'left';

  context.lineJoin = 'round';
  context.strokeStyle = POTENTIAL;
  context.lineWidth = pixelRatio;
  drawSeries(context, energies, (moment) => moment.epot, xOf, yOf);
  context.strokeStyle = TOTAL;
  context.lineWidth = 1.6 * pixelRatio;
  drawSeries(context, energies, (moment) => moment.etot, xOf, yOf);

  if (lookedAt !== null && lookedAt >= startTime && lookedAt <= endTime) {
    context.strokeStyle = MOMENT;
    context.lineWidth = 1.5 * pixelRatio;
    context.beginPath();
    context.moveTo(xOf(lookedAt), pad.top);
    context.lineTo(xOf(lookedAt), height - pad.bottom);
    context.stroke();
  }

  // direct labels instead of a legend box
  context.fillStyle = TEXT;
  context.fillText('eV', 2 * pixelRatio, pad.top - 4 * pixelRatio);
  context.fillStyle = TOTAL;
  context.fillText('total', pad.left + 4 * pixelRatio, pad.top - 4 * pixelRatio);
  context.fillStyle = POTENTIAL;
  context.fillText('potential', pad.left + 52 * pixelRatio, pad.top - 4 * pixelRatio);
}
