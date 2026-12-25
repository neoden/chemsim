// The spectrum of the vibrations (app/src/spectrum.js): a vibration stands at its own
// frequency, from the first moment of the run to the last; a heavy atom counts for more,
// flying is not a vibration, a film with too few moments has no picture, and a window
// worked out once is not worked out again.
//   node tests/spectrum.test.mjs
const { createSpectrum, measuresOf, WINDOWS_FS, WINDOW_AT_FIRST_FS, TOP } = await import('../app/src/spectrum.js');
// The window the checks are made with, unless they say another: the one the page has at first.
const { windowFs: WINDOW_FS, hopFs: HOP_FS, shortestFs: SHORTEST_FS, rowStep: ROW_STEP, rows: ROWS } = measuresOf(WINDOW_AT_FIRST_FS);

let failed = 0;
function check(holds, what, why = '') {
  console.log(`${holds ? '  ok ' : 'FAIL '} ${what}`);
  if (!holds) {
    failed += 1;
    if (why) console.log(`      ${why}`);
  }
}

// One turn in a femtosecond, cm⁻¹.
const WAVENUMBERS_PER_TURN_IN_FS = 33356.40952;

// A film of made-up moments. atoms: the atomic number of each; positionsAt(time): where
// they are, flat; times: the time of each moment, fs.
function filmOf(atoms, positionsAt, times) {
  const head = {
    ids: atoms.map((_, atom) => `X${atom + 1}`),
    numbers: atoms,
    present: atoms.map(() => true),
  };
  const moments = times.map((time) => ({ time, head, positions: Float64Array.from(positionsAt(time)) }));
  return { from: 0, to: moments.length, at: (number) => moments[number], list: moments };
}

function evenTimes(until, step) {
  const times = [];
  for (let number = 0; number * step <= until; number += 1) {
    times.push(number * step);
  }
  return times;
}

// A coordinate that swings at this wavenumber.
function swing(wavenumber, time, amplitude = 0.1) {
  return amplitude * Math.sin((2 * Math.PI * wavenumber * time) / WAVENUMBERS_PER_TURN_IN_FS);
}

// The row with the largest strength, and the wavenumber it stands for.
function strongestRow(strengths) {
  let best = 0;
  for (let row = 1; row < strengths.length; row += 1) {
    if (strengths[row] > strengths[best]) best = row;
  }
  return best;
}

const HYDROGEN = 1;
const OXYGEN = 8;

// The strength of all the rows of a window together.
function whole(strengths) {
  let sum = 0;
  for (const strength of strengths) {
    sum += strength;
  }
  return sum;
}

// The number of the column that is drawn at this time.
function columnAt(columns, time) {
  return columns.findIndex((column) => column.from <= time && time < column.to);
}

