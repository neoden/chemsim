// The saved experiments: worlds the person, or an agent, has kept with everything that was
// done in them. They live in the browser's storage, and go out of the page and come into it
// as files.
//
// A saved experiment is a scenario of the engine, as its `journal` writes one: the world it
// began with and every action since, at its time, by its author. The engine runs it again
// without the page (`chemsim run file.json`). What is the page's own goes in `meta.page`,
// which the engine carries and does not read:
//   { name, by, saved, notes, names }
// name: what the person called it. by: who saved it, as the journal of the page tells
// authors apart ('person', 'agent'). saved: when, as an ISO date. notes: the notes pinned to
// moments of the run, as the journal of the page has them ({ time, step, by, text, view }).
// names: what the pieces of the world are called, as names.js writes them.
//
// The file of a saved experiment is that scenario as JSON and nothing else.
//
// No DOM beside the browser's storage: what reads and writes files works in Node as well.
import { inFemtoseconds } from './quantities.js';

const STORE = 'chemsim.experiments';

// The format of the scenarios the engine reads (FORMAT in engine/core/src/scenario.rs).
export const SCENARIO_FORMAT = 'chemsim-scenario/1';

// The event a journal of the engine ends with (END_OF_THE_JOURNAL in
// engine/core/src/session.rs).
const END_OF_THE_JOURNAL = 'the end of the journal';

// Who the engine's journal says the page itself acted as (workers/worker.js).
const BY_THE_PAGE = 'auto';

function isScenario(scenario) {
  return Boolean(scenario) && typeof scenario === 'object' && scenario.format === SCENARIO_FORMAT;
}

function isKept(entry) {
  return Boolean(entry) && typeof entry.id === 'string' && isScenario(entry.scenario);
}

// What is kept: [{ id, scenario }], in the order it was saved. Anything in the storage that
// is not a saved experiment is left out.
export function savedExperiments() {
  try {
    const kept = JSON.parse(localStorage.getItem(STORE)) ?? [];
    return kept.filter(isKept);
  } catch {
    return [];
  }
}

// Writes the list. Answers false when the browser did not let it be stored.
function store(experiments) {
  try {
    localStorage.setItem(STORE, JSON.stringify(experiments));
    return true;
  } catch {
    return false;
  }
}

// Keeps an experiment, in the place of the one with its id if there is one. Answers
// whether the browser stored it.
export function keepExperiment(entry) {
  const all = savedExperiments();
  const place = all.findIndex((one) => one.id === entry.id);
  if (place >= 0) all[place] = entry;
  else all.push(entry);
  return store(all);
}

export function removeExperiment(id) {
  return store(savedExperiments().filter((one) => one.id !== id));
}

// An id no kept experiment has.
export function newExperimentId() {
  const taken = new Set(savedExperiments().map((one) => one.id));
  let number = taken.size + 1;
  while (taken.has(`saved-${number}`)) {
    number += 1;
  }
  return `saved-${number}`;
}

// What the page wrote into a scenario about it, or {} for a scenario that is not the page's.
export function pagePartOf(scenario) {
  const part = scenario.meta?.page;
  return part && typeof part === 'object' ? part : {};
}

// A scenario with the page's part put in. The scenario given is not changed.
export function withPagePart(scenario, part) {
  return { ...scenario, meta: { ...(scenario.meta ?? {}), page: part } };
}

// What a list says of a saved experiment:
//   name      what it is called
//   by        who saved it, or null if the scenario does not say
//   saved     when, as an ISO date, or null
//   actions   how many things were done in it after its world was begun, less what the page
//             did by itself
//   later     how many of them after time zero
//   notes     how many notes it has
//   lengthFs  how long the run it tells of is, fs, or null if it does not say
export function aboutExperiment(scenario) {
  const part = pagePartOf(scenario);
  const replay = Array.isArray(scenario.replay) ? scenario.replay : [];
  const done = replay.filter((entry) => entry.by !== BY_THE_PAGE);
  const later = done.filter((entry) => inFemtoseconds(entry.at) > 0);
  const events = Array.isArray(scenario.events) ? scenario.events : [];
  const end = events.find((event) => event.name === END_OF_THE_JOURNAL);
  return {
    name: typeof part.name === 'string' && part.name.trim() ? part.name.trim() : 'Unnamed experiment',
    by: typeof part.by === 'string' ? part.by : null,
    saved: typeof part.saved === 'string' ? part.saved : null,
    actions: done.length,
    later: later.length,
    notes: Array.isArray(part.notes) ? part.notes.length : 0,
    lengthFs: end ? inFemtoseconds(end.when.elapsed) : null,
  };
}

// The name of the file a saved experiment goes out as: its name in plain letters.
export function fileNameOf(name) {
  const plain = name
    .toLowerCase()
    .normalize('NFKD')
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '');
  return `${plain || 'experiment'}.json`;
}

// A saved experiment as the text of its file.
export function fileTextOf(scenario) {
  return `${JSON.stringify(scenario, null, 1)}\n`;
}

// The scenario a file holds. Throws an Error with words for the person if the text is no
// scenario of the engine. nameOfFile: taken as the name of an experiment that has none.
export function scenarioOfFile(text, nameOfFile = '') {
  let scenario = null;
  try {
    scenario = JSON.parse(text);
  } catch {
    throw new Error('The file is not JSON.');
  }
  if (!isScenario(scenario)) {
    throw new Error(`The file is not a scenario of the engine: its "format" is not "${SCENARIO_FORMAT}".`);
  }
  const part = pagePartOf(scenario);
  const hasName = typeof part.name === 'string' && part.name.trim() !== '';
  if (hasName) return scenario;
  const nameFromFile = nameOfFile.replace(/\.json$/i, '').trim();
  return withPagePart(scenario, { ...part, name: nameFromFile || 'Unnamed experiment' });
}
