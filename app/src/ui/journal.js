// The "Journal" tab of the left panel: everything that happened in the world, the earliest
// first. What happened at one moment stands under one heading with its time; the time is
// written in the headings alone. A moment at which much was done folds into its heading.
// The moment that is looked at has a row of its own, and the list follows it. A press on
// a row looks at its moment.
//
// It is given the entries of the page's journal (journal.js) and knows nothing of what
// they tell of: an entry is its time, its kind, its author and its words.
import { timeText } from './format.js';
import { actionsCounted, actionsToCount, severalSaid, PERSON, AGENT, PAGE } from '../journal.js';

// Two times closer than this, fs, are one moment.
const SAME_MOMENT_WITHIN = 1e-6;

const WHOSE = {
  [PERSON]: 'Done by you',
  [AGENT]: 'Done by the agent',
  [PAGE]: 'Done by the page itself',
};

function element(tag, className, text) {
  const made = document.createElement(tag);
  if (className) made.className = className;
  if (text !== undefined) made.textContent = text;
  return made;
}

// What a row says when the pointer rests on it.
function hintOf(entry) {
  if (entry.kind === 'event') return 'Happened in the world. Click to look at this moment.';
  if (entry.kind === 'note') {
    const whose = entry.by === AGENT ? 'A note of the agent' : 'Your note';
    return `${whose}. Click to see what it was written about.`;
  }
  return `${WHOSE[entry.by] ?? `Done by “${entry.by}”`}. Click to look at this moment.`;
}

// The class of a row: by its kind and its author.
function lookOf(entry) {
  if (entry.kind === 'event') return 'journal-row of-world';
  const kind = entry.kind === 'note' ? ' note' : '';
  return `journal-row by-${entry.by}${kind}`;
}

