// The methods a world can be computed with.
//
// A method is a calculator of the engine (engine/core/src/axtb_calculator.rs and
// gxtb_calculator.rs): a scenario names the one its world is computed with, and a world
// keeps it for as long as it lives. `name` is what the engine calls it, which is also what
// the page shows; `hasSolvent`: whether it can put the molecules in a solvent; `about`: what
// it is good and bad at, for the person who chooses.
export const GFN2_XTB = 'GFN2-xTB';
export const G_XTB = 'g-xTB';

export const METHODS = [
  {
    name: GFN2_XTB,
    hasSolvent: true,
    about: 'GFN2-xTB: fast, and right about shapes, bonds and how molecules meet. Its energy does not depend on spin, and the energies of its empty levels and of ions are several eV off.',
  },
  {
    name: G_XTB,
    hasSolvent: false,
    about: 'g-xTB: three to four times slower here. It knows spin: the two spins of a radical have levels of their own. The energies of ions and of empty levels are about right. A bond that breaks into two radicals comes out too high unless the unpaired electrons are said. It has no solvent, and no picture for the lanthanides.',
  },
];

// The method of this name, as METHODS has it; GFN2-xTB for a name the list does not have.
export function methodNamed(name) {
  const known = METHODS.find((method) => method.name === name);
  return known ?? METHODS[0];
}

// A setting of a calculator that only some methods have: the medium the molecules are in.
const SOLVENT = 'solvent';

// The settings a `set` action gives the calculator, as the method `method` takes them: a
// method without a solvent is not told of one. Answers the action as it stands when nothing
// is to be left out, the action without what the method does not take, or null when
// nothing is left of it.
function setActionFor(method, action) {
  const settings = action.calculator?.settings;
  const tellsOfSolvent = Boolean(settings) && SOLVENT in settings;
  if (method.hasSolvent || !tellsOfSolvent) {
    return action;
  }
  const kept = { ...settings };
  delete kept[SOLVENT];
  const changed = { ...action };
  if (Object.keys(kept).length > 0) {
    changed.calculator = { ...action.calculator, settings: kept };
  } else {
    delete changed.calculator;
  }
  const saysOnlyWhatItIs = Object.keys(changed).length === 1;
  return saysOnlyWhatItIs ? null : changed;
}

// The same list of actions for the method: see setActionFor. of(entry) gives the action of
// an entry, withAction(entry, action) the entry with another action.
function actionsFor(method, entries, of, withAction) {
  const kept = [];
  for (const entry of entries) {
    const action = of(entry);
    if (action?.action !== 'set') {
      kept.push(entry);
      continue;
    }
    const changed = setActionFor(method, action);
    if (changed !== null) {
      kept.push(changed === action ? entry : withAction(entry, changed));
    }
  }
  return kept;
}

// A scenario of the engine with its world computed by another method: the same atoms, set
// up the same way, with the same things done at the same times.
//
// The calculator keeps its accuracy and its electronic temperature, and its solvent if the
// method has one: a method without a solvent has the world in vacuum, and an action of the
// scenario that puts it in a solvent is left out. The energy the scenario records for its
// start is left out too: it is the other method's. The scenario given is not changed.
export function scenarioOnMethod(scenario, name) {
  const method = methodNamed(name);
  const before = scenario.model.calculator;
  const settings = {
    scf_accuracy: before.settings.scf_accuracy,
    electronic_temperature: before.settings.electronic_temperature,
  };
  if (method.hasSolvent) {
    settings[SOLVENT] = before.settings[SOLVENT] ?? null;
  }
  const changed = {
    ...scenario,
    model: { ...scenario.model, calculator: { name: method.name, settings } },
  };
  if (Array.isArray(scenario.setup)) {
    changed.setup = actionsFor(method, scenario.setup, (action) => action, (action, another) => another);
  }
  if (Array.isArray(scenario.replay)) {
    changed.replay = actionsFor(method, scenario.replay, (entry) => entry.do, (entry, action) => ({ ...entry, do: action }));
  }
  if (scenario.meta?.check) {
    const meta = { ...scenario.meta };
    delete meta.check;
    changed.meta = meta;
  }
  return changed;
}
