// The film (app/src/film.js): the moments of a run in their order, and how much of a long
// run is kept.
//   node tests/film.test.mjs
import { createFilm, FILM_KEEPS } from '../app/src/film.js';

let failed = 0;
function check(holds, what, why = '') {
  console.log(`${holds ? '  ok ' : 'FAIL '} ${what}`);
  if (!holds) {
    failed += 1;
    if (why) console.log(`      ${why}`);
  }
}

// A moment of the run at a step of half a femtosecond.
const HEAD = { ids: ['O1', 'H1', 'H2'] };
const momentAt = (step, more = {}) => ({ step, time: step / 2, epot: 0, etot: 0, ...more });
const bondAt = (time) => ({ type: 'bond-formed', atoms: ['O1', 'H1'], at: { step: 2 * time, time: { unit: 'fs', amount: time } } });

check(FILM_KEEPS === 10000, 'the film keeps the last ten picoseconds of a run');

// ---- a run shorter than the film keeps
{
  const film = createFilm();
  const gone = film.add([momentAt(0, { head: HEAD }), momentAt(1), momentAt(2)]);
  check(gone === 0 && film.count() === 3 && film.moment(0).time === 0 && film.last().time === 1, 'the moments of a short run are all there');
  check(film.moment(2).head === HEAD, 'a moment that came without a head has the head of the one before');
  film.add([momentAt(2, { epot: -1 })]);
  check(film.count() === 3 && film.last().epot === -1, 'a moment with the step of the last takes its place: the world was changed while time stood');
  check(film.nearest(0.6) === 1 && film.nearest(5) === 2 && film.nearest(-1) === 0, 'the moment nearest to a time is found');
}

// ---- a run longer than the film keeps
{
  const film = createFilm({ keeps: 100 });
  film.add([momentAt(0, { head: HEAD })]);
  film.addEvents([bondAt(10), bondAt(60)]);
  // 150 fs, a moment every 5 fs
  let goneInAll = 0;
  for (let step = 10; step <= 300; step += 10) {
    goneInAll += film.add([momentAt(step)]);
  }
  check(film.last().time === 150 && film.moment(0).time === 50, `of 150 fs the film keeps the last 100: from ${film.moment(0).time} fs`);
  check(goneInAll === 10 && film.count() === 21, 'add says how many moments left the film at its start', `${goneInAll} gone, ${film.count()} kept`);
  check(film.moment(0).head === HEAD, 'the moments that stay keep their head');
  check(film.events().length === 1 && film.events()[0].at.time.amount === 60, 'the events of the stretch that went have gone with it');
  check(film.nearest(0) === 0, 'a time before the film is nearest to its first moment');
  // one moment far ahead: everything before it goes but itself
  const gone = film.add([momentAt(2000)]);
  check(gone === 21 && film.count() === 1 && film.last().time === 1000, 'the last moment always stays');
  film.clear();
  check(film.count() === 0 && film.events().length === 0 && film.last() === null, 'another world has an empty film');
}

console.log(failed ? `\n${failed} checks FAILED` : '\nall checks passed');
process.exit(failed ? 1 : 0);
