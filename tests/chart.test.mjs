// The plot of the energies (app/src/chart.js): a run of any length is drawn whole, and
// what happened in a short stretch of a long run is not lost.
//   node tests/chart.test.mjs
// The canvas is a stand-in that records what is drawn on it.
globalThis.window = { devicePixelRatio: 1 };
const { drawEnergy } = await import('../app/src/chart.js');

let failed = 0;
function check(holds, what, why = '') {
  console.log(`${holds ? '  ok ' : 'FAIL '} ${what}`);
  if (!holds) {
    failed += 1;
    if (why) console.log(`      ${why}`);
  }
}

// A canvas 300 px wide and 100 px high whose context keeps the points of every line drawn.
function recordingCanvas() {
  const lines = [];
  let line = null;
  const context = {
    clearRect() {},
    fillText() {},
    beginPath() { line = []; },
    moveTo(x, y) { line.push([x, y]); },
    lineTo(x, y) { line.push([x, y]); },
    stroke() { lines.push({ colour: context.strokeStyle, points: line }); },
  };
  return { canvas: { clientWidth: 300, clientHeight: 100, width: 0, height: 0, getContext: () => context }, lines };
}

const HARTREE_EV = 27.211386245988;
const POTENTIAL = '#b9bfcc';
const TOTAL = '#6aa9ff';

// ---- a long run with a short event early in it
{
  // 20 ps of a flat energy, a moment every half femtosecond; between 199 and 201 fs the
  // potential energy falls by 1 eV and comes back: four moments of forty thousand.
  const moments = [];
  for (let step = 0; step <= 40000; step += 1) {
    const time = step / 2;
    const inTheDip = time >= 199 && time <= 201;
    moments.push({ time, epot: inTheDip ? -1 / HARTREE_EV : 0, etot: 0.5 / HARTREE_EV });
  }
  const { canvas, lines } = recordingCanvas();
  drawEnergy(canvas, { from: 0, to: moments.length, at: (number) => moments[number] });
  const potential = lines.find((line) => line.colour === POTENTIAL);
  const total = lines.find((line) => line.colour === TOTAL);
  const heights = potential.points.map((point) => point[1]);
  const lowestDrawn = Math.max(...heights);
  const highestDrawn = Math.min(...heights);
  check(potential.points.length < 1000, `forty thousand moments are drawn with a few points for each column of pixels (${potential.points.length} points)`);
  check(lowestDrawn - highestDrawn > 30, 'a dip that lasts four moments of forty thousand is on the plot at its full depth', `drawn from ${highestDrawn} to ${lowestDrawn} px`);
  const columnOfTheDip = potential.points.find((point) => point[1] === lowestDrawn)[0];
  check(columnOfTheDip >= 34 && columnOfTheDip <= 40, `and stands where it happened, at the start of the run (column ${columnOfTheDip})`);
  const flat = total.points.every((point) => Math.abs(point[1] - total.points[0][1]) < 1e-9);
  check(flat, 'an energy that does not change is a level line');
}

// ---- a stretch of the moments
{
  const moments = [];
  for (let step = 0; step <= 1000; step += 1) {
    moments.push({ time: step / 2, epot: step < 500 ? 5 : 0.001 * step, etot: 1 });
  }
  const { canvas, lines } = recordingCanvas();
  drawEnergy(canvas, { from: 500, to: moments.length, at: (number) => moments[number] });
  const potential = lines.find((line) => line.colour === POTENTIAL);
  const firstColumn = potential.points[0][0];
  const lastColumn = potential.points.at(-1)[0];
  check(firstColumn === 34 && lastColumn === 294, 'a stretch of the moments fills the plot from its first moment to its last', `${firstColumn} to ${lastColumn}`);
  const { canvas: empty, lines: none } = recordingCanvas();
  drawEnergy(empty, { from: 1000, to: 1001, at: (number) => moments[number] });
  check(none.length === 0, 'one moment is no plot');
}

console.log(failed ? `\n${failed} checks FAILED` : '\nall checks passed');
process.exit(failed ? 1 : 0);
