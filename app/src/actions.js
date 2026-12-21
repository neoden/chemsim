// What can be done with what is selected: the actions of the engine, offered by what they
// take. Nothing here knows an action by its name: the list and the form of each are read
// from the description the engine gives of its actions (`describe`, engine/core/API.md), so
// an action the engine learns later is offered too.
//
// An action is offered when it takes atoms, and the page can fill everything it must have:
// the atoms from what is selected, the numbers from a form. An action that must have
// something else (a place in space, an axis, a molecule) is not offered here; the page has
// its own ways for those (the sliders of two atoms, the buttons of a molecule).

// ---- the fields of an action, as the page reads them
//   { name, required, about, kind, ... }
// kind:
//   'atoms'      a selector of the engine: filled from what is selected
//   'molecules'  a list of selectors, each one molecule: filled from what is selected
//   'amount'     a number with a unit: { measures ('energy'), units: as the engine names them }
//   'whole'      a whole number: { minimum (or null) }
//   'yes_no'     true or false
//   'other'      anything else: the page has no way to ask for it

// The name of the definition a field of a schema refers to, or null.
function referredTo(property) {
  const direct = property.$ref ?? property.allOf?.[0]?.$ref ?? null;
  return direct ? direct.replace('#/$defs/', '') : null;
}

function isAnAmount(definition) {
  const units = definition?.properties?.unit?.enum;
  return Array.isArray(units) && definition.properties.amount?.type === 'number';
}

// One field of an action, from its property in the schema.
function fieldOf(name, property, isRequired, definitions) {
  const field = { name, required: isRequired, about: property.description ?? '', kind: 'other' };
  const definition = referredTo(property);
  if (definition === 'selector') {
    field.kind = 'atoms';
  } else if (definition !== null && isAnAmount(definitions[definition])) {
    field.kind = 'amount';
    field.measures = definition;
    field.units = definitions[definition].properties.unit.enum;
  } else if (property.type === 'array' && referredTo(property.items ?? {}) === 'selector') {
    field.kind = 'molecules';
  } else if (property.type === 'integer') {
    field.kind = 'whole';
    field.minimum = property.minimum ?? null;
  } else if (property.type === 'boolean') {
    field.kind = 'yes_no';
  }
  return field;
}

// The actions of the engine as the page reads them, from what `describe` answered for
// their names: [{ name, about, fields, example }]. example: the action of the engine's own
// example, which the forms take their first values from.
export function actionsRead(description) {
  const definitions = description.$defs ?? {};
  const actions = [];
  for (const described of description.described ?? []) {
    const schema = described.written ?? {};
    const required = schema.required ?? [];
    const fields = [];
    for (const [name, property] of Object.entries(schema.properties ?? {})) {
      if (name === 'action') continue;
      fields.push(fieldOf(name, property, required.includes(name), definitions));
    }
    actions.push({ name: described.name, about: described.about ?? '', fields, example: described.example?.do ?? {} });
  }
  return actions;
}

// ---- what is selected, as actions take it
// A subject is something an action can be done to:
//   { selector, atoms }   selector: as the engine reads it; atoms: the ids of its atoms
// selected: { pieces: [subject], atoms: [subject] }
//   pieces   the pieces that have selected atoms in them; of two, the piece of the atom
//            selected second comes first: it is the one that is moved
//   atoms    the selected atoms that are not a whole piece by themselves, in the same order

const FILLED_BY_THE_FORM = ['amount', 'whole', 'yes_no'];
const TAKES_ATOMS = ['atoms', 'molecules'];

// Several subjects as one: all their atoms together.
function together(subjects) {
  return {
    selector: subjects.map((subject) => subject.selector),
    atoms: subjects.flatMap((subject) => subject.atoms),
    isSeveral: true,
  };
}

// What one field that takes atoms may be filled with, the first being what it has unless
// the person chooses otherwise. isOneAtATime: the action is not done to several at once
// unless the person asks.
function choicesFor(field, selected, isOneAtATime) {
  const { pieces, atoms } = selected;
  if (field.kind === 'molecules') {
    // a list of molecules: every piece as an item of its own, or one piece
    const choices = pieces.map((piece) => ({ selector: [piece.selector], atoms: piece.atoms }));
    if (pieces.length > 1) choices.unshift(together(pieces));
    return choices;
  }
  const single = [...pieces, ...atoms];
  if (pieces.length > 1) {
    if (isOneAtATime) return [...single, together(pieces)];
    return [together(pieces), ...single];
  }
  return single;
}

