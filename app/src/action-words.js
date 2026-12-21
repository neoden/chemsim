// The actions the person does, in the words of the list "Do…" and of the card: as a wish.
// (journal-words.js says the same actions in the past, for the rows of the journal.)
//
// The list and the forms are made from the engine's description of its actions
// (actions.js). Here are only the page's words for the actions it knows; an action it does
// not know is called by the engine's own name for it, and its fields by theirs.

function capitalized(text) {
  return text.charAt(0).toUpperCase() + text.slice(1);
}

const asWords = (name) => capitalized(name.replace(/_/g, ' '));

// What the list calls an action.
const LABELS = {
  push: 'Push together',
  thermalize: 'Heat',
  shake: 'Shake',
  remove: 'Remove',
};

// What the form calls the fields of an action, where the engine's name is not a word for a
// person: by the action, then by the field.
const FIELD_LABELS = {
  push: { energy: 'Collision energy', impact: 'Aim off centre by', what: 'Push', toward: 'At' },
  thermalize: { what: 'Heat' },
  shake: { molecules: 'Shake', duration: 'For', tau: 'Coupling' },
  remove: { what: 'Remove', unpaired: 'Unpaired e⁻' },
};

// The actions done to one thing unless the person chooses several (actions.js, offersFor).
export const ONE_AT_A_TIME = ['remove'];

// The order of the list: these first, then the actions the page has no words for, in the
// engine's order, and what takes things out of the world last.
const FIRST_IN_THE_LIST = ['push', 'thermalize', 'shake'];

export function inTheOrderOfTheList(offers) {
  const rank = (offer) => {
    const name = offer.action.name;
    if (ONE_AT_A_TIME.includes(name)) return FIRST_IN_THE_LIST.length + 1;
    const place = FIRST_IN_THE_LIST.indexOf(name);
    return place >= 0 ? place : FIRST_IN_THE_LIST.length;
  };
  // (the sort keeps the engine's order among equals)
  return [...offers].sort((one, other) => rank(one) - rank(other));
}

export function labelOfAction(name) {
  return LABELS[name] ?? asWords(name);
}

export function labelOfField(actionName, fieldName) {
  return FIELD_LABELS[actionName]?.[fieldName] ?? asWords(fieldName);
}

// What an action is done to, as the list says it beside the action. named(subject): the
// short name of a subject (actions.js).
export function doneTo(offer, named) {
  if (offer.takes.length > 1) {
    return offer.takes.map((take) => named(take.choices[take.chosen])).join(' → ');
  }
  const take = offer.takes[0];
  const first = take.choices[take.chosen];
  if (first.selector === null) return 'all atoms';
  if (first.isSeveral) {
    if (take.field.kind === 'molecules') return 'each';
    return first.selector.length === 2 ? 'both' : 'all';
  }
  // one of several: the first two are named
  const single = take.choices.filter((choice) => !choice.isSeveral);
  if (single.length > 1) return `${named(single[0])} or ${named(single[1])}`;
  return named(first);
}

// The title of the card: what will be done, with the names of what it is done to.
// action: as the engine takes it (actions.js, written). nameOf(selector): what the page
// calls the atoms a selector names.
export function titleOf(action, nameOf) {
  switch (action.action) {
    case 'push':
      return `Push ${nameOf(action.what)} at ${nameOf(action.toward)}`;
    case 'thermalize':
      return `Heat ${action.what === undefined ? 'all atoms' : nameOf(action.what)}`;
    case 'shake':
      return `Shake ${nameOf(action.molecules)}`;
    case 'remove':
      return `Remove ${nameOf(action.what)}`;
    default: {
      // an action the page has no words for: its name, and what it names
      const named = [];
      for (const [key, value] of Object.entries(action)) {
        const namesAtoms = typeof value === 'string' || Array.isArray(value) || value?.fragment_of !== undefined;
        if (key !== 'action' && namesAtoms) named.push(nameOf(value));
      }
      return `${asWords(action.action)} ${named.join(', ')}`.trim();
    }
  }
}

// ---- the thermal scale of a collision
// 3/2 kT at a temperature, kcal/mol: the mean kinetic energy of the relative motion of two
// molecules in a gas.
const BOLTZMANN_KCAL_MOL = 0.0019872;

export function thermalEnergy(kelvin) {
  return 1.5 * BOLTZMANN_KCAL_MOL * kelvin;
}

// What is said under a collision energy: how it stands to the thermal one at the
// temperature of the world. energy: kcal/mol, or null while the field is not a number.
export function collisionSaid(energy, kelvin) {
  if (energy === null || !(kelvin > 0)) return '';
  const thermal = thermalEnergy(kelvin);
  const times = energy / thermal;
  const temperature = `${Math.round(kelvin)} K`;
  if (Math.abs(times - 1) < 0.08) return `Typical thermal collision at ${temperature}`;
  if (times < 1) return `${times.toFixed(1)} × a thermal collision at ${temperature}`;
  return `${times < 10 ? times.toFixed(1) : Math.round(times)} × a thermal collision at ${temperature}`;
}
