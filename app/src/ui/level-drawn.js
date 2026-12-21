// The block under the diagram of levels: what is known of the level drawn in the scene.
// Its name and energy, how many electrons it has, what it does between atoms, and a bar
// of what it is made of. The reading (shares, overlaps, character) is the engine's own,
// the same an agent gets from the query `orbital`.
import { written } from '../levels-layout.js';
import { electronsSaid } from './levels.js';

// An atom with at least this share of a level has the level "alone"; with at least the
// second, "mostly".
const ALONE_FROM = 0.9;
const MOSTLY_FROM = 0.5;
// Parts of a level smaller than this are not named.
const WORTH_NAMING = 0.01;
// How many atoms are named when nothing is selected.
const ATOMS_NAMED = 3;
// The greys of the bar for atoms that are not selected, the largest first.
const GREYS = ['#c9ced8', '#9aa1b0', '#6b7385'];
const OF_THE_REST = '#3a4256';

function element(tag, className) {
  const made = document.createElement(tag);
  if (className) made.className = className;
  return made;
}

function percent(share) {
  return `${Math.round(100 * Math.max(0, Math.min(1, share)))} %`;
}

function signed(value) {
  return (value > 0 ? '+' : '') + written(value, 2);
}

function capitalized(text) {
  return text.charAt(0).toUpperCase() + text.slice(1);
}

// "holds B1 and N1 together (overlap +0.22)", with a count of the pairs it does the same to.
function pairSaid(pairs, holds) {
  const strongest = pairs[0];
  const [first, second] = strongest.names;
  const what = holds ? `holds ${first} and ${second} together` : `pushes ${first} and ${second} apart`;
  const others = pairs.length - 1;
  const more = others > 0 ? ` and ${others} more ${others === 1 ? 'pair' : 'pairs'}` : '';
  return `${what}${more} (overlap ${signed(strongest.overlap)})`;
}

// What the level does, in a sentence. madeOf: see show below.
function doesSaid(madeOf) {
  const holding = madeOf.pairs.filter((pair) => pair.overlap > 0);
  const pushing = madeOf.pairs.filter((pair) => pair.overlap < 0);
  const character = capitalized(madeOf.character);
  if (madeOf.character === 'bonding' && holding.length) {
    return `${character}: ${pairSaid(holding, true)}.`;
  }
  if (madeOf.character === 'antibonding' && pushing.length) {
    return `${character}: ${pairSaid(pushing, false)}.`;
  }
  if (madeOf.character === 'bonding and antibonding' && holding.length && pushing.length) {
    return `${character}: ${pairSaid(holding, true)}, ${pairSaid(pushing, false)}.`;
  }
  const largest = madeOf.atoms[0];
  if (!largest) return `${character}.`;
  if (largest.share >= ALONE_FROM) return `${character}: on ${largest.name} alone.`;
  if (largest.share >= MOSTLY_FROM) return `${character}: mostly on ${largest.name}.`;
  return `${character}: spread over several atoms.`;
}

// "N1 98 % (2p 85, 2s 12)": an atom with its shells, the largest first. An atom that has
// one shell only (a hydrogen) is written without.
function atomWithShells(atom) {
  const shells = atom.shells
    .filter((shell) => shell.share >= WORTH_NAMING)
    .sort((one, other) => other.share - one.share)
    .map((shell) => `${shell.name} ${Math.round(100 * shell.share)}`);
  const hasShellsToTell = atom.shells.length > 1 && shells.length > 0;
  const inBrackets = hasShellsToTell ? ` (${shells.join(', ')})` : '';
  return `${atom.name} ${percent(atom.share)}${inBrackets}`;
}

// The parts of the bar: [{ name, share, colour, text }]. With something selected: its
// share, and the rest. With nothing selected: the largest atoms, and the rest.
function partsOf(madeOf, selected) {
  const parts = [];
  if (selected.length) {
    const colours = ['var(--first)', 'var(--second)'];
    selected.forEach((one, index) => {
      const asAtom = one.shells ? atomWithShells(one) : `${one.name} ${percent(one.share)}`;
      parts.push({ share: one.share, colour: colours[index], text: selected.length === 1 ? asAtom : `${one.name} ${percent(one.share)}` });
    });
  } else {
    const named = madeOf.atoms.slice(0, ATOMS_NAMED).filter((atom) => atom.share >= WORTH_NAMING);
    const isAlone = named.length > 0 && named[0].share >= ALONE_FROM;
    named.forEach((atom, index) => {
      parts.push({ share: atom.share, colour: GREYS[index], text: isAlone && index === 0 ? atomWithShells(atom) : `${atom.name} ${percent(atom.share)}` });
    });
  }
  let named = 0;
  for (const part of parts) named += Math.max(0, part.share);
  const rest = 1 - named;
  if (rest >= WORTH_NAMING) {
    parts.push({ share: rest, colour: selected.length ? '#7f8796' : OF_THE_REST, text: `others ${percent(rest)}` });
  }
  return parts;
}

// box: the element of the block.
// show(what), what being null when no level is drawn, or:
//   name       "Level 7 · HOMO"
//   energy     eV
//   electrons  0 to 2
//   madeOf     the reading of the level, or null while it is not computed:
//                character  the engine's word: bonding, antibonding, ...
//                pairs      [{ names: [first, second], overlap }], the strongest first
//                atoms      [{ name, share, shells: [{ name, share }] }], the largest first
//   selected   the share of the level on what is selected in the world, when something is
//              and the reading is there: [{ name, share, shells? }], one for an atom or a
//              piece, two for two atoms; shells only of an atom
export function createLevelDrawn(box) {
  const head = element('div', 'level-head');
  const name = element('span', 'level-name');
  const energy = element('span', 'level-energy');
  head.append(name, energy);
  const does = element('div', 'level-does');
  const bar = element('div', 'level-bar');
  bar.setAttribute('role', 'img');
  const barSaid = element('div', 'level-bar-said');
  box.append(head, does, bar, barSaid);
  // What was shown last, as text: the block is written again only when it changes.
  let shownAs = '';

  function show(what) {
    const asText = JSON.stringify(what);
    if (asText === shownAs) return;
    shownAs = asText;
    box.hidden = !what;
    if (!what) return;

    name.textContent = what.name;
    energy.textContent = `${written(what.energy, 2)} eV`;
    const electrons = capitalized(electronsSaid(what.electrons));
    const madeOf = what.madeOf;
    does.textContent = madeOf ? `${electrons}. ${doesSaid(madeOf)}` : `${electrons}.`;
    // Without the reading the bar keeps its room: the block does not change its height.
    bar.classList.toggle('absent', !madeOf);
    barSaid.classList.toggle('absent', !madeOf);
    if (!madeOf) return;

    const parts = partsOf(madeOf, what.selected ?? []);
    bar.textContent = '';
    for (const part of parts) {
      const piece = element('i');
      piece.style.flexGrow = String(Math.max(0, part.share));
      piece.style.background = part.colour;
      bar.append(piece);
    }
    const said = parts.map((part) => part.text).join(', ');
    barSaid.textContent = said;
    barSaid.title = said;
    bar.setAttribute('aria-label', said);
  }

  show(null);
  return { show };
}
