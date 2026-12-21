// What was done to the world, in the words of the journal: a short row of a list, in the
// past. (agent-words.js says the same actions as a wish, for the card that asks to allow
// them.)
//
// An action is as the engine's `act` takes it in `do` (engine/core/API.md), or a resolved
// action as the engine's journal has it. This only puts it into words; it checks nothing.
// What it does not know how to say, it names by the name of the action.
import { said, unitSaid } from './agent-words.js';
import { BOHR_ANGSTROM } from '../engine/src/units.js';
import { SOLVENTS } from './solvents.js';

function capitalized(text) {
  return text.charAt(0).toUpperCase() + text.slice(1);
}

// An amount with its unit, the number with no more than two decimals and no zeros at its
// end: "300 K", "5 kcal/mol", "0.25 fs".
function amountSaid(quantity) {
  if (typeof quantity?.amount !== 'number' || typeof quantity.unit !== 'string') return said(quantity);
  const number = Number(quantity.amount.toFixed(2));
  const unit = unitSaid(quantity.unit);
  return unit === '°' ? `${number}°` : `${number} ${unit}`;
}

// A length in angstrom, whatever unit it was written in.
function lengthSaid(length) {
  if (length?.unit === 'bohr' && typeof length.amount === 'number') {
    return `${(length.amount * BOHR_ANGSTROM).toFixed(2)} Å`;
  }
  if (length?.unit === 'A' && typeof length.amount === 'number') {
    return `${length.amount.toFixed(2)} Å`;
  }
  return said(length);
}

function solventSaid(name) {
  if (name === null) return 'No solvent';
  const known = SOLVENTS.find((solvent) => solvent.name === name);
  return `Solvent ${known ? known.label.toLowerCase() : name}`;
}

// The settings an action `set` changes, each as the engine names it: 'thermostat', 'wall',
// 'dynamics.dt', 'calculator.solvent', 'world_unpaired'.
function settingsOf(action) {
  const settings = [];
  for (const [key, value] of Object.entries(action)) {
    if (key === 'action') continue;
    if (key === 'dynamics' && value) {
      for (const inner of Object.keys(value)) settings.push(`dynamics.${inner}`);
    } else if (key === 'calculator' && value) {
      for (const inner of Object.keys(value.settings ?? {})) settings.push(`calculator.${inner}`);
      if (value.name !== undefined) settings.push('calculator.name');
    } else {
      settings.push(key);
    }
  }
  return settings;
}

// One setting of a `set`, as it is now.
function settingSaid(action, setting) {
  switch (setting) {
    case 'thermostat': {
      const thermostat = action.thermostat;
      if (thermostat === null) return 'Thermostat off';
      if (thermostat.temperature) return `Thermostat ${amountSaid(thermostat.temperature)}`;
      return 'Thermostat changed';
    }
    case 'wall': {
      const wall = action.wall;
      if (wall === null) return 'Wall off';
      if (wall.radius) return `Wall ${lengthSaid(wall.radius)}`;
      return 'Wall changed';
    }
    case 'dynamics.dt':
      return `Time step ${amountSaid(action.dynamics.dt)}`;
    case 'calculator.electronic_temperature':
      return `Electronic temperature ${amountSaid(action.calculator.settings.electronic_temperature)}`;
    case 'calculator.solvent':
      return solventSaid(action.calculator.settings.solvent);
    case 'calculator.name':
      return `Calculator ${action.calculator.name}`;
    case 'world_unpaired':
      return `Unpaired electrons ${action.world_unpaired}`;
    case 'world_charge':
      return `Charge ${action.world_charge}`;
    default:
      return `${capitalized(setting.replace(/[._]/g, ' '))} changed`;
  }
}

function setSaid(action) {
  const parts = settingsOf(action).map((setting) => settingSaid(action, setting));
  if (!parts.length) return 'Settings changed';
  // "Thermostat 600 K, time step 0.25 fs"
  return parts.map((part, index) => (index === 0 ? part : part.charAt(0).toLowerCase() + part.slice(1))).join(', ');
}

function addSaid(action, nameOf) {
  const molecule = action.molecule;
  if (typeof molecule === 'string') return `Added ${molecule}`;
  if (molecule?.name) return `Added ${molecule.name}`;
  // a resolved action has the atoms themselves
  if (Array.isArray(action.atoms)) return `Added ${nameOf(action.atoms.map((atom) => atom.id ?? atom))}`;
  if (Array.isArray(molecule?.elements)) return `Added ${molecule.elements.length} atoms`;
  return 'Added a molecule';
}

