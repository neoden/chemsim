// The shelf: the molecules the person has made in the editor and kept, "My molecules". They
// are entries of the library (tools/build-library.mjs) and live in the browser's storage.
const STORE = 'chemsim.molecules';

// The group of the list of molecules they stand under.
export const SHELF_GROUP = 'My molecules';

function isAnEntry(molecule) {
  if (!molecule || typeof molecule.key !== 'string') return false;
  if (!Array.isArray(molecule.elements) || !Array.isArray(molecule.xyz)) return false;
  return molecule.xyz.length === 3 * molecule.elements.length;
}

// The molecules on the shelf. Anything in the storage that is not a molecule is left out.
export function savedMolecules() {
  try {
    const kept = JSON.parse(localStorage.getItem(STORE)) ?? [];
    return kept.filter(isAnEntry);
  } catch {
    return [];
  }
}

// Writes the shelf. Answers false when the browser did not let it be stored.
function store(molecules) {
  try {
    localStorage.setItem(STORE, JSON.stringify(molecules));
    return true;
  } catch {
    return false;
  }
}

// Puts a molecule on the shelf, in the place of the one with its key if there is one.
// Answers whether the browser stored it.
export function keepOnShelf(entry) {
  const others = savedMolecules().filter((molecule) => molecule.key !== entry.key);
  others.push(entry);
  return store(others);
}

export function removeFromShelf(key) {
  return store(savedMolecules().filter((molecule) => molecule.key !== key));
}
