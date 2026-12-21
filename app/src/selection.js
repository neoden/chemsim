// The selection: what in the world is looked at and acted on. There is one at a time:
//
//   null                      nothing
//   { atoms: ['N1'] }         an atom
//   { atoms: ['N1', 'B1'] }   two atoms, bonded or not, in the order they were taken
//   { pieceOf: 'N1' }         the piece that has this atom in it: the atoms joined by
//                             bonds, a molecule while it holds together
//
// Atoms are named by the ids the engine knows them by, so a selection stays what it is when
// atoms leave the world or come into it, and along the film. A piece is named by one of its
// atoms, as the engine's own selector `fragment_of` names it: when the piece joins another
// or falls apart, the selection is the piece that atom is in then.

// The selection after an atom was clicked. Without Shift the atom is the selection; a click
// on the one selected atom takes the selection away. With Shift the atom is the second of
// two: it takes the place of the second if there are two already, and a selected atom that
// is clicked again leaves.
export function afterClickOnAtom(selection, id, withShift) {
  const atoms = selection?.atoms ?? [];
  if (!withShift) {
    const isTheOnlyOne = atoms.length === 1 && atoms[0] === id;
    return isTheOnlyOne ? null : { atoms: [id] };
  }
  if (atoms.includes(id)) {
    const left = atoms.filter((other) => other !== id);
    return left.length ? { atoms: left } : null;
  }
  if (atoms.length === 0) return { atoms: [id] };
  return { atoms: [atoms[0], id] };
}

// What a selection is in a scene. ids: the name of the atom at each place of the scene;
// fragmentOf: the number of the piece each place is in.
// Answers { kind, places, missing }:
//   kind     'none', 'atom', 'pair' or 'piece'
//   places   the places of the selected atoms: of an atom one, of a pair two in their
//            order, of a piece all its atoms
//   missing  the selected atoms that are not in this scene, by their ids; then kind is
//            'missing' and there are no places
export function inScene(selection, ids, fragmentOf) {
  if (!selection) return { kind: 'none', places: [], missing: [] };
  const named = selection.atoms ?? [selection.pieceOf];
  const places = named.map((id) => ids.indexOf(id));
  const missing = named.filter((id, index) => places[index] < 0);
  if (missing.length) return { kind: 'missing', places: [], missing };
  if (selection.pieceOf !== undefined) {
    const piece = fragmentOf[places[0]];
    const ofThePiece = [];
    fragmentOf.forEach((fragment, place) => {
      if (fragment === piece) ofThePiece.push(place);
    });
    return { kind: 'piece', places: ofThePiece, missing: [] };
  }
  return { kind: places.length === 2 ? 'pair' : 'atom', places, missing: [] };
}
