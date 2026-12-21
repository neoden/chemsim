// The film strip under the top bar: how long the run is, and where on it the world stands.
// For now the page keeps no frames, so the moment that is looked at is always the last
// one: the strip is filled to its end and the mark of the moment stands there.
import { timeText } from './format.js';

// At most this many marks of time are written under the strip, the zero not counted.
const MOST_MARKS = 4;
// A mark this close to the end of the strip (as a share of its length) is left out: the
// time of the moment is written there.
const ROOM_FOR_THE_MOMENT = 0.14;

// The round time between two marks, fs: 1, 2 or 5 times a power of ten, the smallest that
// gives no more than MOST_MARKS marks on a run of this length.
function timeBetweenMarks(length) {
  const atLeast = length / MOST_MARKS;
  const powerOfTen = 10 ** Math.floor(Math.log10(atLeast));
  for (const multiple of [1, 2, 5]) {
    if (multiple * powerOfTen >= atLeast) return multiple * powerOfTen;
  }
  return 10 * powerOfTen;
}

function element(className) {
  const span = document.createElement('span');
  span.className = className;
  return span;
}

// box: the element of the strip. show(time): the world stands at this time, fs, of a run
// that long; null when there is no run.
export function createFilm(box) {
  const inside = element('film-inside');
  const played = element('film-played');
  const zero = element('film-mark first');
  const cursor = element('film-cursor');
  const cursorText = element('film-cursor-text');
  zero.textContent = '0';
  inside.append(element('film-track'), played, zero, cursor, cursorText);
  box.append(inside);
  // The marks of time after the zero, as many as the last run shown needed.
  const marks = [];

  function showMarks(length) {
    const times = [];
    if (length > 0) {
      const between = timeBetweenMarks(length);
      for (let time = between; time < length * (1 - ROOM_FOR_THE_MOMENT); time += between) {
        times.push(time);
      }
    }
    while (marks.length < times.length) {
      const mark = element('film-mark');
      marks.push(mark);
      inside.append(mark);
    }
    for (let index = 0; index < marks.length; index += 1) {
      const mark = marks[index];
      mark.hidden = index >= times.length;
      if (mark.hidden) continue;
      const time = times[index];
      // Marks under one femtosecond apart need a decimal.
      const digits = Number.isInteger(time) ? 0 : 1;
      mark.textContent = `${time.toFixed(digits)} fs`;
      mark.style.left = `${100 * time / length}%`;
    }
  }

  function show(time) {
    const length = time ?? 0;
    const hasGone = length > 0;
    played.style.width = hasGone ? '100%' : '0';
    cursor.style.left = hasGone ? '100%' : '0';
    cursorText.style.left = hasGone ? '100%' : '0';
    cursorText.classList.toggle('at-the-end', hasGone);
    cursorText.hidden = time === null;
    cursorText.textContent = time === null ? '' : `${timeText(time)} · now`;
    // The zero would stand under the time of the moment while that is at the start.
    zero.hidden = time !== null && !hasGone;
    showMarks(length);
  }

  show(null);
  return { show };
}
