// The page's API for agents, and what the person sees of them.
//
// An agent that can run JavaScript in this page (Claude in Chrome, chrome-devtools-mcp,
// Playwright, ...) works with the world through window.chemsim. It has three parts:
//
// 1. The methods of the engine, as its MCP server has them: the same names, the same
//    arguments, the same replies (engine/core/API.md). An agent in the page and an agent
//    over MCP write the same thing. `help` leads both in, and `describe` is the reference
//    for both; the page adds to each what only it has (agent-help.js).
// 2. Relaxation and building of molecules: not the engine's. The agent gets a molecule at
//    its minimum and writes `add` itself.
// 3. The page's own: the pace of what is shown, the person's approval, the camera, what
//    is selected, notes.
//
// The world is the run of the page: it is there from the moment a scene is computed, and a
// molecule at rest is that world standing at time zero (run.js). What an agent does is
// journalled as 'ai', and the page shows it where it shows what a person does: in the
// journal, on the film strip, in the notes. The agent has no panel and no feed of its own:
// what it says, it says where the person talks to it.
import { composition, idsOf } from './scene.js';
import { fromSMILES } from './smiles.js';
import { findCompound } from './pubchem.js';
import { BOHR_ANGSTROM, NUMBERS } from '../engine/src/units.js';
import { inBohr, inFemtoseconds } from './quantities.js';
import { createAgentCamera } from './agent-camera.js';
import { PAGE_INTRODUCTION, PAGE_TOPICS, PAGE_NAMES, PAGE_DESCRIPTIONS, describedByThePage } from './agent-help.js';
import { actionSaid, querySaid, runSaid, startSaid, lookSaid } from './agent-words.js';
import { timeText } from './ui/format.js';

// The methods of the engine an agent may call, and those of them that change the world and
// so wait for the person's yes when they want to be asked first.
const ENGINE_METHODS = [
  'start', 'query', 'act', 'run', 'resume', 'retry', 'watch', 'stop_watching',
  'journal', 'save_world', 'frame', 'describe', 'help',
];
const CHANGES_THE_WORLD = new Set(['start', 'act', 'run']);

// How long a request waits for a run inside an operation, in seconds; the operation around
// it answers the agent in time.
const LONG = 600;
// What `wait_s` is when the agent does not say.
const DEFAULT_WAIT = 25;

// What the paces mean: how long a movement is shown, how long the pause after an action
// and after something found, and the most a run may go at, in fs per second.
const PACES = {
  slow: { glide_ms: 1500, hold_ms: 1200, found_ms: 3000, speed: 5 },
  normal: { glide_ms: 700, hold_ms: 600, found_ms: 1500, speed: 20 },
  fast: null,
};

// A refusal the page gives itself, in the shape of the engine's.
const refusal = (error, consequence) => ({ error, consequence });
const isRefusal = (reply) => typeof reply?.error === 'string';

