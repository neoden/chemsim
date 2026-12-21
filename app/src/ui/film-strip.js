// The film strip under the top bar: how long the run is, the moment that is looked at, and
// what happened along the way. It is a slider: a press or a drag on it looks at the moment
// under the pointer, the arrow keys go a moment back and forth. It knows nothing of what a
// moment holds: the page tells it the times, and hears where the person wants to look.
import { timeText } from './format.js';

// At most this many marks of time are written under the strip, the zero not counted.
const MOST_TIME_MARKS = 4;
// A mark of time is left out where the time of the moment is written: this far to either
// side of the moment, as a share of the strip, and this far before it when it is at the
// end, where its text is longer and stands to the left of it.
const ROOM_FOR_THE_MOMENT = 0.06;
const ROOM_FOR_THE_MOMENT_AT_THE_END = 0.16;
// Events closer together than this on the strip, px, are shown as one mark with their count.
const EVENTS_MERGE_WITHIN = 14;
// The room a letter of a label takes, px: labels are not measured, they change with every frame.
const WIDTH_OF_A_LETTER = 6.4;
const GAP_BETWEEN_LABELS = 12;
// How many of the events of one mark its hint lists.
const MOST_LINES_IN_A_HINT = 4;

// The round time between two marks, fs: 1, 2 or 5 times a power of ten, the smallest that
// gives no more than MOST_TIME_MARKS marks on a run of this length.
function timeBetweenMarks(length) {
  const atLeast = length / MOST_TIME_MARKS;
  const powerOfTen = 10 ** Math.floor(Math.log10(atLeast));
  for (const multiple of [1, 2, 5]) {
    if (multiple * powerOfTen >= atLeast) return multiple * powerOfTen;
  }
  return 10 * powerOfTen;
}

function element(tag, className) {
  const made = document.createElement(tag);
  made.className = className;
  return made;
}

// Keeps a list of elements as long as it is needed: makes those that are missing, hides
// those that are too many. Answers the ones in use.
function elementsFor(count, kept, make) {
  while (kept.length < count) {
    kept.push(make());
  }
  kept.forEach((one, index) => {
    one.hidden = index >= count;
  });
  return kept.slice(0, count);
}