// ---- one vibration
{
  const film = filmOf([HYDROGEN], (time) => [swing(3700, time), 0, 0], evenTimes(2000, 0.5));
  const { columns, strongest } = createSpectrum().picture(film);
  const sideBySide = columns.every((column, number) => column.to - column.from === HOP_FS && (number === 0 || column.from === columns[number - 1].to));
  check(sideBySide && columns[0].from <= 0 && columns[0].to > 0 && columns.at(-1).from < 2000 && columns.at(-1).to >= 2000,
    `2 ps of film have a window every ${HOP_FS} fs from the first moment to the last, with no room between them (${columns.length} of them)`,
    `from ${columns[0].from} to ${columns.at(-1).to} fs`);
  const rows = columns.map((column) => strongestRow(column.strengths));
  const expectedRow = Math.round(3700 / ROW_STEP);
  check(rows.every((row) => row === expectedRow),
    `a hydrogen swinging at 3700 cm⁻¹ is a line at ${(expectedRow * ROW_STEP).toFixed(0)} cm⁻¹ in every window (rows are ${ROW_STEP.toFixed(0)} cm⁻¹ apart)`,
    `rows ${[...new Set(rows)].join(', ')}`);
  const inTheMiddle = columns[columnAt(columns, 1000)].strengths;
  const farInTheMiddle = Math.max(...inTheMiddle.filter((_, row) => Math.abs(row - expectedRow) > 3));
  check(farInTheMiddle < 1e-4 * strongest, 'in the middle of the run there is nothing three rows away from it', `${(farInTheMiddle / strongest).toExponential(1)} of the line`);
  const atTheStart = columns[0].strengths;
  const farAtTheStart = Math.max(...atTheStart.filter((_, row) => Math.abs(row - expectedRow) > 6));
  const nearAtTheStart = atTheStart[expectedRow - 2] + atTheStart[expectedRow + 2];
  const nearInTheMiddle = inTheMiddle[expectedRow - 2] + inTheMiddle[expectedRow + 2];
  check(nearAtTheStart > 10 * nearInTheMiddle && farAtTheStart < 1e-4 * strongest,
    'at the start of the run, where a window has half of its length to go by, the line is wider, and still nothing six rows away',
    `two rows away ${(nearAtTheStart / strongest).toExponential(1)} of the line against ${(nearInTheMiddle / strongest).toExponential(1)}, six rows away ${(farAtTheStart / strongest).toExponential(1)}`);
  const ratios = columns.map((column) => whole(column.strengths) / whole(inTheMiddle));
  check(ratios.every((ratio) => Math.abs(ratio - 1) < 0.02),
    'and the vibration is as strong in a short window as in a whole one', `from ${Math.min(...ratios).toFixed(3)} to ${Math.max(...ratios).toFixed(3)} of the middle`);
  check(columns[0].strengths.length === ROWS && (ROWS - 1) * ROW_STEP <= TOP && ROWS * ROW_STEP > TOP, `the rows reach ${TOP} cm⁻¹ (${ROWS} of them)`);
}

// ---- two vibrations, and the masses
{
  // a hydrogen and an oxygen swing equally fast and far, at different frequencies
  const film = filmOf([HYDROGEN, OXYGEN], (time) => [swing(3000, time, 0.1), 0, 0, 0, swing(1500, time, 0.2), 0], evenTimes(1000, 0.5));
  const { columns } = createSpectrum().picture(film);
  const strengths = columns[columnAt(columns, 500)].strengths;
  const hydrogenRow = Math.round(3000 / ROW_STEP);
  const oxygenRow = Math.round(1500 / ROW_STEP);
  const around = (row) => strengths[row - 1] + strengths[row] + strengths[row + 1];
  const ratio = around(oxygenRow) / around(hydrogenRow);
  check(Math.abs(ratio - 15.999 / 1.008) < 0.05 * 15.87,
    `an oxygen moving as fast as a hydrogen is ${ratio.toFixed(1)} times as strong: its line is its kinetic energy`, 'the masses are 15.999 and 1.008');
  const between = strengths[Math.round(2250 / ROW_STEP)];
  check(between < 1e-4 * strengths[hydrogenRow], 'and between the two lines there is nothing');
}

// ---- flying is not a vibration
{
  const swinging = filmOf([OXYGEN], (time) => [0, swing(800, time), 0], evenTimes(1000, 0.5));
  const flyingToo = filmOf([OXYGEN], (time) => [0.01 * time, swing(800, time), 0.5 - 0.003 * time], evenTimes(1000, 0.5));
  const still = createSpectrum().picture(swinging).columns;
  const flying = createSpectrum().picture(flyingToo).columns;
  const line = still[columnAt(still, 500)].strengths[Math.round(800 / ROW_STEP)];
  let largestDifference = 0;
  for (let number = 0; number < still.length; number += 1) {
    for (let row = 0; row < ROWS; row += 1) {
      largestDifference = Math.max(largestDifference, Math.abs(flying[number].strengths[row] - still[number].strengths[row]));
    }
  }
  check(still.length === flying.length && largestDifference < 1e-9 * line,
    'an atom that flies steadily while it swings has the spectrum of its swing alone, in every window', `differs by ${(largestDifference / line).toExponential(1)} of the line`);
}

