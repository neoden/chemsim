// What the page tells an agent about itself, beside what the engine tells.
//
// The engine has the help (`help`: an introduction and topics to read) and the reference
// (`describe`: how exactly each thing is written). The page adds to both what only it has:
// topics of the help, and the descriptions of its own functions, in the shape the engine
// describes its tools in: { name, is, about, written, example, answers }. An example shows
// the form: the atoms it names (N1, B1) are those of a world of ammonia and borane.
//
// Every text here is kept short: some of the tools agents drive a browser with cut an
// answer off after about a thousand characters.

// Added to the engine's introduction, which help() gives when no topic is asked for.
export const PAGE_INTRODUCTION = 'You are in a page: the tools are functions of window.chemsim, and a person '
  + "watches the same world. Read help({ topic: 'page' }) first.";

// The page's topics of the help: what is different here from the engine over MCP, and how
// the things only the page has are used. How exactly each function is written is in
// PAGE_DESCRIPTIONS below, which `describe` gives.
export const PAGE_TOPICS = [
  {
    topic: 'page',
    title: 'The person watches: pace, approval, waiting',
    text: `A world is loaded already: the scene the person sees. \`start\` replaces it, with a \`scenario\` written out: a page has no files, so \`path\` does not work here.

The person watches. \`run\` goes at a pace they can follow and answers when the run has come to stand, with the engine's reply for the whole of it. If they pause it, the reply has page.interrupted.

They choose how they watch; page() tells you. At the pace "slow" or "normal" each action is shown as a movement and runs go at most 5 or 20 fs/s; at "fast", as quickly as you ask. With ask_first, whatever changes the world (act, run, start, a batch with one of them) waits for their yes; declined, it answers { error, refused: true }. They may allow all your actions until time next goes (page().allowed_while_time_stands); a run is always asked about. Say what you propose before you ask.

A request not finished within wait_s seconds (25; second argument: run(arguments, { wait_s: 60 })) answers { awaiting_approval } or { still_running }; wait() gives its answer. One such request at a time; questions are answered meanwhile.
`,
  },
  {
    topic: 'showing',
    title: 'Pointing at things: the selection, notes, what the person sees',
    text: `You have no panel in the page. What you do to the world is listed in its journal and marked on its film strip, like what the person does. To point at something:

page() says what they see: the moment they look at (it may be a past one), what is selected, the level whose cloud is drawn (as the query \`orbital\` numbers it), the layers.

select('N1'), select(['N1', 'B1']), select({ fragment_of: 'N1' }), select(null): the one selection of the page, theirs and yours. The diagram of levels is coloured by it. A line over the scene says you changed it and takes them back. If they do not let you (page().agent_may_select), they see a suggestion.

note('what is to be seen here'): words pinned to a moment of the film, now unless { at: a time }. It keeps what is on the screen, so select and look first, then note. A press on it brings that view back, long after your words are gone.

save('a name'): keeps the world, with all that was done in it and the notes, in the person's list of saved experiments, marked as yours.

None of this is an action on the world or is asked about.`,
  },
  {
    topic: 'camera',
    title: 'Showing the person something: their camera',
    text: `The camera is the person's view, not the world: moving it is no action and nothing goes into the journal. They may forbid it (view().agent_may_move), and whatever they do with it wins: their turn or zoom stops your movement, and view().moved_by_person says so.

Say what to show in the terms of the world. The page moves there by itself and answers when it has arrived (N1 and B1 stand for atoms of your world):
  look({ at: { middle_of: ['N1', 'B1'] }, side: { from: 'N1', to: 'B1' }, fit: { all: true } })
at: what to look at. From where: along an axis, from the side of one, from a point, or yaw and pitch. How far: fit (atoms that must be in the frame) or distance. What you leave out stays as it is.

While a run goes the view follows what \`at\` named, unless follow: false. release() lets it go back to the middle of the scene.

Show first, then act: the person sees what you do only if it is in their frame.`,
  },
  {
    topic: 'molecules',
    title: 'Bringing a molecule: build or relax, then add',
    text: `The engine's action \`add\` takes a molecule as it is, { charge, elements, positions }, and a \`center\` to put it at. The page makes molecules for it. Neither function touches the world.
  build('h2o')                   from the page's library; molecules() lists the keys
  build({ smiles: 'CCO' })       from SMILES
  build({ pubchem: 'aspirin' })  from PubChem, by a name or a CID
  relax(molecule)                any molecule, taken to the nearest minimum of its energy
A geometry from SMILES or PubChem is rough, so build relaxes it first; for a large molecule that takes a while (wait_s).

Then add it:
  const built = await chemsim.build('h2o')
  await chemsim.act({ do: { action: 'add', molecule: built.molecule, center: { unit: 'A', amount: [0, 6, 0] } } })
\`add\` refuses a place where the new atoms would bond to others; its report lists the ids of the new atoms. What you added has no other name: it is { fragment_of: one of those ids }. If built.unpaired is there (oxygen: 2), \`add\` brought fewer: raise world_unpaired with \`set\`. A molecule added beyond the wall makes the wall grow.`,
  },
];

