// The page's view of the world: how it is looked at, as opposed to what is in it. The world
// (the molecules, their orbitals, the run) belongs to the engine; the view belongs to this page
// alone, and changing it is not an action on the world (see engine/docs/engine.md, "One
// world, own views").
//
// The view is a plain object. Its fields are changed through set(), which tells whoever
// listens to them, so that a control, the renderer and a panel showing the same field cannot
// drift apart. The camera is the exception: it moves every frame (wobble, glides, an agent's
// shots) and is drawn every frame anyway, so it is changed in place and nobody is told.

import { BOHR_ANGSTROM } from '../engine/src/units.js';
import { ESP_FIXED_SCALE } from './esp.js';

// The view an address asks for (see tests/README.md, "URL parameters").
export function viewFromUrl(params, { reduceMotion = false } = {}) {
  return {
    // the picture of the electrons: 'orbital', the cloud of the selected level; 'esp', the
    // electrostatic potential on the density surface; 'equi', the surfaces where the
    // potential is plus and minus equiVolts; 'none', no picture of them
    mode: ['esp', 'equi', 'none'].includes(params.get('view')) ? params.get('view') : 'orbital',
    orbital: -1, // the orbital drawn, by its number; set for every new scene
    body: params.get('body') !== '0', // the grey cloud of the total density around the orbital
    names: true, // the name of each atom at its nucleus
    charges: false, // the charge of each atom at its nucleus
    skeleton: false, // a line for every bond
    // what in the world is selected (selection.js): null, { atoms: [id] }, { atoms: [id, id] }
    // or { pieceOf: id }
    selection: null,
    wallRing: true, // the circle of the wall of a run; whether there is a wall is the run's setting
    // what the pointer does in the picture: 'look' turns the view, 'select' selects the atom
    // that is clicked, 'carry' moves the molecule whose nucleus is dragged
    tool: ['select', 'carry'].includes(params.get('tool')) ? params.get('tool') : 'look',
    wobble: params.has('wobble') ? params.get('wobble') === '1' : !reduceMotion,
    equiVolts: Math.max(0.1, Math.min(10, +params.get('ev') || 1)),
    // the colours of the potential: on the scale that is the same for every molecule
    // ('fixed'), or stretched to the scene's own ('own')
    espRange: params.get('scale') === 'own' ? 'own' : 'fixed',
    espScale: 0.08, // Eh per unit charge at which the colours are full when stretched to the scene; set for every new scene
    // the cut: a plane that faces the camera and takes away the near half of the cloud; depth:
    // its distance from the point the view looks at, bohr, towards the camera; field: what its
    // face shows, the selected orbital ('psi') or the density ('rho')
    cut: { on: params.get('cut') === '1', depth: (+params.get('cutdepth') || 0) / BOHR_ANGSTROM, field: params.get('cutfield') === 'rho' ? 'rho' : 'psi' },
    camera: { yaw: +(params.get('yaw') ?? 0.6), pitch: +(params.get('pitch') ?? 0.3), distance: 10 },
  };
}

// set(patch): the fields of patch replace those of the view (an object field, such as cut,
// is replaced whole: set({ cut: { ...view.cut, on: true } })), then the listeners of the
// fields that changed are called, in the order they were added, each once.
// on(fields, fn): fn() after any of these fields has changed; on(null, fn): after any field.
export function createView(initial) {
  const view = initial, listeners = [];
  function set(patch) {
    const changed = Object.keys(patch).filter((k) => !Object.is(view[k], patch[k]));
    if (!changed.length) return;
    Object.assign(view, patch);
    for (const l of listeners) if (!l.fields || l.fields.some((k) => changed.includes(k))) l.fn(changed);
  }
  const on = (fields, fn) => listeners.push({ fields, fn });
  return { view, set, on };
}

// the potential, Eh per unit charge, at which the colours of the potential are full now
export const espFull = (view) => (view.espRange === 'own' ? view.espScale : ESP_FIXED_SCALE);
