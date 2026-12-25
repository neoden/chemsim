// The spectrum of the vibrations of the world along a run: at each time, how strongly the
// atoms move at each frequency. It is worked out by the page from the film, from where the
// atoms were at each moment, and asks nothing of the run.
//
// What is measured is the motion of all the atoms together. The velocity of every atom
// along every axis is taken over a stretch of time (a window), split into frequencies, and
// the squares are added up, each weighed by the mass of its atom: the kinetic energy of
// the motion at that frequency. A vibration of the molecule is a line at its own frequency,
// whichever atoms take part in it.
//
// The windows follow each other an eighth of their length apart, so one picture tells what
// was vibrating around a time, and the next one a little later. How long a window is can
// be chosen (WINDOWS_FS). A longer window tells two close frequencies apart better, and
// tells worse when something changed: twice as long, the rows of the picture are half as
// far apart and the pictures twice as far.
//
// At the two ends of the run a window has less to go by: it is of as much of the run as
// there is within its reach, half of its length at the least. A shorter window tells
// frequencies apart worse, so there the lines are wider; and while the run goes on, the
// pictures near its end are worked out again as more of it comes within their reach.
// A picture once worked out of a whole window is never worked out again: not when the
// film of a long run lets go of the moments it was made of.
//
// Frequencies are said as wavenumbers, cm⁻¹, as the tables of vibrations have them: the
// stretching of O–H is near 3700, of C–H near 3000, of C=O near 1700.
import { MASSES } from '../engine/src/units.js';

// One turn in a femtosecond, as a wavenumber: 1 / (the speed of light · 1 fs), cm⁻¹.
const WAVENUMBERS_PER_TURN_IN_FS = 33356.40952;

// The lengths a window can have, fs, and the one it has unless another is chosen. Inside a
// window the atoms are read every femtosecond, so a window is of as many samples as it is
// femtoseconds long: a power of two, as the transform below wants.
export const WINDOWS_FS = [256, 512, 1024, 2048, 4096];
export const WINDOW_AT_FIRST_FS = 512;
const GRID_FS = 1;

// The frequencies of a picture go up to this, cm⁻¹. Nothing in a molecule vibrates faster
// than hydrogen in H₂, near 4400 cm⁻¹.
export const TOP = 4500;

// Between two moments of the film an atom is taken to go in a straight line. That is wrong
// by little while the moments are no further apart than this, fs: even with every two
// moments 3 fs apart the fastest vibration would still be followed (it turns once in 7 fs),
// at half its strength.
export const LARGEST_GAP_FS = 3;
// Two moments further apart than that are a hole in the film: what the atoms did there is
// not known. A window may have a sixteenth of its length in holes. The straight lines drawn
// through them then make a line of the spectrum weaker by a quarter at the most, and add
// beside it less than a fiftieth of its strength, the faintest that is drawn. A window
// with more in holes has no picture: of a film that has a moment here and there a fast
// vibration would show as a slow one that is not there.
export const LARGEST_SHARE_IN_HOLES = 1 / 16;

// What follows from the length of a window:
//   windowFs     the length itself, fs
//   hopFs        how far the next window begins after it, fs
//   shortestFs   how much of the run there must be for the first picture, fs
//   edgeStepFs   the ends of what the windows are taken of are whole numbers of this, fs:
//                the pictures near the end of the run are worked out again when the run
//                has gone on by this much, not with every step
//   rowStep      how far apart the rows of a picture are, cm⁻¹: row 0 is no vibration at
//                all, and each next one is this much higher
//   rows         how many rows reach TOP
export function measuresOf(windowFs) {
  const rowStep = WAVENUMBERS_PER_TURN_IN_FS / windowFs;
  return {
    windowFs,
    hopFs: windowFs / 8,
    shortestFs: windowFs / 2,
    edgeStepFs: windowFs / 16,
    rowStep,
    rows: Math.floor(TOP / rowStep) + 1,
  };
}

// ---- the transform: numbers along time into as many numbers along frequency

// What the transform of this many samples goes by, made once for each size:
//   cosines, sines   one turn in `samples` steps, the first half of it
//   reversed         where each sample goes before the transform: to the place whose
//                    number is its own with the binary digits in the opposite order
const tablesBySize = new Map();

function tablesOf(samples) {
  if (tablesBySize.has(samples)) return tablesBySize.get(samples);
  const cosines = new Float64Array(samples / 2);
  const sines = new Float64Array(samples / 2);
  for (let step = 0; step < samples / 2; step += 1) {
    cosines[step] = Math.cos((2 * Math.PI * step) / samples);
    sines[step] = Math.sin((2 * Math.PI * step) / samples);
  }
  const reversed = new Uint16Array(samples);
  const digits = Math.log2(samples);
  for (let sample = 0; sample < samples; sample += 1) {
    let turnedRound = 0;
    for (let digit = 0; digit < digits; digit += 1) {
      const isSet = (sample >> digit) & 1;
      if (isSet) turnedRound |= 1 << (digits - 1 - digit);
    }
    reversed[sample] = turnedRound;
  }
  const tables = { samples, cosines, sines, reversed };
  tablesBySize.set(samples, tables);
  return tables;
}

