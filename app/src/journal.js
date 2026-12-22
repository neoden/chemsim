// The journal of the page: everything that happened in the world it shows, in the order of
// time. What was done to the world (by the person, by an agent, by the page itself), what
// the world did (a bond formed), and the notes pinned to moments of the film.
//
// It is the page's own list. What was done arrives from the run's worker as it was asked
// for (workers/worker.js, "what was done to the world"); the engine's journal has the same
// actions resolved, to run them again. The notes are the page's alone.
//
// An entry:
//   { id, kind: 'action', time (fs), step, by, text, actions, repeats }
//   { id, kind: 'event',  time, step, text }
//   { id, kind: 'note',   time, step, by, text, view }
// by: who did it, one of the names below. actions: the actions of the row, as they were
// asked for; several when they repeat one another (see add). view: what a note remembers
// of the screen; the journal does not look into it.

// Who did a thing, as the page tells them apart.
export const PERSON = 'person';
export const AGENT = 'agent';
export const PAGE = 'page';
export const SOMEONE_ELSE = 'other';

// The author of an action by the name the engine's journal has for it (the names are the
// worker's: workers/worker.js). A journal that is replayed may have other names.
export function authorOf(nameInTheJournal) {
  const authors = { user: PERSON, ai: AGENT, auto: PAGE };
  return authors[nameInTheJournal] ?? SOMEONE_ELSE;
}

// The actions a count is of: what the page did by itself is left out of it, unless nothing
// else was done.
export function actionsToCount(actions) {
  const ofOthers = actions.filter((action) => action.by !== PAGE);
  return ofOthers.length ? ofOthers : actions;
}

// How many actions, and whose: "8 agent actions", "4 actions by you", "5 actions".
export function actionsCounted(all) {
  const actions = actionsToCount(all);
  const count = actions.length;
  const word = count === 1 ? 'action' : 'actions';
  const allBy = (author) => actions.every((action) => action.by === author);
  if (allBy(AGENT)) return `${count} agent ${word}`;
  if (allBy(PERSON)) return `${count} ${word} by you`;
  if (allBy(PAGE)) return `${count} page ${word}`;
  return `${count} ${word}`;
}

// A note as a few words: its beginning, in quotation marks.
const LETTERS_OF_A_NOTE = 36;
export function noteInShort(text) {
  const oneLine = text.replace(/\s+/g, ' ').trim();
  const cut = oneLine.length > LETTERS_OF_A_NOTE ? `${oneLine.slice(0, LETTERS_OF_A_NOTE).trimEnd()}…` : oneLine;
  return `“${cut}”`;
}

// Several entries in a few words, for one mark of the film strip. What the world did comes
// first, by its own words; what was done to it is counted, with its author if it has one;
// the notes are counted.
export function severalSaid(entries) {
  if (entries.length === 1) {
    const only = entries[0];
    return only.kind === 'note' ? noteInShort(only.text) : only.text;
  }
  const events = entries.filter((entry) => entry.kind === 'event');
  const actions = entries.filter((entry) => entry.kind === 'action');
  const notes = entries.filter((entry) => entry.kind === 'note');
  const parts = [];
  if (events.length) {
    parts.push(events[0].text);
    if (events.length > 1) parts.push(`and ${events.length - 1} more`);
  }
  if (actions.length) parts.push(actionsCounted(actions));
  if (notes.length) parts.push(notes.length === 1 ? '1 note' : `${notes.length} notes`);
  return parts.join(' · ');
}

export function createJournal() {
  let entries = [];
  let lastId = 0;
  // Counts every change; and the changes that are more than a new entry at the end or new
  // words of an entry: an entry put in the middle, one taken away, everything cleared.
  let changes = 0;
  let rearranged = 0;

  function clear() {
    entries = [];
    changes += 1;
    rearranged += 1;
  }

  // The world is back at time zero as it was set up: what is listed of time zero holds,
  // everything after it did not happen.
  function backToZero() {
    entries = entries.filter((entry) => entry.step === 0);
    changes += 1;
    rearranged += 1;
  }

  // Puts an entry after everything that happened up to its time.
  function put(entry) {
    let place = entries.length;
    while (place > 0 && entries[place - 1].time > entry.time) {
      place -= 1;
    }
    if (place < entries.length) rearranged += 1;
    entries.splice(place, 0, entry);
    changes += 1;
    return entry;
  }

  // Something done to the world. repeats: what the action repeats (null: nothing); an
  // action that repeats one its author has done at the same boundary joins its row.
  // say(actions): the words of a row of these actions.
  function addAction({ time, step, by, action, repeats }, say) {
    if (repeats !== null) {
      const same = entries.find((entry) => (
        entry.kind === 'action' && entry.step === step && entry.by === by && entry.repeats === repeats
      ));
      if (same) {
        same.actions.push(action);
        same.text = say(same.actions);
        changes += 1;
        return same;
      }
    }
    const actions = [action];
    lastId += 1;
    return put({ id: lastId, kind: 'action', time, step, by, repeats, actions, text: say(actions) });
  }

  // The rows of what was done at a step are said again: the page calls the atoms they name
  // by other names than when they were listed. say(actions): the words of a row.
  function sayAgain(step, say) {
    for (const entry of entries) {
      if (entry.kind !== 'action' || entry.step !== step) continue;
      entry.text = say(entry.actions);
    }
    changes += 1;
  }

  function addEvent({ time, step, text }) {
    lastId += 1;
    return put({ id: lastId, kind: 'event', time, step, text });
  }

  function addNote({ time, step, by, text, view }) {
    lastId += 1;
    return put({ id: lastId, kind: 'note', time, step, by, text, view });
  }

  function removeNote(id) {
    const place = entries.findIndex((entry) => entry.kind === 'note' && entry.id === id);
    if (place < 0) return;
    entries.splice(place, 1);
    changes += 1;
    rearranged += 1;
  }

  return {
    clear,
    backToZero,
    addAction,
    sayAgain,
    addEvent,
    addNote,
    removeNote,
    // Everything, the earliest first. The list is the journal's own: not to be changed.
    entries: () => entries,
    note: (id) => entries.find((entry) => entry.kind === 'note' && entry.id === id) ?? null,
    changes: () => changes,
    rearranged: () => rearranged,
  };
}