function placeSaid(action, nameOf) {
  const where = action.at ?? {};
  if (where.distance !== undefined && where.from !== undefined) {
    return `Placed ${nameOf(action.anchor ?? action.what)} ${lengthSaid(where.distance)} from ${nameOf(where.from)}`;
  }
  return `Moved ${nameOf(action.what)}`;
}

function stateSaid(action, nameOf) {
  const atoms = nameOf(action.atoms);
  if (action.positions && action.velocities) return `Put ${atoms} in place, with velocities`;
  if (action.positions) return `Moved ${atoms}`;
  if (action.velocities) return `Velocities set for ${atoms}`;
  return `State set for ${atoms}`;
}

// One action in words. nameOf(what): what the page calls the atoms an action names (an id,
// a list of ids, a selector of the engine).
function oneSaid(action, nameOf) {
  switch (action?.action) {
    case 'translate':
      return `Moved ${nameOf(action.atoms)}`;
    case 'rotate':
      return `Turned ${nameOf(action.atoms)}`;
    case 'set':
      return setSaid(action);
    case 'thermalize': {
      const forWhat = action.what ? ` for ${nameOf(action.what)}` : '';
      return `Thermal velocities ${amountSaid(action.temperature)}${forWhat}`;
    }
    case 'push':
      return `Pushed ${nameOf(action.what)} at ${nameOf(action.toward)} · ${amountSaid(action.energy)}`;
    case 'place':
      return placeSaid(action, nameOf);
    case 'orient':
      return `Turned ${nameOf(action.what)} to face ${nameOf(action.toward)}`;
    case 'shake':
      return `Shook ${nameOf(action.molecules)} · ${amountSaid(action.temperature)}, ${amountSaid(action.duration)}`;
    case 'add':
      return addSaid(action, nameOf);
    case 'remove':
      return `Removed ${nameOf(action.what)}`;
    case 'set_state':
      return stateSaid(action, nameOf);
    default:
      return capitalized(String(action?.action ?? 'an action without a name').replace(/_/g, ' '));
  }
}

// What an action repeats: actions of one author at one moment with the same answer here
// are one row of the journal. A molecule carried by hand arrives as a move for every
// movement of the pointer; a setting changed twice while time stands has one value in the
// end. null: the action is a row of its own.
export function whatItRepeats(action) {
  switch (action?.action) {
    case 'translate':
    case 'rotate':
      return `move ${JSON.stringify(action.atoms)}`;
    case 'set':
      return `set ${settingsOf(action).sort().join(' ')}`;
    case 'thermalize':
      return `thermalize ${JSON.stringify(action.what ?? null)}`;
    default:
      return null;
  }
}

// The words of one row: of an action, or of several that repeat one another (in the order
// they were done).
export function rowSaid(actions, nameOf) {
  const last = actions[actions.length - 1];
  const isMove = (action) => action.action === 'translate' || action.action === 'rotate';
  if (actions.every(isMove)) {
    const moved = actions.some((action) => action.action === 'translate');
    const turned = actions.some((action) => action.action === 'rotate');
    const atoms = nameOf(last.atoms);
    if (moved && turned) return `Moved and turned ${atoms}`;
    return moved ? `Moved ${atoms}` : `Turned ${atoms}`;
  }
  // of settings and velocities set again, the last holds
  return oneSaid(last, nameOf);
}

// An event of the world, as the engine reports it, in the words of a row; null for one
// the journal does not list (a change of composition comes with the bond that made it).
export function eventRowSaid(event) {
  switch (event.type) {
    case 'bond-formed':
    case 'bond-broken': {
      // In one order always, so that a bond has one name when it forms and when it breaks.
      const atoms = [...event.atoms].sort();
      return `Bond ${atoms[0]}–${atoms[1]} ${event.type === 'bond-formed' ? 'formed' : 'broke'}`;
    }
    case 'named':
      return `Event “${event.name}”`;
    case 'electrons-restarted':
      return 'Electrons started again';
    case 'engine-failed':
      return 'Calculation failed';
    default:
      return null;
  }
}