// page: what the agent works through. ready (the first scene is computed), state (the world
// as the page has it), view (the page's view, view.js), engine (the client of the workers),
// canvas, edit (the editor), mdStart, mdCommand, refreshMd (the run and its controls),
// redraw() (the picture has to be drawn again), library() (the molecules the page has),
// pretty(formula) (a composition as people write it), lookingBack() (the person looks at a
// past moment of the film); setView(patch) and onView(fields, fn) (view.js);
// lookedAt() (the moment that is looked at: { time, isNow }), levelDrawn() (the place of
// the level drawn in the scene, or -1), nameOf(what) (what the page calls atoms an agent
// names), addNote(text, time) (pins a note of the agent to the moment of a time, fs, or to
// now when time is null; answers { id, time }).
// Returns api (window.chemsim), and what the page tells the agent or asks of it: wake(frame)
// after every frame of the run (null when the run ends), releaseCamera(now), personTook()
// when the person turns or zooms, cameraTick(time) every animation frame (true if the camera
// moved), atomsRenumbered() when the atoms of the scene are numbered anew.
export function createAgent(page) {
  const { state, engine, edit, ready, mdStart, mdCommand, refreshMd, redraw, pretty } = page;
  const $ = (id) => document.getElementById(id);

  // ---- waiting for frames of the run
  // Each waiter is asked about every frame (null when the run ends) and answers true when it
  // has seen what it waited for.
  const waiters = new Set();

  function wake(frame) {
    for (const waiter of [...waiters]) {
      if (waiter(frame)) waiters.delete(waiter);
    }
    // Time may have gone: what was allowed while it stood is over.
    showAllowed();
  }

  // Waits for a frame of the session that answers the clock command `seq` or a later one
  // and that `isIt` accepts. Resolves with { frame }, with { gone: true } when the run was
  // reset meanwhile, or with { timeout: true }.
  function frameThat(session, seq, isIt, milliseconds) {
    return new Promise((resolve) => {
      const timer = setTimeout(() => {
        waiters.delete(waiter);
        resolve({ timeout: true });
      }, milliseconds);
      const waiter = (frame) => {
        let outcome = null;
        if (!frame) {
          outcome = { gone: true };
        } else if (frame.session === session) {
          const answersIt = frame.seq === undefined || frame.seq >= seq;
          if (frame.error || (answersIt && isIt(frame))) outcome = { frame };
        }
        if (!outcome) return false;
        clearTimeout(timer);
        resolve(outcome);
        return true;
      };
      waiters.add(waiter);
    });
  }

  // ---- the run an agent works with: the page's, started (paused) if there is none
  async function agentRun() {
    await ready;
    if (edit.active) return refusal('the molecule editor is open; the person has to finish editing first', 'not_now');
    // (a world with nothing in it has nothing computed, and is a world all the same)
    if (!state.result && !page.worldIsEmpty()) return refusal('the scene has not been computed (see the status line of the page)', 'not_now');
    if (!state.md) {
      mdStart();
      refreshMd();
    }
    return { session: state.md.session };
  }

  // A method of the engine on the world of the page. Resolves with { reply, page? }.
  async function onTheWorld(method, methodArguments, glideMs = 0) {
    const run = await agentRun();
    if (run.error) return { reply: run };
    return engine.call(run.session, method, methodArguments, { glideMs });
  }

  // ---- what the person sees of an agent, and what they allow it
  // A caption over the scene while it acts, a pace, and approval.
  let agentPace = 'normal';
  let askFirst = false;
  let captionNumber = 0;
  const pace = () => PACES[agentPace];

  // The controls are in the panel under the "Agent" button of the top bar. The button
  // carries the pace in a word, and its dot fills once an agent has done something on this
  // page.
  function showPace() {
    for (const button of $('agent-pace').children) {
      button.setAttribute('aria-pressed', String(button.dataset.v === agentPace));
    }
    $('agent-pace-word').textContent = agentPace;
    $('agent-ask-first').checked = askFirst;
  }

  function agentSeen() {
    $('agent-open').classList.add('seen');
    showPace();
  }
  for (const button of $('agent-pace').children) {
    button.addEventListener('click', () => {
      agentPace = button.dataset.v;
      showPace();
    });
  }
  $('agent-ask-first').addEventListener('change', (event) => { askFirst = event.target.checked; });
  showPace();

  // The caption says what the agent is doing; it goes away `ms` after the last one.
  function caption(text, ms = 2500) {
    const element = $('agent-caption');
    const number = ++captionNumber;
    element.textContent = `Agent: ${text}`;
    element.hidden = false;
    setTimeout(() => {
      if (captionNumber === number) element.hidden = true;
    }, ms);
  }

  // At a watching pace, a pause of the length the pace gives under `key`.
  function pauseFor(key) {
    if (!pace()) return null;
    return new Promise((resolve) => setTimeout(resolve, pace()[key]));
  }

  // ---- the camera
  const camera = createAgentCamera({
    state,
    view: page.view,
    canvas: page.canvas,
    redraw,
    ask: async (query) => (await onTheWorld('query', { ask: query })).reply,
    willMove: () => agentChanges('turned'),
    caption,
    pace,
    lookingBack: page.lookingBack,
  });

  // ---- what the agent changes in the person's view: the selection, the camera
  // The selection and the camera are the person's, and no part of the world. An agent that
  // may change them does so directly, to show something; a line over the scene then says
  // what it changed, for a few seconds, with the way back to how the view was. An agent
  // that may not select has its selection shown as a suggestion the person can take.
  const CHANGE_IS_SHOWN_FOR = 8000;
  const SUGGESTION_IS_SHOWN_FOR = 15000;
  let maySelect = true;
  $('agent-select').addEventListener('change', (event) => { maySelect = event.target.checked; });
  // The line that is shown: { before, did, selected, suggested, timer }, or null.
  //   before     the selection and the view as they were before the agent's first change
  //   did        what it changed: 'selected', 'turned'
  //   selected   the selection it made, in words
  //   suggested  the selection it suggests (view.js), while it may not select
  let changed = null;
  // The agent itself is changing the selection: the person is not.
  let agentIsSelecting = false;

  function selectionSaid(selection) {
    if (!selection) return 'nothing';
    if (selection.pieceOf) return page.nameOf({ fragment_of: selection.pieceOf });
    return page.nameOf(selection.atoms);
  }

  function showChanged() {
    const line = $('agent-changed');
    line.hidden = !changed;
    if (!changed) return;
    let text;
    if (changed.suggested !== undefined) {
      text = `Agent suggests ${selectionSaid(changed.suggested)}`;
    } else {
      const parts = [];
      if (changed.did.has('selected')) parts.push(`selected ${changed.selected}`);
      if (changed.did.has('turned')) parts.push('turned the view');
      text = `Agent ${parts.join(' and ')}`;
    }
    $('agent-changed-words').textContent = text;
    $('agent-changed-do').textContent = changed.suggested !== undefined ? 'Select' : 'Back';
  }

  function forgetChanged() {
    if (!changed) return;
    clearTimeout(changed.timer);
    changed = null;
    showChanged();
  }

  // The line goes away by itself, unless the pointer rests on it.
  function letChangedGoAfter(milliseconds) {
    clearTimeout(changed.timer);
    changed.timer = setTimeout(() => {
      if ($('agent-changed').matches(':hover')) letChangedGoAfter(2000);
      else forgetChanged();
    }, milliseconds);
  }

  // The agent is about to change the view: what it was is kept for the way back.
  function agentChanges(what, selected = null) {
    const isASuggestion = changed?.suggested !== undefined;
    if (!changed || isASuggestion) {
      if (changed) clearTimeout(changed.timer);
      changed = { before: { selection: page.view.selection, view: camera.kept() }, did: new Set(), selected: null, timer: null };
    }
    changed.did.add(what);
    if (selected !== null) changed.selected = selected;
    showChanged();
    letChangedGoAfter(CHANGE_IS_SHOWN_FOR);
  }

  function selectForAgent(selection) {
    agentIsSelecting = true;
    page.setView({ selection });
    agentIsSelecting = false;
  }

  $('agent-changed-do').addEventListener('click', () => {
    if (!changed) return;
    if (changed.suggested !== undefined) {
      selectForAgent(changed.suggested);
    } else {
      selectForAgent(changed.before.selection);
      camera.putBack(changed.before.view);
    }
    forgetChanged();
  });
  // The person selects something themselves: the line of the agent's change is over.
  page.onView(['selection'], () => {
    if (!agentIsSelecting) forgetChanged();
  });

  // What an agent may select, read into a selection of the page (view.js): nothing, an atom,
  // two atoms, or the piece an atom is in. Answers { selection } or a refusal.
  function selectionOf(what) {
    const ids = idsOf(state.molecule);
    const known = (id) => typeof id === 'string' && ids.includes(id);
    const unknownAtom = (id) => refusal(`select: there is no atom "${id}" in the world`, 'mistake');
    if (what === null || what === undefined) return { selection: null };
    if (typeof what === 'string') return known(what) ? { selection: { atoms: [what] } } : unknownAtom(what);
    if (Array.isArray(what) && (what.length === 1 || what.length === 2)) {
      const missing = what.find((id) => !known(id));
      if (missing !== undefined) return unknownAtom(missing);
      if (what.length === 2 && what[0] === what[1]) return refusal('select: two atoms are two different atoms', 'mistake');
      return { selection: { atoms: [...what] } };
    }
    if (typeof what === 'object' && !Array.isArray(what) && Object.keys(what).join() === 'fragment_of') {
      return known(what.fragment_of) ? { selection: { pieceOf: what.fragment_of } } : unknownAtom(what.fragment_of);
    }
    return refusal('select: takes null, an atom ("N1"), two atoms (["N1", "B1"]) or the molecule an atom is in ({ "fragment_of": "N1" })', 'mistake');
  }

  // The selection of the page as an agent writes one.
  function selectionWritten(selection) {
    if (!selection) return null;
    if (selection.pieceOf) return { fragment_of: selection.pieceOf };
    return selection.atoms.length === 1 ? selection.atoms[0] : [...selection.atoms];
  }

  async function select(what) {
    const run = await agentRun();
    if (run.error) return run;
    const read = selectionOf(what);
    if (read.error) return read;
    agentSeen();
    if (!maySelect) {
      if (changed) clearTimeout(changed.timer);
      changed = { suggested: read.selection, timer: null };
      showChanged();
      letChangedGoAfter(SUGGESTION_IS_SHOWN_FOR);
      return { selected: selectionWritten(page.view.selection), suggested: selectionWritten(read.selection), note: 'the person does not let the agent select ("Agent may select" is off): they see it as a suggestion' };
    }
    agentChanges('selected', selectionSaid(read.selection));
    selectForAgent(read.selection);
    return { selected: selectionWritten(page.view.selection) };
  }

  // A note of the agent, pinned to a moment of the film. It is no action on the world.
  async function note(text, options = {}) {
    const run = await agentRun();
    if (run.error) return run;
    const isText = typeof text === 'string' && text.trim().length > 0;
    if (!isText) return refusal('note: takes the words of the note, a text that is not empty', 'mistake');
    let time = null;
    if (options?.at !== undefined) {
      try {
        time = inFemtoseconds(options.at);
      } catch {
        return refusal('note: at: a time is written with its unit: { "unit": "fs", "amount": 199.5 }', 'mistake');
      }
    }
    agentSeen();
    const pinned = page.addNote(text.trim(), time);
    return { noted: true, at: { unit: 'fs', amount: pinned.time } };
  }

  // The world kept as a saved experiment of the page, marked as the agent's. It is no
  // action on the world. An agent never saves over an experiment that is there: each call
  // keeps a new one.
  async function save(name) {
    const run = await agentRun();
    if (run.error) return run;
    const isName = typeof name === 'string' && name.trim().length > 0;
    if (!isName) return refusal('save: takes the name of the experiment, a text that is not empty', 'mistake');
    agentSeen();
    const kept = await page.saveExperiment(name.trim());
    if (kept.error) return refusal(`save: ${kept.error}`, 'not_now');
    return { saved: true, name: name.trim() };
  }

  // ---- the methods of the engine, in the page

  // A run that paused on an event: the caption says on which, and at a watching pace the
  // page rests on it for a moment. What happened on the way is in the journal.
  async function restOnWhatWasFound(reply) {
    if (isRefusal(reply) || reply.state !== 'paused') return;
    caption(`paused on ${reply.on.join(', ')}`, (pace()?.found_ms ?? 1500) + 1000);
    await pauseFor('found_ms');
  }

  // The speed an agent's run is shown at: what it asks for, or what the page has, and not
  // faster than the pace the person watches at.
  function speedFor(options) {
    let speed = state.settings.speed;
    if (options.speed !== undefined) {
      const asked = options.speed;
      const isSpeed = asked?.unit === 'fs_per_s' && typeof asked.amount === 'number' && asked.amount >= 0;
      if (!isSpeed) {
        return refusal('run: speed is written { "unit": "fs_per_s", "amount": 50 }; 0 is as fast as it goes', 'mistake');
      }
      speed = asked.amount;
    }
    const most = pace()?.speed;
    if (most !== undefined && (speed === 0 || speed > most)) speed = most;
    return { speed };
  }

  // The arguments of `run`, read as the engine reads them: the page keeps the pace itself,
  // so it has to know for how long.
  function durationOf(runArguments) {
    const unknown = Object.keys(runArguments).find((key) => key !== 'for');
    if (unknown) return refusal(`run: unknown field \`${unknown}\`; it may have: for`, 'mistake');
    if (runArguments.for === undefined) return refusal('run: missing field `for`', 'mistake');
    let femtoseconds;
    try {
      femtoseconds = inFemtoseconds(runArguments.for);
    } catch {
      return refusal('run: for: a time is written with its unit: { "unit": "fs", "amount": 20 }', 'mistake');
    }
    if (!(Number.isFinite(femtoseconds) && femtoseconds > 0)) return refusal('run: `for` must be a positive time', 'mistake');
    return { femtoseconds };
  }

  // `run`: through the page's clock, at the pace the person watches. Resolves when the run
  // has come to stand, with what the engine answered for the whole of it.
  async function runOnTheClock(runArguments, options) {
    const run = await agentRun();
    if (run.error) return run;
    const duration = durationOf(runArguments);
    if (duration.error) return duration;
    const shown = speedFor(options);
    if (shown.error) return shown;

    if (shown.speed !== state.settings.speed) {
      state.settings.speed = shown.speed;
      refreshMd();
      engine.md('set', { session: run.session, speed: shown.speed });
    }
    agentSeen();
    caption(runSaid(runArguments), 4000);

    mdCommand('run', { stop: { for_fs: duration.femtoseconds }, byAgent: true });
    const hasStopped = (frame) => frame.stopped !== undefined;
    const outcome = await frameThat(run.session, state.md.seq, hasStopped, LONG * 1000);
    if (outcome.gone) return refusal('run: the run was reset or the scene changed meanwhile', 'not_now');
    if (outcome.timeout) return { still_running: true, note: 'the run has not come to stand yet; call wait()' };

    const frame = outcome.frame;
    let reply = frame.reply;
    if (!reply) reply = refusal(`run: ${frame.error}`, 'engine_failed');
    if (frame.stopped?.why === 'person') reply = { ...reply, page: { interrupted: 'the person paused the run' } };
    await restOnWhatWasFound(reply);
    return reply;
  }

  // `act`: the action, shown as a movement at a watching pace, and a pause after it.
  async function actOnTheWorld(actArguments) {
    agentSeen();
    if (pace()) caption(actionSaid(actArguments?.do));
    const { reply, page: pageState } = await onTheWorld('act', actArguments, pace()?.glide_ms ?? 0);
    if (pageState) page.followWorld(pageState);
    if (isRefusal(reply)) return reply;
    // A molecule added under a name is known to the page by it.
    const molecule = actArguments?.do?.molecule;
    const nameItCameWith = typeof molecule === 'string' ? molecule : molecule?.name;
    if (pageState?.added && nameItCameWith) page.moleculeCame(nameItCameWith, pageState.added);
    await pauseFor('hold_ms');
    if (pageState?.wall_grown_to) {
      return { ...reply, page: { wall_grown_to: pageState.wall_grown_to } };
    }
    return reply;
  }

  // `start`: the world of the page becomes the one the scenario describes.
  async function startOnThePage(startArguments) {
    agentSeen();
    if (pace()) caption(startSaid(startArguments));
    const { reply, page: pageState } = await onTheWorld('start', startArguments);
    if (pageState) page.followWorld(pageState);
    // Another world: what was allowed was allowed in the world before, and the names of
    // its molecules were the names of other atoms.
    if (!isRefusal(reply)) {
      allowedWhileStanding = null;
      page.worldReplaced();
    }
    return reply;
  }

  async function askTheWorld(queryArguments) {
    agentSeen();
    const { reply } = await onTheWorld('query', queryArguments);
    return reply;
  }

  // The help and the reference need no world: they are answered also while the editor is
  // open or nothing has been computed yet.
  async function withoutAWorld(method, methodArguments) {
    const session = state.md?.session ?? null;
    return (await engine.call(session, method, methodArguments)).reply;
  }

  // `help` and `describe` are where an agent finds its way before it knows how anything is
  // written, so they take what it is likely to write first, as the engine does: a topic or a
  // name alone, a list of names. Here they are put into the form the page works with.
  function helpArgumentsOf(asked) {
    if (typeof asked === 'string') return { topic: asked };
    return asked ?? {};
  }

  function describeArgumentsOf(asked) {
    if (typeof asked === 'string') return { names: [asked] };
    if (Array.isArray(asked)) return { names: asked };
    if (typeof asked?.names === 'string') return { ...asked, names: [asked.names] };
    return asked ?? {};
  }

  // `help`: the engine's, with the page's own topics added to it.
  async function helpAll(asked) {
    const helpArguments = helpArgumentsOf(asked);
    const ofThePage = PAGE_TOPICS.find((one) => one.topic === helpArguments?.topic);
    if (ofThePage) return ofThePage;
    const reply = await withoutAWorld('help', helpArguments);
    if (isRefusal(reply)) {
      const names = PAGE_TOPICS.map((one) => one.topic).join(', ');
      return { ...reply, error: `${reply.error}; in the page also: ${names}` };
    }
    const asksForATopic = helpArguments?.topic !== undefined;
    if (asksForATopic) return reply;
    const listed = PAGE_TOPICS.map((one) => ({ topic: one.topic, title: one.title }));
    return {
      text: `${reply.text}\n\n${PAGE_INTRODUCTION}`,
      topics: [...reply.topics, ...listed],
    };
  }

  // `describe`: the engine describes its own names, the page describes the functions only it
  // has, and an agent asks one place about both.
  async function describeAll(asked) {
    const describeArguments = describeArgumentsOf(asked);
    const names = describeArguments.names;
    const asksForNames = Array.isArray(names) && names.length > 0;
    if (!asksForNames) {
      const reply = await withoutAWorld('describe', describeArguments);
      if (reply.names) reply.names.page = PAGE_NAMES;
      return reply;
    }

    const isOfThePage = (name) => Object.hasOwn(PAGE_DESCRIPTIONS, name);
    const ofTheEngine = names.filter((name) => !isOfThePage(name));
    let reply = { described: [], $defs: {} };
    if (ofTheEngine.length) {
      reply = await withoutAWorld('describe', { ...describeArguments, names: ofTheEngine });
      if (isRefusal(reply)) {
        return { ...reply, error: `${reply.error}; and the functions of the page: ${PAGE_NAMES.join(', ')}` };
      }
    }
    const ofThePage = names.filter(isOfThePage).map(describedByThePage);
    return { ...reply, described: [...reply.described, ...ofThePage] };
  }

  // A method of the engine, done: no approval is asked here.
  async function callEngine(method, methodArguments = {}, options = {}) {
    switch (method) {
      case 'run': return runOnTheClock(methodArguments, options);
      case 'act': return actOnTheWorld(methodArguments);
      case 'start': return startOnThePage(methodArguments);
      case 'query': return askTheWorld(methodArguments);
      case 'describe': return describeAll(methodArguments);
      case 'help': return helpAll(methodArguments);
      default: return (await onTheWorld(method, methodArguments)).reply;
    }
  }

  // ---- molecules: relaxed, and built from a key of the library, from SMILES, from PubChem

  // A molecule as the engine's `add` takes it, from elements and positions in bohr (flat).
  function moleculeOf(elements, positionsBohr, charge, name) {
    const positions = [];
    for (let atom = 0; atom < elements.length; atom++) {
      const place = [0, 1, 2].map((axis) => positionsBohr[3 * atom + axis] * BOHR_ANGSTROM);
      positions.push(place);
    }
    const molecule = { charge, elements: [...elements], positions: { unit: 'A', amount: positions } };
    if (name) molecule.name = name;
    return molecule;
  }

  const formulaOf = (elements, positionsBohr) => pretty(composition({ elements, positions: Float64Array.from(positionsBohr) }));

  // Takes a molecule to the nearest minimum of its energy, on the module's thread of relaxations: the run
  // is not touched. molecule: as the engine's `add` takes it.
  async function relaxed(molecule, options = {}) {
    const elements = molecule?.elements;
    if (!Array.isArray(elements) || !elements.length) {
      return refusal('relax: a molecule is { charge, elements, positions: { unit, amount: [[x, y, z], ...] } }', 'mistake');
    }
    const unknown = elements.find((element) => NUMBERS[element] === undefined);
    if (unknown !== undefined) return refusal(`relax: ${JSON.stringify(unknown)} is not the symbol of an element`, 'mistake');
    let places;
    try {
      places = inBohr(molecule.positions);
    } catch {
      return refusal('relax: positions: a length with [x, y, z] for each atom: { "unit": "A", "amount": [[0, 0, 0], ...] }', 'mistake');
    }
    if (!Array.isArray(places) || places.length !== elements.length) {
      return refusal(`relax: ${elements.length} elements and ${places?.length ?? 0} positions`, 'mistake');
    }

    const charge = molecule.charge ?? 0;
    const answer = await engine.relaxMolecule({
      numbers: elements.map((element) => NUMBERS[element]),
      positions: places.flat(),
      charge,
      unpaired: options.unpaired ?? null,
      // By the method the world is computed with: a minimum of one method is not one of another.
      method: state.settings.method,
      etemp: 300,
      // A molecule to build with is relaxed on its own, in vacuum, whatever the world is in.
      solvent: null,
    });
    if (answer.error) return refusal(`relax: ${answer.error}`, 'engine_failed');
    return {
      molecule: moleculeOf(elements, answer.positions, charge, molecule.name),
      converged: answer.converged,
      steps: answer.steps,
      energy: { unit: 'Eh', amount: answer.energy },
    };
  }

  // Molecules built from SMILES or PubChem are kept for the page's lifetime: building one
  // again costs nothing.
  const built = new Map();
  const MOLECULE_FORMS = 'a key of the library (molecules()), { smiles: "CCO" } or { pubchem: "aspirin" or a CID }';

  async function buildMolecule(spec) {
    if (typeof spec === 'string') {
      const entry = page.library().find((item) => item.key === spec);
      if (!entry) return refusal(`build: no molecule "${spec}" in the library; a molecule is built from ${MOLECULE_FORMS}`, 'mistake');
      const answer = {
        molecule: moleculeOf(entry.elements, entry.bohr, entry.charge || 0, entry.key),
        formula: formulaOf(entry.elements, entry.bohr),
        source: 'library',
      };
      // The engine's `add` brings the fewest unpaired electrons a molecule can have; where the
      // library says more (oxygen: 2), the agent sets the world's with `set`.
      if (entry.unpaired !== undefined) answer.unpaired = entry.unpaired;
      return answer;
    }

    const smiles = typeof spec?.smiles === 'string' ? spec.smiles.trim() : null;
    const query = spec?.pubchem !== undefined ? String(spec.pubchem).trim() : null;
    if (!smiles && !query) return refusal(`build: a molecule is built from ${MOLECULE_FORMS}`, 'mistake');
    const wantsRelaxed = spec.relax !== false;
    const key = `${smiles ? `smiles:${smiles}` : `pubchem:${query.toLowerCase()}`}|${wantsRelaxed ? 'relaxed' : 'raw'}`;
    if (!built.has(key)) {
      let rough;
      let name;
      let source;
      try {
        if (smiles) {
          rough = fromSMILES(smiles);
          name = smiles;
          source = { smiles };
        } else {
          const found = await findCompound(query);
          rough = found.molecule ?? (found.smiles ? fromSMILES(found.smiles) : null);
          if (!rough) return refusal(`build: PubChem has ${found.name}, but no structure for it`, 'not_now');
          name = found.name;
          source = {
            pubchem_cid: found.cid,
            name: found.name,
            smiles: found.smiles,
            geometry: found.molecule ? 'PubChem 3D' : 'built from its SMILES',
          };
        }
      } catch (error) {
        return refusal(`build: ${String(error?.message ?? error)}`, 'mistake');
      }

      const answer = {
        molecule: moleculeOf(rough.elements, rough.positions, rough.charge || 0, name),
        formula: formulaOf(rough.elements, rough.positions),
        source,
      };
      if (wantsRelaxed) {
        if (pace()) caption(`relaxing ${name} (${rough.elements.length} atoms)`, 4000);
        const atMinimum = await relaxed(answer.molecule);
        if (atMinimum.error) return atMinimum;
        answer.molecule = atMinimum.molecule;
        answer.relaxed = { converged: atMinimum.converged, steps: atMinimum.steps, energy: atMinimum.energy };
      }
      built.set(key, answer);
    }
    const answer = structuredClone(built.get(key));
    if (spec.name) answer.molecule.name = spec.name;
    return answer;
  }

  // The page's library, for build: key, name, formula, charge.
  async function libraryList() {
    await ready;
    const molecules = page.library().map((entry) => {
      const listed = { key: entry.key, name: entry.name, formula: formulaOf(entry.elements, entry.bohr) };
      if (entry.charge) listed.charge = entry.charge;
      if (entry.unpaired !== undefined) listed.unpaired = entry.unpaired;
      return listed;
    });
    return { molecules };
  }

  // The time the world stands at, as the page writes it.
  const timeNow = () => timeText(state.md ? state.md.time : 0);

  // ---- the page's own requests
  // The picture of the electrons, as page() names it.
  const PICTURES = { orbital: 'level cloud', esp: 'surface potential', equi: 'equipotentials', none: 'none' };

  function pageNow() {
    const view = page.view;
    const lookedAt = page.lookedAt();
    const level = page.levelDrawn();
    return {
      running: !!state.md?.running,
      speed: { unit: 'fs_per_s', amount: state.settings.speed },
      pace: agentPace,
      ask_first: askFirst,
      allowed_while_time_stands: allowedWhileTimeStands(),
      waiting: current ? current.phase : null,
      editor_open: !!edit.active,
      // what the person sees
      looking_at: { time: { unit: 'fs', amount: lookedAt.time }, now: lookedAt.isNow },
      selected: selectionWritten(view.selection),
      level: level >= 0 ? level + 1 : null,
      layers: {
        picture: PICTURES[view.mode],
        body: view.body,
        names: view.names,
        charges: view.charges,
        skeleton: view.skeleton,
        wall: view.wallRing,
        cut: view.cut.on,
      },
      agent_may_select: maySelect,
      agent_may_move_camera: camera.mayMove(),
    };
  }

  async function pauseTheClock() {
    const run = await agentRun();
    if (run.error) return run;
    agentSeen();
    mdCommand('pause');
    const stands = (frame) => !frame.running;
    await frameThat(run.session, state.md.seq, stands, 10000);
    return pageNow();
  }

  // Everything a batch may ask for, by its name: the methods of the engine and the page's
  // own. Each takes (arguments, options).
  const REQUESTS = {
    look: (wanted) => camera.look(wanted),
    view: async () => {
      const run = await agentRun();
      return run.error ? run : camera.viewNow();
    },
    release: async () => {
      camera.release();
      agentSeen();
      return camera.viewNow();
    },
    pause: () => pauseTheClock(),
    page: async () => pageNow(),
    select: (what) => select(what),
    note: (text, options) => note(text, options),
    save: (name) => save(name),
    molecules: () => libraryList(),
    build: (spec) => buildMolecule(spec),
    relax: (molecule, options) => relaxed(molecule, options),
  };
  for (const method of ENGINE_METHODS) {
    REQUESTS[method] = (methodArguments, options) => callEngine(method, methodArguments, options);
  }

  // A request as a step of a proposal: what it says, whether it changes the world (and so
  // needs the person's yes), and what doing it is.
  function stepOf(method, methodArguments = {}, options = {}) {
    const request = REQUESTS[method];
    if (!request) {
      const unknown = refusal(`unknown request "${method}"; there are: ${Object.keys(REQUESTS).join(', ')}`, 'mistake');
      return { method, text: String(method), gated: false, exec: async () => unknown };
    }
    let text = method;
    if (method === 'act') text = actionSaid(methodArguments?.do);
    else if (method === 'run') text = runSaid(methodArguments);
    else if (method === 'start') text = startSaid(methodArguments);
    else if (method === 'query') text = `ask: ${querySaid(methodArguments?.ask)}`;
    else if (method === 'look') text = lookSaid(methodArguments);
    return { method, text, gated: CHANGES_THE_WORLD.has(method), exec: () => request(methodArguments, options) };
  }

  // ---- the person's yes
  // With "Ask me first", whatever changes the world waits for the person: a card in the
  // corner of the scene says what the agent wants, and they allow it or decline it. A
  // batch is one card with its steps, allowed or declined whole.
  //
  // "Allow all while time stands" allows this and every action after it until time next
  // goes: while a world is being set up, the person does not answer for each atom moved.
  // Letting time go, and loading another world, are always asked about.
  // allowedWhileStanding: the world that was standing when the person said so,
  // { session, steps }, or null.
  let allowedWhileStanding = null;

  function allowedWhileTimeStands() {
    const allowed = allowedWhileStanding;
    const md = state.md;
    const isTheSameMoment = Boolean(allowed && md) && allowed.session === md.session && allowed.steps === md.steps;
    if (allowed && !isTheSameMoment) allowedWhileStanding = null;
    return isTheSameMoment;
  }

  // The row of the "Agent" panel that says so, with the way to take it back.
  function showAllowed() {
    $('agent-allowed').hidden = !allowedWhileTimeStands();
  }
  $('agent-allowed-end').addEventListener('click', () => {
    allowedWhileStanding = null;
    showAllowed();
  });

  // Whether a step waits for the person's yes.
  function mustBeAskedAbout(step) {
    if (!step.gated) return false;
    return !(step.method === 'act' && allowedWhileTimeStands());
  }

  // The card: what the agent proposes. choose(options) shows the buttons and resolves with
  // the one pressed: 'allow', 'decline', 'standing'.
  function card(title, steps) {
    const element = $('agent-ask');
    const list = element.querySelector('ol');
    const buttons = element.querySelector('.buttons');
    element.querySelector('.title').textContent = title;
    list.textContent = '';
    list.classList.toggle('one', steps.length === 1);
    for (const step of steps) {
      const line = document.createElement('li');
      line.textContent = step.text.charAt(0).toUpperCase() + step.text.slice(1);
      if (!step.gated) line.className = 'look';
      list.append(line);
    }
    element.hidden = false;

    const LABEL = { allow: 'Allow', decline: 'Decline', standing: 'Allow all while time stands' };
    const HINT = {
      allow: 'Let the agent do this',
      decline: 'The agent does not do this, and is told that you declined',
      standing: 'Let the agent do this and whatever else it does to the world until time next goes. Letting time go is asked about again.',
    };
    return {
      choose(options) {
        buttons.textContent = '';
        return new Promise((resolve) => {
          for (const option of options) {
            const button = document.createElement('button');
            button.type = 'button';
            button.dataset.v = option;
            button.textContent = LABEL[option];
            button.title = HINT[option];
            if (option === 'allow') button.className = 'yes';
            button.addEventListener('click', () => {
              buttons.textContent = '';
              resolve(option);
            });
            buttons.append(button);
          }
          buttons.querySelector('.yes').focus();
        });
      },
      mark(number, how) {
        const line = list.children[number];
        line.classList.remove('now');
        if (how) line.classList.add(how);
      },
      at(number) {
        list.children[number].classList.add('now');
        list.children[number].scrollIntoView({ block: 'nearest' });
      },
      close() {
        element.hidden = true;
        buttons.textContent = '';
      },
    };
  }

  // Does the steps, asking first if the person wants that; at most one proposal is open.
  // operation.phase says what is being waited for: the person ('approval') or the work.
  async function perform(operation, title, steps, keepGoing = false) {
    const needsYes = askFirst && steps.some(mustBeAskedAbout);
    const shown = needsYes ? card(title, steps) : null;
    let declined = false;
    if (shown) {
      // What is allowed while time stands is an action: a proposal without one cannot be.
      const hasAction = steps.some((step) => step.method === 'act');
      operation.phase = 'approval';
      const choice = await shown.choose(hasAction ? ['allow', 'decline', 'standing'] : ['allow', 'decline']);
      operation.phase = 'working';
      declined = choice === 'decline';
      if (choice === 'standing' && state.md) {
        allowedWhileStanding = { session: state.md.session, steps: state.md.steps };
      }
      showAllowed();
    }

    const answers = [];
    // A step was refused by the engine or by the page: the steps after it are not done.
    let failed = false;
    for (let number = 0; number < steps.length; number++) {
      const step = steps[number];
      if (declined || failed) {
        answers.push({ skipped: true });
        shown?.mark(number, 'skipped');
        continue;
      }
      shown?.at(number);
      const answer = await step.exec();
      answers.push(answer);
      shown?.mark(number, isRefusal(answer) ? 'failed' : 'done');
      if (isRefusal(answer) && !keepGoing) failed = true;
    }
    shown?.close();
    showAllowed();

    const result = { answers };
    if (declined) {
      result.refused = true;
      result.error = 'the person declined';
      result.consequence = 'not_now';
    } else if (failed) {
      const failedAt = answers.findIndex(isRefusal);
      result.error = `request ${failedAt} was refused: ${answers[failedAt].error}`;
      result.consequence = answers[failedAt].consequence;
    }
    return result;
  }

  // ---- operations: requests that may wait for the person or for a run
  // The agent gets its answer within wait_s; if it is not done by then, it learns what is
  // being waited for and asks wait(). An answer the agent has not had yet (it came after
  // wait_s) stays for wait() to give.
  let current = null;
  let unclaimed = null;

  function operate(work, waitSeconds = DEFAULT_WAIT) {
    if (current) {
      const busy = refusal('the previous request has not finished (it waits for the person or for a run); call wait()', 'not_now');
      return Promise.resolve(busy);
    }
    const operation = { phase: 'working', claimed: false };
    unclaimed = null;
    operation.promise = work(operation).finally(() => {
      if (current === operation) current = null;
      if (!operation.claimed) unclaimed = operation;
    });
    current = operation;
    return within(operation, waitSeconds);
  }

  async function within(operation, waitSeconds) {
    let timer;
    const inTime = new Promise((resolve) => { timer = setTimeout(() => resolve(null), waitSeconds * 1000); });
    const answer = await Promise.race([operation.promise, inTime]);
    clearTimeout(timer);
    if (answer) {
      operation.claimed = true;
      if (unclaimed === operation) unclaimed = null;
      return answer;
    }
    if (operation.phase === 'approval') {
      return { awaiting_approval: true, note: 'the person has not decided yet; call wait() for the answer' };
    }
    return { still_running: true, note: 'not finished yet; call wait() for the answer', page: pageNow() };
  }

  // The answer of an operation of one step: the step's own, or the refusal of the person.
  function oneAnswer(result) {
    if (result.refused) return { ...result.answers[0], error: result.error, consequence: result.consequence, refused: true };
    return result.answers[0];
  }

  // One request as an operation: it asks first if it has to, and answers within wait_s.
  function asOperation(method, methodArguments, options = {}) {
    const work = async (operation) => {
      const step = stepOf(method, methodArguments, options);
      return oneAnswer(await perform(operation, `Agent wants to, at ${timeNow()}`, [step]));
    };
    return operate(work, options.wait_s);
  }

  // ---- window.chemsim
  const api = {

    // The page's own.
    page: async () => pageNow(),
    pause: () => pauseTheClock(),
    // The answer of the request that has not finished.
    async wait({ wait_s: waitSeconds = DEFAULT_WAIT } = {}) {
      if (current) return within(current, waitSeconds);
      if (unclaimed) return within(unclaimed, waitSeconds);
      return { nothing_to_wait_for: true };
    },

    // Molecules.
    molecules: () => libraryList(),
    build: (spec, options = {}) => asOperation('build', spec, options),
    relax: (molecule, options = {}) => asOperation('relax', molecule, options),

    // What the person looks at: the selection, notes at moments of the film, the camera.
    select: (what) => select(what),
    note: (text, options) => note(text, options),
    // The world kept as a saved experiment of the page.
    save: (name) => save(name),
    look: (wanted) => REQUESTS.look(wanted),
    view: () => REQUESTS.view(),
    release: () => REQUESTS.release(),

    // Several requests in one call, one after another, each seeing what the ones before it
    // did. The answers come in the same order, each with its `method`. The first refusal
    // ends the batch unless keep_going; the requests after it are not made (skipped: true).
    // With "ask first" the person sees the batch under its name and allows it whole or step
    // by step.
    batch(requests, { name, keep_going: keepGoing = false, wait_s: waitSeconds } = {}) {
      if (!Array.isArray(requests)) {
        const notAList = refusal('batch takes a list of requests: [{ method: "query", arguments: { ask: ... } }, ...]', 'mistake');
        return Promise.resolve(notAList);
      }
      const steps = requests.map((request) => stepOf(request?.method, request?.arguments, request?.options));
      const title = name ? `Agent proposes “${name}”, at ${timeNow()}` : `Agent proposes, at ${timeNow()}`;
      return operate(async (operation) => {
        const result = await perform(operation, title, steps, keepGoing);
        const answers = result.answers.map((answer, number) => ({ method: requests[number]?.method, ...answer }));
        return { ...result, answers };
      }, waitSeconds);
    },
  };

  // The methods of the engine. Those that change the world, and a run, which takes time, are
  // operations; questions are answered at once, also while an operation is going.
  for (const method of ENGINE_METHODS) {
    if (CHANGES_THE_WORLD.has(method)) {
      api[method] = (methodArguments = {}, options = {}) => asOperation(method, methodArguments, options);
    } else {
      api[method] = (methodArguments = {}) => callEngine(method, methodArguments);
    }
  }

  return {
    api,
    wake,
    releaseCamera: camera.release,
    // The person turned or zoomed the view: the agent's movement ends, and so does the way
    // back to how the view was before the agent turned it.
    personTook() {
      camera.personTook();
      if (changed?.did?.has('turned')) forgetChanged();
    },
    cameraTick: camera.tick,
    atomsRenumbered: camera.atomsRenumbered,
  };
}