// ---- the moments need not be evenly apart
{
  // steps of 0.5 fs, then of 0.3 fs, with a few moments missing
  const times = [];
  for (let time = 0; time <= 1200; time += time < 500 ? 0.5 : 0.3) {
    times.push(time);
  }
  const withSomeMissing = times.filter((_, number) => number % 97 !== 5 && number % 97 !== 6);
  const film = filmOf([HYDROGEN], (time) => [swing(1600, time), 0, 0], withSomeMissing);
  const { columns } = createSpectrum().picture(film);
  const rows = columns.map((column) => (column.strengths ? strongestRow(column.strengths) : -1));
  check(rows.every((row) => row === Math.round(1600 / ROW_STEP)),
    'the time step may change and a moment or two may be missing: the line stays where it is', `rows ${[...new Set(rows)].join(', ')}`);
}

// ---- too few moments
{
  // every step for a picosecond, then one moment in 8 fs, as a run at full speed leaves
  const times = [...evenTimes(1000, 0.5), ...evenTimes(1000, 8).slice(1).map((time) => 1000 + time)];
  const film = filmOf([HYDROGEN], (time) => [swing(3700, time), 0, 0], times);
  const { columns } = createSpectrum().picture(film);
  const withPicture = columns.filter((column) => column.strengths !== null);
  const without = columns.filter((column) => column.strengths === null);
  const lastWithPicture = withPicture.at(-1);
  check(withPicture.length > 0 && without.length > 0 && lastWithPicture.to <= 1000 - WINDOW_FS / 2 + HOP_FS,
    `a window that reaches into where the film has a moment in 8 fs has no picture (${withPicture.length} windows with one, ${without.length} without)`,
    `the last picture is drawn up to ${lastWithPicture?.to} fs`);
  check(without.every((column) => column.from >= lastWithPicture.to), 'and where it has every step there is one');
}

// ---- a hole in the film
{
  // every step, but for 28 fs in the middle of the run, where a run near its full speed
  // had no time to put its steps on the film
  const isInTheHole = (time) => time > 1000 && time < 1028;
  const times = evenTimes(2000, 0.5).filter((time) => !isInTheHole(time));
  const whole = filmOf([HYDROGEN], (time) => [swing(3700, time), 0, 0], evenTimes(2000, 0.5));
  const holed = filmOf([HYDROGEN], (time) => [swing(3700, time), 0, 0], times);
  const expectedRow = Math.round(3700 / ROW_STEP);
  const full = createSpectrum().picture(whole).columns;
  const { columns } = createSpectrum().picture(holed);
  check(columns.every((column) => column.strengths !== null && strongestRow(column.strengths) === expectedRow),
    'a film with a hole of 28 fs has its spectrum all the same, the line where it belongs in every window');
  // what the hole does: to the line itself, and to the rows more than three away from it
  let weakestLine = 1;
  let largestBeside = 0;
  for (let number = 0; number < columns.length; number += 1) {
    const line = full[number].strengths[expectedRow];
    weakestLine = Math.min(weakestLine, columns[number].strengths[expectedRow] / line);
    for (let row = 0; row < ROWS; row += 1) {
      if (Math.abs(row - expectedRow) <= 3) continue;
      largestBeside = Math.max(largestBeside, Math.abs(columns[number].strengths[row] - full[number].strengths[row]) / line);
    }
  }
  check(weakestLine > 0.75 && weakestLine < 1, `the line is weaker where the hole is in the middle of a window, by no more than a quarter (${(100 * (1 - weakestLine)).toFixed(0)} %)`);
  check(largestBeside < 0.02, `and away from the line the hole adds under a fiftieth of it, the faintest that is drawn (${(100 * largestBeside).toFixed(2)} %)`);
  // three such holes in one window are more than a sixteenth of it
  const isInAHole = (time) => (time > 900 && time < 928) || (time > 1000 && time < 1028) || (time > 1100 && time < 1128);
  const moreHoles = filmOf([HYDROGEN], (time) => [swing(3700, time), 0, 0], evenTimes(2000, 0.5).filter((time) => !isInAHole(time)));
  const sparse = createSpectrum().picture(moreHoles).columns;
  const without = sparse.filter((column) => column.strengths === null);
  check(without.length > 0 && without.every((column) => column.to > 900 - WINDOW_FS / 2 && column.from < 1128 + WINDOW_FS / 2) && sparse[0].strengths !== null && sparse.at(-1).strengths !== null,
    `a window with more than a sixteenth of its length in holes has no picture (${without.length} of ${sparse.length} windows, those that reach the holes)`);
}