// The actions offered for what is selected. oneAtATime: the names of the actions that are
// done to one thing unless the person chooses several (taking out of the world).
// Answers [{ action, takes, values }]:
//   takes    the fields filled from what is selected: [{ field, choices: [subject], chosen }];
//            a subject with selector null is "not written": the action is done to all atoms
//   values   the fields of the form: those of kind 'amount', 'whole', 'yes_no'
export function offersFor(actions, selected, oneAtATime = []) {
  const offers = [];
  for (const action of actions) {
    const mustHave = action.fields.filter((field) => field.required);
    const cannotBeFilled = mustHave.some((field) => !TAKES_ATOMS.includes(field.kind) && !FILLED_BY_THE_FORM.includes(field.kind));
    if (cannotBeFilled) continue;
    const takingAtoms = action.fields.filter((field) => TAKES_ATOMS.includes(field.kind));
    if (!takingAtoms.length) continue;
    const mustTakeAtoms = takingAtoms.filter((field) => field.required);
    const values = action.fields.filter((field) => FILLED_BY_THE_FORM.includes(field.kind));
    const isOneAtATime = oneAtATime.includes(action.name);

    let takes = null;
    if (mustTakeAtoms.length >= 2) {
      // each takes another: two pieces, or the two atoms of one piece
      const subjects = selected.pieces.length >= mustTakeAtoms.length ? selected.pieces : selected.atoms;
      if (subjects.length < mustTakeAtoms.length) continue;
      takes = mustTakeAtoms.map((field, index) => ({ field, choices: subjects, chosen: index }));
    } else {
      // one field takes what is selected: the one that must, or else the first that may
      const field = mustTakeAtoms[0] ?? takingAtoms[0];
      const choices = choicesFor(field, selected, isOneAtATime);
      if (!choices.length) {
        if (field.required) continue;
        choices.push({ selector: null, atoms: [] });
      }
      takes = [{ field, choices, chosen: 0 }];
    }
    offers.push({ action, takes, values });
  }
  return offers;
}

// ---- the form

// The unit a field of the form is asked in: that of the engine's example, or the first the
// engine names.
export function unitOf(offer, field) {
  const inExample = offer.action.example[field.name]?.unit;
  return field.units.includes(inExample) ? inExample : field.units[0];
}

// What the fields of the form have before the person writes anything: the values of the
// engine's own example, as texts by the names of the fields. A field the example lacks is
// empty.
export function valuesOfExample(offer) {
  const texts = {};
  for (const field of offer.values) {
    const inExample = offer.action.example[field.name];
    let text = '';
    if (field.kind === 'amount' && typeof inExample?.amount === 'number') text = String(inExample.amount);
    if (field.kind === 'whole' && Number.isInteger(inExample)) text = String(inExample);
    if (field.kind === 'yes_no') text = inExample === true ? 'yes' : '';
    texts[field.name] = text;
  }
  return texts;
}

// The action with what it is done to and nothing else: enough to say what it is.
//   chosen   for each of offer.takes, which of its choices
export function writtenBare(offer, chosen) {
  const action = { action: offer.action.name };
  offer.takes.forEach((take, index) => {
    const subject = take.choices[chosen[index]];
    if (subject.selector !== null) action[take.field.name] = subject.selector;
  });
  return action;
}

// The action as the engine takes it, from what the form has.
//   chosen   for each of offer.takes, which of its choices
//   texts    what is written in the fields of the form, by their names
// Answers { action }, or { problem: { field, why } } when a field cannot be read. A field
// that may be left out and is empty is not written.
export function written(offer, chosen, texts) {
  const action = writtenBare(offer, chosen);
  for (const field of offer.values) {
    const text = (texts[field.name] ?? '').trim().replace(',', '.').replace('−', '-');
    if (field.kind === 'yes_no') {
      if (text) action[field.name] = true;
      continue;
    }
    if (text === '') {
      if (field.required) return { problem: { field, why: 'is needed' } };
      continue;
    }
    const number = Number(text);
    if (!Number.isFinite(number)) return { problem: { field, why: 'is not a number' } };
    if (field.kind === 'whole') {
      if (!Number.isInteger(number)) return { problem: { field, why: 'is a whole number' } };
      if (field.minimum !== null && number < field.minimum) return { problem: { field, why: `is at least ${field.minimum}` } };
      action[field.name] = number;
    } else {
      action[field.name] = { unit: unitOf(offer, field), amount: number };
    }
  }
  return { action };
}