// The fast Fourier transform, in place: real and imaginary hold tables.samples numbers
// each. After it, the pair at place k says how much there is of the vibration that turns k
// times in that many samples.
function transform(real, imaginary, tables) {
  const { samples, cosines, sines, reversed } = tables;
  for (let place = 0; place < samples; place += 1) {
    const other = reversed[place];
    if (other <= place) continue;
    const keptReal = real[place];
    const keptImaginary = imaginary[place];
    real[place] = real[other];
    imaginary[place] = imaginary[other];
    real[other] = keptReal;
    imaginary[other] = keptImaginary;
  }
  for (let size = 2; size <= samples; size *= 2) {
    const half = size / 2;
    const stride = samples / size;
    for (let start = 0; start < samples; start += size) {
      for (let place = 0; place < half; place += 1) {
        const cosine = cosines[place * stride];
        const sine = sines[place * stride];
        const upper = start + place;
        const lower = upper + half;
        const turnedReal = real[lower] * cosine + imaginary[lower] * sine;
        const turnedImaginary = imaginary[lower] * cosine - real[lower] * sine;
        real[lower] = real[upper] - turnedReal;
        imaginary[lower] = imaginary[upper] - turnedImaginary;
        real[upper] += turnedReal;
        imaginary[upper] += turnedImaginary;
      }
    }
  }
}

// ---- one window

// What moves in the world of a moment: for every atom that is present, its three
// coordinates, each as { place (where it stands in the positions of a moment), mass (amu) }.
function coordinatesOf(head) {
  const coordinates = [];
  for (let atom = 0; atom < head.ids.length; atom += 1) {
    if (!head.present[atom]) continue;
    const mass = MASSES[head.numbers[atom]];
    for (let axis = 0; axis < 3; axis += 1) {
      coordinates.push({ place: 3 * atom + axis, mass });
    }
  }
  return coordinates;
}

// The number of the first moment at this time or after it. There is one: the caller asks
// for times the moments reach.
function firstAtOrAfter(moments, time) {
  let low = moments.from;
  let high = moments.to - 1;
  while (low < high) {
    const middle = (low + high) >> 1;
    if (moments.at(middle).time < time) {
      low = middle + 1;
    } else {
      high = middle;
    }
  }
  return low;
}

// The weight of each of the samples of a window: none at its ends and full in its middle,
// so that a vibration cut off by the ends of the window does not smear over all
// frequencies.
function weightsOf(count) {
  const weights = new Float64Array(count);
  for (let sample = 0; sample < count; sample += 1) {
    weights[sample] = 0.5 - 0.5 * Math.cos((2 * Math.PI * sample) / count);
  }
  return weights;
}

// The picture of one window: { strengths, strongest }, or null when the film has too few
// moments in it. strengths: for each row, the kinetic energy of the motion at its
// frequency, in units of its own (amu · bohr² / fs²): only how the rows compare is used.
// measures: of the windows, as measuresOf gives them. from, to: the stretch of time this
// one is of, fs, whole femtoseconds and no longer than a window; endNumber: the first
// moment at its end or after it. The moments are of one set of atoms and reach back to
// `from`.
function columnOf(moments, measures, endNumber, from, to) {
  // back to the last moment at the start of the window or before it, adding up on the way
  // how much of the window lies in holes of the film
  let number = endNumber;
  let inHoles = 0;
  while (number > moments.from && moments.at(number).time > from) {
    const later = moments.at(number).time;
    const earlier = moments.at(number - 1).time;
    if (later - earlier > LARGEST_GAP_FS) inHoles += Math.min(later, to) - Math.max(earlier, from);
    number -= 1;
  }
  if (inHoles > LARGEST_SHARE_IN_HOLES * (to - from)) return null;

  // where every coordinate was at each femtosecond of the window
  const count = Math.round((to - from) / GRID_FS);
  const coordinates = coordinatesOf(moments.at(endNumber).head);
  const tracks = coordinates.map(() => new Float64Array(count + 1));
  for (let sample = 0; sample <= count; sample += 1) {
    const time = from + sample * GRID_FS;
    while (number < endNumber && moments.at(number + 1).time <= time) {
      number += 1;
    }
    const before = moments.at(number);
    const after = number < endNumber ? moments.at(number + 1) : before;
    const apart = after.time - before.time;
    const share = apart > 0 ? (time - before.time) / apart : 0;
    for (let one = 0; one < coordinates.length; one += 1) {
      const place = coordinates[one].place;
      const was = before.positions[place];
      const willBe = after.positions[place];
      tracks[one][sample] = was + share * (willBe - was);
    }
  }

  const weights = weightsOf(count);
  let weightSquares = 0;
  for (let sample = 0; sample < count; sample += 1) {
    weightSquares += weights[sample] * weights[sample];
  }

  const samples = measures.windowFs / GRID_FS;
  const tables = tablesOf(samples);
  const strengths = new Float32Array(measures.rows);
  const real = new Float64Array(samples);
  const imaginary = new Float64Array(samples);
  for (let one = 0; one < coordinates.length; one += 1) {
    const track = tracks[one];
    // The velocity is how far the coordinate went in a femtosecond. What it has of going
    // steadily one way is taken out: flying is not a vibration. A window shorter than a
    // whole one is followed by nothing.
    const steady = (track[count] - track[0]) / count;
    real.fill(0);
    imaginary.fill(0);
    for (let sample = 0; sample < count; sample += 1) {
      const went = track[sample + 1] - track[sample];
      real[sample] = (went - steady) * weights[sample];
    }
    transform(real, imaginary, tables);
    // Divided by the weights it was taken with, a vibration is as strong in a short window
    // as in a whole one.
    const mass = coordinates[one].mass;
    for (let row = 0; row < measures.rows; row += 1) {
      const square = real[row] * real[row] + imaginary[row] * imaginary[row];
      strengths[row] += (mass * square) / weightSquares;
    }
  }

  let strongest = 0;
  for (let row = 0; row < measures.rows; row += 1) {
    strongest = Math.max(strongest, strengths[row]);
  }
  return { strengths, strongest };
}