// ---- a short film, and a stretch of a film
{
  const short = filmOf([HYDROGEN], (time) => [swing(1000, time), 0, 0], evenTimes(SHORTEST_FS - 1, 0.5));
  check(createSpectrum().picture(short).columns.length === 0, `a film shorter than ${SHORTEST_FS} fs has no picture yet`);
  const longEnough = filmOf([HYDROGEN], (time) => [swing(1000, time), 0, 0], evenTimes(SHORTEST_FS, 0.5));
  const first = createSpectrum().picture(longEnough).columns;
  check(first.length > 0 && first.every((column) => strongestRow(column.strengths) === Math.round(1000 / ROW_STEP)),
    `one of ${SHORTEST_FS} fs has, with its line where it belongs`);
  const long = filmOf([HYDROGEN], (time) => [swing(1000, time), 0, 0], evenTimes(3000, 0.5));
  const stretch = { from: 2400, to: long.to, at: long.at };
  const { columns } = createSpectrum().picture(stretch);
  check(columns[0].from <= 1200 && columns[0].to > 1200 && columns.at(-1).to >= 3000,
    'of a stretch of the film the windows are of that stretch, from its first moment to its last', `drawn from ${columns[0]?.from} to ${columns.at(-1)?.to} fs, the stretch is from 1200 to 3000 fs`);
}

// ---- what was worked out is kept
{
  const film = filmOf([HYDROGEN], (time) => [swing(2000, time), 0, 0], evenTimes(1536, 0.5));
  const spectrum = createSpectrum();
  const first = spectrum.picture(film);
  const second = spectrum.picture(film);
  const sameArrays = first.columns.every((column, number) => column.strengths === second.columns[number].strengths);
  check(sameArrays, 'asked again about the same moments, the windows are not worked out again');

  // The film goes on by 64 fs. A window that had all of its length before the end of the
  // film is as it was; one that had not is worked out again, of more of the run.
  const longer = filmOf([HYDROGEN], (time) => [swing(2000, time), 0, 0], evenTimes(1600, 0.5));
  const grown = { from: 0, to: longer.to, at: (number) => (number < film.to ? film.at(number) : longer.at(number)) };
  const third = spectrum.picture(grown);
  const hadAllOfIt = (column) => (column.from + column.to) / 2 + WINDOW_FS / 2 <= 1536;
  const wholeOnesKept = first.columns.every((column, number) => !hadAllOfIt(column) || column.strengths === third.columns[number].strengths);
  const othersAgain = first.columns.every((column, number) => hadAllOfIt(column) || column.strengths !== third.columns[number].strengths);
  const again = first.columns.filter((column) => !hadAllOfIt(column)).length;
  check(wholeOnesKept && othersAgain && third.columns.length === first.columns.length + 1,
    `a film that goes on has its last windows worked out again, of more of the run, and no others (${again} of ${first.columns.length}, and one more window)`);

  // the last moment is replaced by another one of the same time: the world was changed there
  const replaced = { ...film.at(film.to - 1), positions: Float64Array.from([5, 0, 0]) };
  const changed = { from: 0, to: film.to, at: (number) => (number === film.to - 1 ? replaced : film.at(number)) };
  const fourth = spectrum.picture(changed);
  const reachesIt = (column) => !hadAllOfIt(column) || (column.from + column.to) / 2 + WINDOW_FS / 2 === 1536;
  const reachingAgain = first.columns.every((column, number) => !reachesIt(column) || column.strengths !== fourth.columns[number].strengths);
  const restKept = first.columns.every((column, number) => reachesIt(column) || column.strengths === fourth.columns[number].strengths);
  check(reachingAgain && restKept, 'when the last moment is replaced, the windows that reach it are worked out again, and no others');
}