// box: the element of the strip. The person's wishes: seek(time) looks at the moment
// nearest to a time, fs; back() and forward() go one moment; toStart(), toNow().
//
// show({ from, to, time, isNow, events }): the film runs from `from` to `to`, fs; the
// moment that is looked at is at `time`, and isNow says that it is the last one, where the
// world stands. events: what happened, [{ time, text }], in the order of time.
// show(null): there is no run.
export function createFilmStrip(box, { seek, back, forward, toStart, toNow }) {
  const inside = element('div', 'film-inside');
  const played = element('span', 'film-played');
  const zero = element('span', 'film-mark first');
  const cursor = element('span', 'film-cursor');
  const cursorText = element('span', 'film-cursor-text');
  inside.append(element('span', 'film-track'), played, zero, cursor, cursorText);
  box.append(inside);
  box.tabIndex = 0;
  box.setAttribute('role', 'slider');

  const timeMarks = [];
  const eventMarks = [];
  const eventLabels = [];
  // What is shown now: null while there is no run.
  let shown = null;

  // Where a time stands on the strip, as a share of its length.
  function shareOf(time) {
    const length = shown.to - shown.from;
    if (length <= 0) return 0;
    return Math.max(0, Math.min(1, (time - shown.from) / length));
  }

  function showTimeMarks(cursorShare) {
    const length = shown.to - shown.from;
    const times = [];
    if (length > 0) {
      const between = timeBetweenMarks(length);
      const firstAfterStart = (Math.floor(shown.from / between) + 1) * between;
      for (let time = firstAfterStart; time < shown.to; time += between) {
        const share = shareOf(time);
        const before = shown.isNow ? ROOM_FOR_THE_MOMENT_AT_THE_END : ROOM_FOR_THE_MOMENT;
        const after = shown.isNow ? 0 : ROOM_FOR_THE_MOMENT;
        const underTheMoment = share > cursorShare - before && share < cursorShare + after;
        if (!underTheMoment) times.push(time);
      }
    }
    const marks = elementsFor(times.length, timeMarks, () => {
      const mark = element('span', 'film-mark');
      inside.append(mark);
      return mark;
    });
    marks.forEach((mark, index) => {
      const time = times[index];
      // Marks under one femtosecond apart need a decimal.
      const digits = Number.isInteger(time) ? 0 : 1;
      mark.textContent = `${time.toFixed(digits)} fs`;
      mark.style.left = `${100 * shareOf(time)}%`;
    });
  }

  // The events as marks: those that would stand closer than EVENTS_MERGE_WITHIN to the
  // first of a mark join it. Answers [{ time, share, events }].
  function mergedEvents(width) {
    const merged = [];
    for (const event of shown.events) {
      const share = shareOf(event.time);
      const last = merged[merged.length - 1];
      if (last && (share - last.share) * width < EVENTS_MERGE_WITHIN) {
        last.events.push(event);
      } else {
        merged.push({ time: event.time, share, events: [event] });
      }
    }
    return merged;
  }

  function hintOf(mark) {
    const lines = mark.events.slice(0, MOST_LINES_IN_A_HINT).map((event) => `${timeText(event.time)}: ${event.text}`);
    const more = mark.events.length - lines.length;
    if (more > 0) lines.push(`and ${more} more`);
    return lines.join('\n');
  }

  function labelOf(mark) {
    const first = mark.events[0].text;
    const more = mark.events.length - 1;
    return more > 0 ? `${first} · and ${more} more` : first;
  }

  function showEvents() {
    const width = inside.clientWidth;
    const merged = mergedEvents(width);
    const marks = elementsFor(merged.length, eventMarks, () => {
      const mark = element('button', 'film-event');
      mark.type = 'button';
      mark.addEventListener('click', () => seek(Number(mark.dataset.time)));
      inside.append(mark);
      return mark;
    });
    const labels = elementsFor(merged.length, eventLabels, () => {
      const label = element('span', 'film-event-label');
      inside.append(label);
      return label;
    });
    // A label is written where it does not run into the one before it.
    let roomFrom = 0;
    merged.forEach((group, index) => {
      const mark = marks[index];
      const several = group.events.length > 1;
      mark.dataset.time = String(group.time);
      mark.title = hintOf(group);
      mark.textContent = several ? String(group.events.length) : '';
      mark.classList.toggle('several', several);
      mark.style.left = `${100 * group.share}%`;

      const label = labels[index];
      const text = labelOf(group);
      const labelWidth = text.length * WIDTH_OF_A_LETTER;
      // Centred over its mark, and kept inside the strip.
      const left = Math.max(0, Math.min(width - labelWidth, group.share * width - labelWidth / 2));
      label.hidden = left < roomFrom;
      if (label.hidden) return;
      label.textContent = text;
      label.style.left = `${left}px`;
      roomFrom = left + labelWidth + GAP_BETWEEN_LABELS;
    });
  }

  function show(what) {
    shown = what;
    if (!shown) {
      played.style.width = '0';
      cursor.style.left = '0';
      cursorText.hidden = true;
      zero.hidden = false;
      zero.textContent = '0';
      elementsFor(0, timeMarks);
      elementsFor(0, eventMarks);
      elementsFor(0, eventLabels);
      box.setAttribute('aria-valuetext', 'not started');
      return;
    }
    const share = shareOf(shown.time);
    played.style.width = `${100 * share}%`;
    cursor.style.left = `${100 * share}%`;
    cursorText.hidden = false;
    cursorText.style.left = `${100 * share}%`;
    cursorText.textContent = shown.isNow ? `${timeText(shown.time)} · now` : timeText(shown.time);
    // The text stands to the right of the moment at the start of the strip, to the left of
    // it at the end, and under it in between.
    const atTheStart = share < 0.04;
    const atTheEnd = !atTheStart && (shown.isNow || share > 0.96);
    cursorText.classList.toggle('at-the-end', atTheEnd);
    cursorText.classList.toggle('in-between', !atTheStart && !atTheEnd);
    // The start of the film is written where the time of the moment does not stand.
    zero.hidden = atTheStart;
    zero.textContent = shown.from === 0 ? '0' : timeText(shown.from);
    showTimeMarks(share);
    showEvents();
    box.setAttribute('aria-valuemin', String(shown.from));
    box.setAttribute('aria-valuemax', String(shown.to));
    box.setAttribute('aria-valuenow', String(shown.time));
    box.setAttribute('aria-valuetext', cursorText.textContent);
  }

  // ---- the pointer: a press looks at the moment under it, and so does every move while
  // the button is held

  function timeUnder(event) {
    const rect = inside.getBoundingClientRect();
    const share = Math.max(0, Math.min(1, (event.clientX - rect.left) / rect.width));
    return shown.from + share * (shown.to - shown.from);
  }

  let held = false;
  box.addEventListener('pointerdown', (event) => {
    if (!shown || event.button !== 0) return;
    // A mark of an event looks at its own time, exactly.
    if (event.target.closest('.film-event')) return;
    held = true;
    // The drag goes on when the pointer leaves the strip. A pointer made by a check is not a
    // real one and cannot be taken hold of.
    try {
      box.setPointerCapture(event.pointerId);
    } catch {
      // nothing to do: the drag then ends at the edge of the strip
    }
    seek(timeUnder(event));
  });
  box.addEventListener('pointermove', (event) => {
    if (held) seek(timeUnder(event));
  });
  const letGo = () => { held = false; };
  box.addEventListener('pointerup', letGo);
  box.addEventListener('pointercancel', letGo);

  box.addEventListener('keydown', (event) => {
    if (!shown) return;
    const wishes = { ArrowLeft: back, ArrowRight: forward, Home: toStart, End: toNow };
    const wish = wishes[event.key];
    if (!wish) return;
    event.preventDefault();
    wish();
  });

  // The marks of the events are merged by their distance in px: a window of another width
  // merges them anew.
  new ResizeObserver(() => {
    if (shown) show(shown);
  }).observe(box);

  show(null);
  return { show };
}