// box: the element of the tab. The person's wishes: seek(time) looks at the moment of a
// time, fs; openNote(id) shows what a note was written about; removeNote(id).
//
// show(what, whyNot), what being null while there is no journal to show (whyNot: what the
// tab says then; not given: that there is no world), or:
//   entries     the entries of the journal, the earliest first
//   changes     a number that is another one whenever the entries have changed in any way
//   rearranged  a number that is another one whenever they have changed otherwise than by
//               new entries at the end or new words of the entries of the last moment
//   lookedAt    { time (fs), isNow }: the moment that is looked at
//   start       the time the world started at, fs
//   filmFrom    the time the film begins at now, fs: of a long run the film keeps the last
//               stretch, and what happened before it can be read here but not looked at
//   hasGone     time has gone in the world
// reveal(time): unfolds the moment of this time and brings it into sight.
export function createJournalList(box, { seek, openNote, removeNote }) {
  const NO_WORLD = 'No world to tell of.';
  const empty = element('p', 'note', NO_WORLD);
  const list = element('div', 'journal');
  const lookedAtRow = element('div', 'journal-looked-at');
  box.textContent = '';
  box.append(empty, list);

  // What is in the list now.
  //   groups       the moments: [{ step, time, entries, heading, folded }]
  //   rowOf        entry id -> { row, words, text } of the rows that are drawn
  //   count        how many of the entries are in the groups
  let groups = [];
  let rowOf = new Map();
  let count = 0;
  let shown = null;
  let changesShown = -1;
  let rearrangedShown = -1;
  let foldsShown = '';
  let lookedAtAfter = -2;
  let lookedAtText = '';
  // The moments the person has folded or unfolded by hand: step -> folded.
  const foldedByHand = new Map();
  // How many of the first groups are marked as having left the film.
  let markedAsLeft = 0;
  const LEFT_THE_FILM = 'This moment has left the film, which keeps the last stretch of a long run: it cannot be looked at any more.';

  // Marks the moments that have left the film: they are read, not looked at.
  function markWhatLeftTheFilm() {
    while (markedAsLeft < groups.length && groups[markedAsLeft].time < shown.filmFrom - SAME_MOMENT_WITHIN) {
      const group = groups[markedAsLeft];
      group.heading.button.classList.add('left-the-film');
      if (group.entries.length === 1) group.heading.button.title = LEFT_THE_FILM;
      for (const entry of group.entries) {
        const drawn = rowOf.get(entry.id);
        if (!drawn) continue;
        drawn.row.classList.add('left-the-film');
        drawn.row.querySelector('.journal-main').title = LEFT_THE_FILM;
      }
      markedAsLeft += 1;
    }
  }

  function isFolded(group) {
    const byHand = foldedByHand.get(group.step);
    if (byHand !== undefined) return byHand;
    // What was set up before time first went folds away once it goes.
    const isTheSetup = group.time <= shown.start + SAME_MOMENT_WITHIN;
    return isTheSetup && shown.hasGone && group.entries.length > 1;
  }

  // Everything that decides which moments are folded, as text, to tell a change by.
  function foldsNow() {
    const byHand = [...foldedByHand].map(([step, folded]) => `${step}:${folded}`).join(',');
    return `${shown.hasGone}|${shown.start}|${byHand}`;
  }

  function headingText(group) {
    const time = timeText(group.time);
    if (group.folded) return `${time} · ${severalSaid(group.entries)}`;
    const actions = group.entries.filter((entry) => entry.kind === 'action');
    return actionsToCount(actions).length > 1 ? `${time} · ${actionsCounted(actions)}` : time;
  }

  function showHeading(group) {
    const heading = group.heading;
    const canFold = group.entries.length > 1;
    heading.words.textContent = headingText(group);
    heading.fold.textContent = canFold ? (group.folded ? '▸' : '▾') : '';
    if (canFold) {
      heading.button.setAttribute('aria-expanded', String(!group.folded));
      heading.button.title = group.folded ? 'Show what happened at this moment' : 'Fold this moment';
    } else {
      heading.button.removeAttribute('aria-expanded');
      heading.button.title = 'Click to look at this moment';
    }
  }

  function makeHeading(group) {
    const button = element('button', 'journal-heading');
    button.type = 'button';
    const words = element('span', 'journal-words');
    const fold = element('span', 'journal-fold');
    fold.setAttribute('aria-hidden', 'true');
    button.append(words, fold);
    button.addEventListener('click', () => {
      if (group.entries.length > 1) {
        foldedByHand.set(group.step, !group.folded);
        show(shown);
      } else {
        seek(group.time);
      }
    });
    group.heading = { button, words, fold };
    showHeading(group);
    return button;
  }

  function makeRow(entry) {
    const row = element('div', lookOf(entry));
    const main = element('button', 'journal-main');
    main.type = 'button';
    main.title = hintOf(entry);
    const mark = element('i', 'journal-mark');
    mark.setAttribute('aria-hidden', 'true');
    const isNote = entry.kind === 'note';
    const words = element('span', 'journal-words', isNote ? `“${entry.text}”` : entry.text);
    main.append(mark, words);
    main.addEventListener('click', () => {
      if (isNote) openNote(entry.id);
      else seek(entry.time);
    });
    row.append(main);
    if (isNote) {
      const remove = element('button', 'journal-remove', '×');
      remove.type = 'button';
      remove.title = 'Remove this note';
      remove.setAttribute('aria-label', 'Remove this note');
      remove.addEventListener('click', () => removeNote(entry.id));
      row.append(remove);
    }
    rowOf.set(entry.id, { row, words, text: entry.text });
    return row;
  }

  // Takes the entries from `from` on into the groups and draws them at the end of the list.
  function append(from) {
    const entries = shown.entries;
    for (let number = from; number < entries.length; number += 1) {
      const entry = entries[number];
      let group = groups[groups.length - 1];
      const isOfTheLast = group && Math.abs(group.time - entry.time) <= SAME_MOMENT_WITHIN;
      if (isOfTheLast) {
        group.entries.push(entry);
        if (!group.folded) {
          // After the last row of its group, which is the last of the list, unless the row
          // of the moment looked at stands behind it.
          const row = makeRow(entry);
          if (list.lastChild === lookedAtRow) list.insertBefore(row, lookedAtRow);
          else list.append(row);
        }
        showHeading(group);
      } else {
        group = { step: entry.step, time: entry.time, entries: [entry], heading: null, folded: false };
        group.folded = isFolded(group);
        groups.push(group);
        list.append(makeHeading(group));
        if (!group.folded) list.append(makeRow(entry));
      }
    }
    count = entries.length;
  }

  function drawAll() {
    list.textContent = '';
    groups = [];
    rowOf = new Map();
    // The groups first, so that a moment knows how much happened at it before it is drawn.
    for (const entry of shown.entries) {
      const last = groups[groups.length - 1];
      if (last && Math.abs(last.time - entry.time) <= SAME_MOMENT_WITHIN) {
        last.entries.push(entry);
      } else {
        groups.push({ step: entry.step, time: entry.time, entries: [entry], heading: null, folded: false });
      }
    }
    for (const group of groups) {
      group.folded = isFolded(group);
      list.append(makeHeading(group));
      if (group.folded) continue;
      for (const entry of group.entries) {
        list.append(makeRow(entry));
      }
    }
    count = shown.entries.length;
    lookedAtAfter = -2;
    markedAsLeft = 0;
  }

  // The entries of the last moment may have new words: an action that repeats one before
  // it has joined its row.
  function refreshLastMoment() {
    const group = groups[groups.length - 1];
    if (!group) return;
    for (const entry of group.entries) {
      const drawn = rowOf.get(entry.id);
      if (!drawn || drawn.text === entry.text) continue;
      drawn.text = entry.text;
      drawn.words.textContent = entry.text;
    }
  }

  // The row of the moment that is looked at stands after everything that happened up to it.
  function placeLookedAt() {
    const lookedAt = shown.lookedAt;
    let after = -1;
    groups.forEach((group, number) => {
      if (group.time <= lookedAt.time + SAME_MOMENT_WITHIN) after = number;
    });
    let text = `${timeText(lookedAt.time)} · you are looking here`;
    if (lookedAt.isNow) {
      text = shown.hasGone ? `${timeText(lookedAt.time)} · now` : `${timeText(lookedAt.time)} · now · not started`;
    }
    if (text !== lookedAtText) {
      lookedAtText = text;
      lookedAtRow.textContent = text;
    }
    const isInPlace = lookedAtRow.parentNode === list && after === lookedAtAfter;
    if (isInPlace) return;
    lookedAtAfter = after;
    const next = groups[after + 1];
    if (next) list.insertBefore(lookedAtRow, next.heading.button);
    else list.append(lookedAtRow);
    // The list follows the moment, unless the person is reading it.
    if (!box.matches(':hover')) lookedAtRow.scrollIntoView({ block: 'nearest' });
  }

  function show(what, whyNot = NO_WORLD) {
    shown = what;
    empty.hidden = Boolean(what);
    list.hidden = !what;
    if (!what) {
      if (empty.textContent !== whyNot) empty.textContent = whyNot;
      changesShown = -1;
      return;
    }
    const folds = foldsNow();
    const isRearranged = what.rearranged !== rearrangedShown || folds !== foldsShown || what.entries.length < count;
    if (isRearranged) {
      drawAll();
    } else if (what.changes !== changesShown) {
      refreshLastMoment();
      append(count);
    }
    changesShown = what.changes;
    rearrangedShown = what.rearranged;
    foldsShown = folds;
    markWhatLeftTheFilm();
    placeLookedAt();
  }

  function reveal(time) {
    if (!shown) return;
    const group = groups.find((one) => Math.abs(one.time - time) <= SAME_MOMENT_WITHIN);
    if (!group) return;
    if (group.folded) {
      foldedByHand.set(group.step, false);
      show(shown);
    }
    const drawn = groups.find((one) => one.step === group.step);
    drawn.heading.button.scrollIntoView({ block: 'start' });
  }

  // Another world: what was folded by hand was of the world before.
  function forget() {
    foldedByHand.clear();
  }

  show(null);
  return { show, reveal, forget };
}