// ---- a long run, whose film lets go of its oldest moments
{
  const film = filmOf([HYDROGEN], (time) => [swing(2000, time), 0, 0], evenTimes(3000, 0.5));
  const spectrum = createSpectrum();
  const whole = spectrum.picture(film).columns;
  // the film goes on and lets go of what is older, a little at a time, as a run does
  let allAsTheyWere = true;
  let compared = 0;
  for (let start = 100; start <= 1000; start += 100) {
    const left = { from: 2 * start, to: film.to, at: film.at };
    for (const column of spectrum.picture(left).columns) {
      const before = whole.find((other) => other.from === column.from);
      compared += 1;
      if (before.strengths !== column.strengths) allAsTheyWere = false;
    }
  }
  check(allAsTheyWere, `when the film lets go of its oldest moments, the windows at its new start are not worked out again of less: they stay as they were (${compared} compared)`);

  // a spectrum that is asked for only now has the windows at the start of less, and keeps them so
  const late = createSpectrum();
  const first = late.picture({ from: 1000, to: film.to, at: film.at }).columns;
  const afterMore = late.picture({ from: 1200, to: film.to, at: film.at }).columns;
  const keptTheirs = afterMore.every((column) => first.find((other) => other.from === column.from).strengths === column.strengths);
  check(keptTheirs && first[0].strengths !== whole.find((other) => other.from === first[0].from).strengths,
    'one asked for the first time of a film that has lost its start works its first windows out of what is left, once');
}

// ---- the length of a window
{
  // two hydrogens swing 60 cm⁻¹ apart
  const film = filmOf([HYDROGEN, HYDROGEN], (time) => [swing(3000, time), 0, 0, 0, swing(3060, time), 0], evenTimes(6000, 0.5));
  const spectrum = createSpectrum();
  // How many lines there are between 2800 and 3260 cm⁻¹ in the middle of the run: rows
  // stronger than both rows beside them and than a tenth of the strongest.
  function linesWith(windowFs) {
    const { columns, strongest, measures } = spectrum.picture(film, windowFs);
    const strengths = columns[columnAt(columns, 3000)].strengths;
    const lines = [];
    for (let row = Math.ceil(2800 / measures.rowStep); row * measures.rowStep <= 3260; row += 1) {
      const isAPeak = strengths[row] > strengths[row - 1] && strengths[row] >= strengths[row + 1] && strengths[row] > 0.1 * strongest;
      if (isAPeak) lines.push(Math.round(row * measures.rowStep));
    }
    return lines;
  }
  const withShort = linesWith(512);
  const withLong = linesWith(2048);
  check(withShort.length === 1, `two vibrations 60 cm⁻¹ apart are one line with a window of 512 fs (at ${withShort.join(', ')} cm⁻¹)`);
  check(withLong.length === 2 && Math.abs(withLong[0] - 3000) < 17 && Math.abs(withLong[1] - 3060) < 17,
    `and two with a window of 2048 fs (at ${withLong.join(' and ')} cm⁻¹)`);

  const told = WINDOWS_FS.map((windowFs) => {
    const { columns, measures } = spectrum.picture(film, windowFs);
    const fits = columns.every((column) => column.strengths.length === measures.rows && column.to - column.from === windowFs / 8);
    return { windowFs, rowStep: measures.rowStep, rows: measures.rows, shortestFs: measures.shortestFs, columns: columns.length, fits };
  });
  const halved = told.every((one, number) => number === 0 || Math.abs(one.rowStep - told[number - 1].rowStep / 2) < 1e-9);
  check(told.every((one) => one.fits && (one.rows - 1) * one.rowStep <= TOP && one.shortestFs === one.windowFs / 2) && halved,
    `a window can be ${WINDOWS_FS.join(', ')} fs long: twice as long, the rows are half as far apart (${told.map((one) => one.rowStep.toFixed(0)).join(', ')} cm⁻¹) and the windows twice as far (${told.map((one) => one.columns).join(', ')} of them in 6 ps)`);
  const again = spectrum.picture(film, 512);
  const first = spectrum.picture(film, 512);
  check(again.columns.every((column, number) => column.strengths === first.columns[number].strengths),
    'the windows of one length are kept while those of another are worked out');
  const short = filmOf([HYDROGEN], (time) => [swing(1000, time), 0, 0], evenTimes(1500, 0.5));
  check(spectrum.picture(short, 4096).columns.length === 0 && spectrum.picture(short, 2048).columns.length > 0,
    'the first picture takes half a window of the run: 1.5 ps are enough for a window of 2048 fs and not for one of 4096');
}

console.log(failed ? `\n${failed} checks FAILED` : '\nall checks passed');
process.exit(failed ? 1 : 0);