const IS_OF_THE_PAGE = 'a function of the page, not of the engine: called as chemsim.name(...)';

// The functions only the page has, by name.
export const PAGE_DESCRIPTIONS = {
  page: {
    about: 'How the person watches, and what the page is doing.',
    written: 'page()',
    example: 'await chemsim.page()',
    answers: '{ running, speed, pace: "slow" | "normal" | "fast", ask_first, allowed_while_time_stands, waiting, editor_open, '
      + 'looking_at: { time, now }, selected, level, layers: { picture, body, names, charges, skeleton, wall, cut }, '
      + 'agent_may_select, agent_may_move_camera }. looking_at: the moment of the film on the screen, and whether it is now. '
      + 'selected: as select takes it. level: the number of the level whose cloud is drawn, as the query `orbital` takes it',
  },
  select: {
    about: 'Selects in the scene, to show the person what you speak of: the selection is one, theirs and yours. It is '
      + 'no action on the world. If they do not let you (page().agent_may_select), they see it as a suggestion.',
    written: 'select(what): null for nothing, an atom ("N1"), two atoms (["N1", "B1"]), or the molecule an atom is in '
      + '({ fragment_of: "N1" })',
    example: "await chemsim.select(['N1', 'B1'])",
    answers: '{ selected }: what is selected now, as it is written; with suggested, when it was only suggested',
  },
  note: {
    about: 'Pins a few words to a moment of the film. The note keeps what is on the screen then (the selection, the '
      + 'level drawn, the layers, the camera), and a press on it brings that back. It is no action on the world.',
    written: 'note(text, { at? }): at is the time of the moment, { unit: "fs", amount }; not written: now',
    example: "await chemsim.note('The lone pair of nitrogen reaches into boron here.')",
    answers: '{ noted: true, at }: the time of the moment it is pinned to',
  },
  save: {
    about: 'Keeps the world as a saved experiment of the page: how it was set up, everything done in it at its time '
      + '(as the engine\'s `journal` has it) and the notes. It stands in the person\'s list of saved, marked as the '
      + 'agent\'s. It is no action on the world. Each call keeps a new experiment.',
    written: 'save(name): what the experiment is called in the list',
    example: "await chemsim.save('Why ammonia sticks to borane')",
    answers: '{ saved: true, name }',
  },
  pause: {
    about: 'Stops the clock of the world.',
    written: 'pause()',
    example: 'await chemsim.pause()',
    answers: 'what page() answers',
  },
  wait: {
    about: 'The answer of a request that answered { awaiting_approval } or { still_running }.',
    written: 'wait({ wait_s? }): how long to wait this time, 25 s unless said',
    example: 'await chemsim.wait({ wait_s: 60 })',
    answers: 'the answer of that request, or again { still_running }; { nothing_to_wait_for } if there is none',
  },
  batch: {
    about: 'Several requests in one call, in order, each seeing what the ones before did. With ask_first the person '
      + 'sees the name and the steps, and allows or declines it whole.',
    written: 'batch([{ method, arguments }, ...], { name?, keep_going?, wait_s? }): method is any name describe lists; '
      + 'keep_going: go on after a refusal',
    example: "await chemsim.batch([{ method: 'act', arguments: { do: { action: 'thermalize', temperature: { unit: 'K', amount: 300 }, seed: 1 } } }, "
      + "{ method: 'run', arguments: { for: { unit: 'fs', amount: 100 } } }, "
      + "{ method: 'query', arguments: { ask: { query: 'composition' } } }], { name: 'Warm it up' })",
    answers: '{ answers }, in the same order, each with its method; the first refusal ends the batch, and what follows it is { skipped: true }',
  },
  molecules: {
    about: 'The molecules of the page\'s library, to build from.',
    written: 'molecules()',
    example: 'await chemsim.molecules()',
    answers: '{ molecules: [{ key, name, formula, charge?, unpaired? }] }',
  },
  build: {
    about: 'A molecule ready for the engine\'s `add`. One from SMILES or PubChem has a rough geometry and is relaxed '
      + 'first. It does not touch the world: put `molecule` into an add, with a `center`.',
    written: 'build(what, { wait_s? }): what is a key of the library ("h2o"), { smiles } or { pubchem: a name or a CID }; '
      + 'with relax: false it is not relaxed; with name it is called so',
    example: "await chemsim.build({ pubchem: 'aspirin' })",
    answers: '{ molecule: { charge, elements, positions, name }, formula, source, relaxed?, unpaired? }; unpaired: what the '
      + 'library says the molecule has, where `add` would bring fewer (set world_unpaired after adding)',
  },
  relax: {
    about: 'Takes a molecule to the nearest minimum of its energy in vacuum, whatever solvent the world is in. '
      + 'It does not touch the world.',
    written: 'relax(molecule, { unpaired?, wait_s? }): molecule as the engine\'s `add` takes it, '
      + '{ charge, elements, positions: { unit, amount: [[x, y, z], ...] } }',
    example: "await chemsim.relax({ charge: 0, elements: ['H', 'H'], positions: { unit: 'A', amount: [[0, 0, 0], [0.9, 0, 0]] } })",
    answers: '{ molecule, converged, steps, energy }',
  },
  look: {
    about: 'Moves the person\'s camera, if they let you (view().agent_may_move). It is their view, not the world: nothing '
      + 'goes into the journal, and whatever they do with it wins. Say what to show; the page moves there by itself.',
    written: 'look({ at?, along?, side?, from?, fit?, distance?, yaw?, pitch?, follow? }). at: a point to look at, followed '
      + 'while the run goes unless follow: false. From where: along an axis, from the side of an axis, from a point, or '
      + 'yaw and pitch (angles). How far: fit (a selector: atoms that must be in the frame) or distance (a length). '
      + 'Points, axes and selectors as the engine writes them (describe them). What is not given stays.',
    example: "await chemsim.look({ at: { middle_of: ['N1', 'B1'] }, side: { from: 'N1', to: 'B1' }, fit: { all: true } })",
    answers: 'what view() answers, when the camera has arrived',
  },
  view: {
    about: 'Where the person\'s camera is and what it shows.',
    written: 'view()',
    example: 'await chemsim.view()',
    answers: '{ yaw, pitch, distance, looking_at: { position, following }, direction, up, visible_height, '
      + 'agent_may_move, moved_by_person, version }',
  },
  release: {
    about: 'Lets the camera go back to the middle of the scene.',
    written: 'release()',
    example: 'await chemsim.release()',
    answers: 'what view() answers',
  },
};

export const PAGE_NAMES = Object.keys(PAGE_DESCRIPTIONS);

// The description of one function of the page, as `describe` gives it.
export function describedByThePage(name) {
  return { name, is: IS_OF_THE_PAGE, ...PAGE_DESCRIPTIONS[name] };
}
