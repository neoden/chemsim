// What the pieces of the world are called. The engine names atoms and not groups of them:
// these names are the page's.
//
// A piece is the atoms that bonds join now. It has two names:
//   full    said where there is room: the heading of a piece in the tree, a hint
//   short   said in lists, in the journal, on cards
//
// The rule:
//   - A molecule that came into the world under a name (from the library, from the editor,
//     added by an agent with a name) is remembered with its atoms. A piece that is exactly
//     those atoms is that molecule. Its full name is the name it came with. Its short name
//     is the label the person gave it, if they did; else the name, if it is short (of
//     "NH₃, ammonia" the part before the comma); else "molecule" with the atom that tells
//     it best ("molecule Ru1"). One of the person's own molecules, kept on the shelf, is
//     remembered with its key there too: the editor opens such a piece as that molecule.
//   - A piece that is no molecule that came (what a reaction made, a part that broke off)
//     is called by its formula with an atom: "BH₆N (B1)". A lone atom is called by its id.
//     The person can give it a label too.
//   - Pieces that would be called the same are told apart by an atom in brackets:
//     "H₂O (O1)", "H₂O (O2)".
//
// The atom that tells a piece best is the first atom of its rarest element, of the heavier
// element if two are as rare.
import { NUMBERS } from '../engine/src/units.js';

// A name longer than this is not short.
const SHORT_UP_TO = 14;

// The atom that tells a piece best. piece: { atoms: ids, elements: the symbol of each }.
export function tellingAtomOf(piece) {
  const countOf = {};
  for (const element of piece.elements) {
    countOf[element] = (countOf[element] ?? 0) + 1;
  }
  let best = piece.elements[0];
  for (const element of Object.keys(countOf)) {
    const isRarer = countOf[element] < countOf[best];
    const isAsRareAndHeavier = countOf[element] === countOf[best] && (NUMBERS[element] ?? 0) > (NUMBERS[best] ?? 0);
    if (isRarer || isAsRareAndHeavier) best = element;
  }
  return piece.atoms[piece.elements.indexOf(best)];
}

// The short form of the name a molecule came with, or null if it has none.
function shortOf(name) {
  const beforeComma = name.split(',')[0].trim();
  return beforeComma.length <= SHORT_UP_TO ? beforeComma : null;
}

const keyOf = (atoms) => [...atoms].sort().join(' ');

// formulaSaid(elements): the formula of some atoms as the page writes it ("BH₃").
export function createNames({ formulaSaid }) {
  // The molecules that came, and the pieces the person labelled, by their atoms:
  // { name (what it came with, or null), label (the person's, or null), shelfKey (its key
  // on the shelf if it is one of the person's own, else null) }.
  let known = new Map();
  let changes = 0;

  function clear() {
    known = new Map();
    changes += 1;
  }

  // A molecule came into the world under a name: these are its atoms. shelfKey: its key
  // on the shelf, if it is one of the person's own.
  function register(name, atoms, shelfKey = null) {
    const key = keyOf(atoms);
    const label = known.get(key)?.label ?? null;
    known.set(key, { name, label, shelfKey });
    changes += 1;
  }

  // The molecule that came with exactly these atoms: { name, shelfKey }, or null if none did.
  function cameAs(atoms) {
    const entry = known.get(keyOf(atoms));
    if (!entry || entry.name === null) return null;
    return { name: entry.name, shelfKey: entry.shelfKey };
  }

  // The person calls the piece of these atoms by a label of their own; an empty one takes
  // the label away.
  function rename(atoms, label) {
    const key = keyOf(atoms);
    const entry = known.get(key) ?? { name: null, label: null, shelfKey: null };
    const trimmed = label.trim();
    entry.label = trimmed || null;
    if (entry.name === null && entry.label === null) known.delete(key);
    else known.set(key, entry);
    changes += 1;
  }

  // The names of one piece before pieces of the same name are told apart.
  function namesOfOne(piece) {
    const entry = known.get(keyOf(piece.atoms));
    const telling = tellingAtomOf(piece);
    if (entry?.label) {
      return { short: entry.label, full: entry.name ? `${entry.label} · ${entry.name}` : entry.label, telling, hasAtom: false };
    }
    if (entry?.name) {
      const short = shortOf(entry.name);
      if (short !== null) return { short, full: entry.name, telling, hasAtom: false };
      return { short: `molecule ${telling}`, full: entry.name, telling, hasAtom: true };
    }
    if (piece.atoms.length === 1) {
      return { short: piece.atoms[0], full: piece.atoms[0], telling, hasAtom: true };
    }
    const withAtom = `${formulaSaid(piece.elements)} (${telling})`;
    return { short: withAtom, full: withAtom, telling, hasAtom: true };
  }

  // The names of the pieces of a world: for each { short, full }, in their order.
  // pieces: [{ atoms: the ids of its atoms, elements: the symbol of each }].
  function of(pieces) {
    const named = pieces.map(namesOfOne);
    const timesSaid = new Map();
    for (const one of named) {
      timesSaid.set(one.short, (timesSaid.get(one.short) ?? 0) + 1);
    }
    return named.map((one) => {
      const isSaidOnce = timesSaid.get(one.short) === 1;
      if (isSaidOnce || one.hasAtom) return { short: one.short, full: one.full };
      return { short: `${one.short} (${one.telling})`, full: `${one.full} (${one.telling})` };
    });
  }

  // The label the person gave the piece of these atoms, or ''.
  function labelOf(atoms) {
    return known.get(keyOf(atoms))?.label ?? '';
  }

  // Everything that is remembered, as plain data to be kept with a saved experiment:
  // [{ atoms, name, label, shelfKey }].
  function written() {
    const all = [];
    for (const [key, entry] of known) {
      all.push({ atoms: key.split(' '), name: entry.name, label: entry.label, shelfKey: entry.shelfKey });
    }
    return all;
  }

  // Remembers what `written` gave, in the place of everything remembered now. What is not
  // such a list is taken as nothing.
  function read(all) {
    known = new Map();
    changes += 1;
    if (!Array.isArray(all)) return;
    for (const one of all) {
      if (!Array.isArray(one?.atoms)) continue;
      const text = (value) => (typeof value === 'string' && value ? value : null);
      known.set(keyOf(one.atoms), { name: text(one.name), label: text(one.label), shelfKey: text(one.shelfKey) });
    }
  }

  return { clear, register, cameAs, rename, of, labelOf, written, read, changes: () => changes };
}