// ---- the picture of a stretch of the film

// Works out the spectrum of the moments it is asked about and keeps the windows it has
// worked out: with every frame of a run only the newest ones are new.
export function createSpectrum() {
  // The windows worked out, for each length of a window apart, kept by the moment each
  // ends with: for that moment, by the time the window ends at, { from, column }: where it
  // begins and its picture. A window is of the moments before its end, which cannot change
  // without that last one being another moment; and what the film lets go of at its start
  // is let go of here as well, once no window in sight ends there.
  const keptByLength = new Map();

  function keptOf(windowFs) {
    if (!keptByLength.has(windowFs)) keptByLength.set(windowFs, new WeakMap());
    return keptByLength.get(windowFs);
  }

  // The picture of the window from `from` to `to`. A window that was worked out when the
  // moments reached further back is of more of the run than could be had now, and is
  // answered as it is: when a long run lets go of its oldest moments, the pictures at the
  // start of what is left stay as they were, and are not worked out again of less.
  function windowOf(moments, measures, from, to) {
    const kept = keptOf(measures.windowFs);
    const endNumber = firstAtOrAfter(moments, to);
    const endMoment = moments.at(endNumber);
    let endingThere = kept.get(endMoment);
    if (!endingThere) {
      endingThere = new Map();
      kept.set(endMoment, endingThere);
    }
    const known = endingThere.get(to);
    if (known && known.from <= from) return known.column;
    const column = columnOf(moments, measures, endNumber, from, to);
    endingThere.set(to, { from, column });
    return column;
  }

  // moments: { from, to, at(number) }, as the plot of the energies takes them: at(number)
  // gives a moment of the film, { time (fs), positions, head }, in the order of time, all
  // of one set of atoms.
  // windowFs: how long a window is, one of WINDOWS_FS.
  // Answers { columns, strongest, measures }. columns: the windows in the order of time,
  // one every hop from the first moment to the last, each { from, to, strengths }: the
  // stretch of time it is drawn over, fs (a hop wide, about the middle of the window), and
  // the strength of each row, or null where the film has too few moments. There are none
  // while the moments are of less than the shortest stretch. strongest: the largest
  // strength there is. measures: of these windows, as measuresOf gives them.
  function picture(moments, windowFs = WINDOW_AT_FIRST_FS) {
    const measures = measuresOf(windowFs);
    const { hopFs, edgeStepFs } = measures;
    const columns = [];
    let strongest = 0;
    if (moments.to - moments.from < 2) return { columns, strongest, measures };

    // what the windows are taken of: the moments, to whole steps of the edge
    const firstTime = moments.at(moments.from).time;
    const lastTime = moments.at(moments.to - 1).time;
    const runFrom = Math.ceil(firstTime / edgeStepFs) * edgeStepFs;
    const runTo = Math.floor(lastTime / edgeStepFs) * edgeStepFs;
    if (runTo - runFrom < measures.shortestFs) return { columns, strongest, measures };

    const firstWindow = Math.floor(runFrom / hopFs);
    const lastWindow = Math.ceil(runTo / hopFs);
    for (let window = firstWindow; window <= lastWindow; window += 1) {
      const middle = window * hopFs;
      const from = Math.max(middle - windowFs / 2, runFrom);
      const to = Math.min(middle + windowFs / 2, runTo);
      const column = windowOf(moments, measures, from, to);
      const strengths = column ? column.strengths : null;
      columns.push({ from: middle - hopFs / 2, to: middle + hopFs / 2, strengths });
      if (column) strongest = Math.max(strongest, column.strongest);
    }
    return { columns, strongest, measures };
  }

  return { picture };
}
