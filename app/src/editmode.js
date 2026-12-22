// The molecule editor: a mode of the page in which a molecule is made atom by atom, outside
// time. The world stays as it is behind it; where the film and the records are, the editor
// has its two bars. Here: what the pointer does to the molecule, undo, relaxation, and the
// ways out. The molecule and the operations on it are in editor.js; the page around
// the editor (the picture, the world, the list of molecules) is reached through `page`,
// see main.js.
//
// The ways out:
//   Keep           the molecule goes on the shelf, "My molecules" (shelf.js)
//   New world      the world is this molecule alone, at time zero
//   Add to world   it is added to the world as it is now
//   Cancel         nothing is kept
// Before it leaves by one of the first three the molecule is relaxed, in sight. If it comes
// apart on the way, the editor says so and stays open: the person has their answer, and
// leaves by a second press if they want the pieces.
import * as E from './editor.js';
import { project, cameraBasis } from './render/fog.js';
import { looseScene } from './scene.js';
import { local as localIn } from './canvas-input.js';
import { BOHR_ANGSTROM } from '../engine/src/units.js';
import { toSMILES } from './smiles.js';
import { atomNear, targetAt } from './editor-pick.js';
import { SHELF_GROUP, keepOnShelf, removeFromShelf } from './shelf.js';
import { createElementPicker } from './ui/elements.js';
import { drawSkeleton, discOf } from './ui/skeleton.js';
import { createFinder } from './ui/find.js';
import { createXyzWindow } from './ui/xyz.js';

// What the line of the scene says of the tool in hand.
function hintOf(tool, element) {
  if (tool === 'erase') {
    return 'Click an atom to remove it: its neighbours get hydrogens instead. Click a hydrogen to remove just that hydrogen (a radical is left). Click a bond to break it.';
  }
  if (tool === 'move') {
    return 'Drag an atom: it moves with its hydrogens in the plane of the screen. Drag empty space to turn the view.';
  }
  if (element === 'H') {
    return 'Hydrogen: click an atom to give it one more hydrogen. Drag from atom to atom for a bond; click a bond to make it double or triple.';
  }
  return `Click a hydrogen to put ${element} in its place, or another atom to change it to ${element}. Drag from atom to atom for a bond; click a bond to make it double or triple. Click empty space for a separate atom.`;
}

// A press that has moved less than this, px, is a click.
const CLICK_MOVES_UNDER = 4;
const NOTHING_UNDER = { atom: -1, bond: -1 };
// The longest name a molecule is given.
const NAME_UP_TO = 40;

// How many pieces the bonds drawn in a molecule join its atoms into.
function piecesDrawn(molecule) {
  const pieceOf = new Array(molecule.elements.length).fill(-1);
  let count = 0;
  for (let start = 0; start < pieceOf.length; start += 1) {
    if (pieceOf[start] >= 0) continue;
    pieceOf[start] = count;
    const toVisit = [start];
    while (toVisit.length) {
      const atom = toVisit.pop();
      for (const neighbour of E.neighbours(molecule, atom)) {
        if (pieceOf[neighbour.atom] >= 0) continue;
        pieceOf[neighbour.atom] = count;
        toVisit.push(neighbour.atom);
      }
    }
    count += 1;
  }
  return count;
}

// The bonds of a molecule read again from where its atoms are, after a relaxation has moved
// them: a bond that is drawn and still there keeps its order, one that is no longer there
// goes, and atoms that have come together get a single one.
function bondsWhereTheAtomsAre(molecule) {
  const read = E.withBonds(molecule.elements, molecule.positions, molecule.charge).bonds;
  return read.map(([first, second]) => {
    const drawn = molecule.bonds.find(([one, other]) => (one === first && other === second) || (one === second && other === first));
    return [first, second, drawn ? drawn[2] : 1];
  });
}

// page: what the editor needs of the page around it.
//   canvas, engine
//   setStatus(text, isError)
//   settings()             the calculator the molecule is relaxed with: { method, etemp, solvent }
//   camera()               the camera of the last drawn frame
//   unproject(x, y, depth) the point under a place of the canvas, at a distance from the viewer
//   turnView(dx, dy)       the view turned by a drag
//   redraw({ cloud })      the picture again; cloud: false, only what is drawn over it
//   opened(scene, unpaired) the editor has opened on this molecule: the page gives it the screen
//   show(scene, { follow }) the molecule with its electrons; resolves with true when they are on show
//   showSkeleton(scene)    the molecule without electrons, while a relaxation moves it
//   electrons()            its electrons as they are on show, or null
//   unpaired()             the unpaired electrons it is computed with
//   formula(scene)         what it consists of, as the page writes it
//   pieces(scene)          the pieces its atoms are in where they are, as a world would read
//                          them: { count, said }
//   closed()               the editor has closed: the world has the screen again
//   shelfMolecule(key)     the person's own molecule with this key, as the list has it
//   putOnShelf(entry), takenOffShelf(key)   the list of molecules follows the shelf
//   newWorldOf(entry)      the world becomes this molecule alone
//   addToWorld(entry)      the molecule is added to the world; resolves with what the engine
//                          answered, a refusal having `error`
export function createEditMode(page) {
  const $ = (id) => document.getElementById(id);
  const { canvas } = page;
  const toolsBar = $('edit-tools');
  const moleculeBar = $('edit-molecule');
  const svg = $('skeleton');
  const nameField = $('edit-name');

  // cloud: whether the electron cloud is drawn while editing
  const edit = { active: false, cloud: true };

  // The molecule under the editor's hands (editor.js), the ones before it and the ones
  // that were undone.
  let molecule = null;
  let history = [];
  let future = [];
  let tool = 'draw';
  let element = 'C';
  // The key of the person's own molecule that is being edited, or null for a new one.
  let shelfKey = null;
  // It stands at a minimum of the energy: nothing has changed since it was relaxed.
  let isRelaxed = false;
  // The relaxation that is going, or null: { session, before, piecesBefore, moved, resolve }.
  let relaxing = null;
  let relaxations = 0;
  // What the pointer holds while its button is down, and what it is over.
  let drag = null;
  let hover = NOTHING_UNDER;
  // "Delete" was pressed once and asks.
  let deleteIsAsked = false;
  // What to say once the next molecule is shown, instead of the hint of the tool.
  let news = null;

  const placeOf = (atom) => [molecule.positions[3 * atom], molecule.positions[3 * atom + 1], molecule.positions[3 * atom + 2]];
  const sceneNow = () => looseScene(molecule.elements, molecule.positions, molecule.charge);
  const sayHint = () => page.setStatus(hintOf(tool, element));

  // ---- the two bars

  function refreshBars() {
    for (const button of $('edit-tool').children) {
      button.setAttribute('aria-pressed', String(button.dataset.v === tool));
    }
    elementPicker.show(element);
    const isBusy = Boolean(relaxing);
    $('edit-undo').disabled = !history.length || isBusy;
    $('edit-redo').disabled = !future.length || isBusy;
    $('edit-relax').textContent = isBusy ? 'Stop' : 'Relax';
    $('edit-relax').setAttribute('aria-pressed', String(isBusy));
    for (const id of ['edit-keep', 'edit-new-world', 'edit-add', 'edit-xyz', 'edit-smiles', 'edit-charge']) {
      $(id).disabled = isBusy;
    }
    $('edit-charge').value = molecule.charge;
    $('edit-delete').hidden = !shelfKey;
    $('edit-delete').textContent = deleteIsAsked ? 'Really delete?' : 'Delete';
    canvas.classList.toggle('editing-erase', tool === 'erase');
  }

  // Shows the molecule as it is now. The hint of the tool returns, unless the calculation
  // failed: then the page has said why.
  async function show(follow = false) {
    refreshBars();
    page.redraw();
    const toSay = news;
    news = null;
    const isShown = await page.show(sceneNow(), { follow });
    if (!isShown) return;
    if (toSay) page.setStatus(toSay);
    else sayHint();
  }

  function forgetWhatIsUnderThePointer() {
    hover = NOTHING_UNDER;
  }

  // One step of editing: change(molecule) makes the new molecule from the one there is.
  // Answers whether anything changed.
  function apply(change) {
    if (relaxing) return false;
    let next;
    try {
      next = change(molecule);
    } catch (error) {
      page.setStatus(error.message, true);
      return false;
    }
    if (next === molecule) return false;
    history.push(molecule);
    future = [];
    // The molecule is kept about its middle: the renderer marches rays through a sphere
    // about the origin that has to hold all of it, so one that grows away from the origin
    // costs more and more to draw. The price is a small shift of the picture after a change.
    molecule = E.centred(next);
    isRelaxed = false;
    forgetWhatIsUnderThePointer();
    show();
    return true;
  }

  function undo() {
    if (relaxing || !history.length) return;
    future.push(molecule);
    molecule = history.pop();
    isRelaxed = false;
    forgetWhatIsUnderThePointer();
    show();
  }

  function redo() {
    if (relaxing || !future.length) return;
    history.push(molecule);
    molecule = future.pop();
    isRelaxed = false;
    forgetWhatIsUnderThePointer();
    show();
  }

  // ---- relaxation: the engine takes the nuclei downhill, frame by frame. On the way the
  // molecule is shown as its skeleton alone; its electrons are computed where it stops.

  // The relaxation is over. If it moved the molecule, that is one step for undo, and the
  // bonds are read again from where the atoms are now.
  function endRelaxation(job) {
    relaxing = null;
    if (job.moved) {
      history.push(job.before);
      future = [];
      molecule = { ...molecule, bonds: bondsWhereTheAtomsAre(molecule) };
      forgetWhatIsUnderThePointer();
    }
    refreshBars();
  }

  // The electrons of the geometry a relaxation stopped in, if it moved the molecule at all.
  // Resolves with true when they are on show.
  async function showWhereItStopped(job) {
    if (!job.moved) return page.electrons() !== null;
    return page.show(sceneNow(), { follow: true });
  }

  function stopRelaxation() {
    const job = relaxing;
    page.engine.relax('stop');
    endRelaxation(job);
    showWhereItStopped(job).then((isShown) => {
      if (isShown) sayHint();
    });
    job.resolve({ isFine: false, cameApart: false });
  }

  // "Relax", and "Stop" while a relaxation goes. Resolves when the relaxation is over, with
  // { isFine, cameApart }: isFine, it ended where the molecule can be calculated and was not
  // stopped; cameApart, the molecule is in more pieces than its bonds were drawn for.
  function relax() {
    if (relaxing) {
      stopRelaxation();
      return Promise.resolve({ isFine: false, cameApart: false });
    }
    return new Promise((resolve) => {
      const scene = sceneNow();
      const settings = page.settings();
      relaxations += 1;
      relaxing = { session: relaxations, before: molecule, piecesBefore: piecesDrawn(molecule), moved: false, resolve };
      refreshBars();
      page.setStatus('Relaxing: the nuclei go downhill in energy…');
      page.engine.relax('start', {
        session: relaxing.session,
        numbers: scene.numbers,
        positions: scene.positions,
        charge: molecule.charge,
        method: settings.method,
        etemp: settings.etemp,
        solvent: settings.solvent,
        unpaired: page.unpaired(),
      });
    });
  }

  page.engine.onRelax = async (frame) => {
    const job = relaxing;
    if (!job) return;
    if (frame.session !== job.session && !frame.fatal) return;
    if (frame.positions && frame.steps > 0) {
      molecule = { ...molecule, positions: Array.from(frame.positions) };
      job.moved = true;
      page.showSkeleton(sceneNow());
    }
    if (!frame.done) {
      page.setStatus(`Relaxing… step ${frame.steps}, largest force ${frame.gmax.toExponential(1)} Eh/bohr.`);
      return;
    }
    endRelaxation(job);
    const isShown = await showWhereItStopped(job);
    const pieces = page.pieces(sceneNow());
    const cameApart = pieces.count > job.piecesBefore;
    const apart = cameApart ? ` It came apart on the way: now ${pieces.said}. Undo takes it back.` : '';
    if (frame.error) {
      page.setStatus(`The relaxation stopped: the electronic problem cannot be solved for this structure (${frame.error}). Undo the last change or move the atoms apart.`, true);
    } else if (!isShown) {
      // The page has said why the electrons of this geometry are not on show.
    } else if (!frame.converged) {
      page.setStatus(`Stopped after ${frame.steps} steps, not fully relaxed yet. Press “Relax” again to go on.${apart}`);
    } else {
      isRelaxed = true;
      page.setStatus(`Relaxed in ${frame.steps} steps.${apart}`);
    }
    job.resolve({ isFine: !frame.error && isShown, cameApart });
  };

  // ---- into the editor

  // Opens the editor.
  //   molecule   what it opens on, as editor.js has molecules (with bonds); not given: a
  //              new one, begun from methane
  //   name       what the molecule is called, '' for nothing yet
  //   shelfKey   its key under "My molecules", if it is one of the person's own: "Keep" then
  //              keeps it in its place, and "Delete" is offered
  //   unpaired   its unpaired electrons; not given: one if its electrons are odd in number
  function enter({ molecule: given = null, name = '', shelfKey: key = null, unpaired = null } = {}) {
    if (edit.active) return;
    if (given && given.elements.length > E.MAX_ATOMS) {
      page.setStatus(`The editor takes molecules of up to ${E.MAX_ATOMS} atoms.`, true);
      return;
    }
    molecule = given ? E.centred(given) : E.placeAtom(E.emptyMolecule(), 'C', [0, 0, 0]);
    shelfKey = key;
    history = [];
    future = [];
    tool = 'draw';
    element = 'C';
    isRelaxed = false;
    deleteIsAsked = false;
    drag = null;
    relaxing = null;
    forgetWhatIsUnderThePointer();
    nameField.value = name.slice(0, NAME_UP_TO);
    $('edit-cloud').checked = edit.cloud;
    edit.active = true;
    const scene = sceneNow();
    page.opened(scene, unpaired ?? scene.unpaired);
    toolsBar.hidden = false;
    moleculeBar.hidden = false;
    svg.style.display = 'block';
    show();
  }

  // ---- out of the editor

  // The editor closes: its bars and its skeleton go. What the page shows next is up to the
  // way out.
  function close() {
    if (relaxing) {
      page.engine.relax('stop');
      relaxing = null;
    }
    edit.active = false;
    toolsBar.hidden = true;
    moleculeBar.hidden = true;
    svg.style.display = '';
    svg.textContent = '';
    canvas.classList.remove('editing-erase');
  }

  // "Cancel": nothing is kept.
  function cancel() {
    close();
    return page.closed();
  }

  // The molecule is made ready to leave: relaxed, unless it is already. Answers whether it
  // may leave now. It may not when it cannot be calculated, when the relaxation was
  // stopped, and when it came apart on the way: then the person has seen it and leaves by a
  // second press.
  async function readyToLeave() {
    if (relaxing) return false;
    if (!isRelaxed) {
      const relaxed = await relax();
      if (!relaxed.isFine || relaxed.cameApart) return false;
    }
    if (!page.electrons()) {
      page.setStatus('This structure cannot be calculated, so there is nothing to take out of the editor yet.', true);
      return false;
    }
    return true;
  }

  // The molecule as the library has molecules. key: what it is kept under; isOfTheShelf: it
  // is one of the person's own.
  function entryNow(key, isOfTheShelf) {
    molecule = E.centred(molecule);
    const scene = sceneNow();
    const entry = {
      key,
      name: nameField.value.trim() || page.formula(scene),
      charge: molecule.charge,
      // (written only where it is not what the count of the electrons gives)
      unpaired: page.unpaired() !== scene.unpaired ? page.unpaired() : undefined,
      elements: molecule.elements,
      xyz: molecule.positions.map((value) => Number((value * BOHR_ANGSTROM).toFixed(6))),
      optimized: true,
    };
    if (isOfTheShelf) {
      entry.group = SHELF_GROUP;
      entry.custom = true;
    }
    return entry;
  }

  // "Keep": relaxed, the molecule goes on the shelf, and the world has the screen again.
  async function keep() {
    if (relaxing) return;
    // One of the person's own that was opened and left as it was, name and all, is on the
    // shelf already: there is nothing to keep.
    const kept = shelfKey ? page.shelfMolecule(shelfKey) : null;
    const isAsKept = Boolean(kept) && !history.length && nameField.value.trim() === kept.name;
    if (isAsKept && page.electrons()) {
      await cancel();
      return;
    }
    if (!(await readyToLeave())) return;
    const entry = entryNow(shelfKey ?? `my-${Date.now().toString(36)}`, true);
    const isStored = keepOnShelf(entry);
    page.putOnShelf(entry);
    close();
    await page.closed();
    if (isStored) {
      page.setStatus(`“${entry.name}” is kept under “${SHELF_GROUP}”.`);
    } else {
      page.setStatus('The molecule is in the list, but the browser did not let it be stored: it will be gone after a reload.', true);
    }
  }

  // The molecule as it leaves for a world: it is no molecule of the list.
  let leftForAWorld = 0;
  function entryForAWorld() {
    leftForAWorld += 1;
    return entryNow(`edited-${leftForAWorld}`, false);
  }

  // "New world": relaxed, the molecule is the world, alone and at time zero.
  async function intoNewWorld() {
    if (!(await readyToLeave())) return;
    const entry = entryForAWorld();
    close();
    await page.newWorldOf(entry);
  }

  // "Add to world": relaxed, the molecule joins the world as it is now.
  async function intoTheWorld() {
    if (!(await readyToLeave())) return;
    const entry = entryForAWorld();
    close();
    await page.closed();
    const reply = await page.addToWorld(entry);
    if (reply.error) page.setStatus(reply.error, true);
  }

  // "Delete": the person's own molecule goes from the shelf. It asks once.
  function remove() {
    if (!shelfKey || relaxing) return;
    if (!deleteIsAsked) {
      deleteIsAsked = true;
      refreshBars();
      return;
    }
    removeFromShelf(shelfKey);
    page.takenOffShelf(shelfKey);
    cancel();
  }

  // ---- the skeleton: bonds as lines, atoms as discs (ui/skeleton.js)

  // Where the atoms are on the canvas as a camera sees them: [x, y, depth] of each.
  function pointsSeenBy(camera) {
    return molecule.elements.map((_, atom) => project(placeOf(atom), camera, canvas.clientWidth, canvas.clientHeight));
  }

  function discsSeenBy(camera, points) {
    return points.map(([, , depth], atom) => discOf(molecule.elements[atom], depth, camera.distance));
  }

  function draw(camera) {
    const points = pointsSeenBy(camera);
    const hotAtoms = new Set();
    if (hover.atom >= 0) hotAtoms.add(hover.atom);
    if (drag && drag.to >= 0) hotAtoms.add(drag.to);
    if (drag && drag.mode !== 'view' && drag.atom >= 0) hotAtoms.add(drag.atom);
    let rubber = null;
    if (drag?.mode === 'bond' && drag.cursor) {
      const end = drag.to >= 0 ? points[drag.to] : drag.cursor;
      rubber = { from: drag.atom, to: [end[0], end[1]] };
    }
    drawSkeleton(svg, {
      elements: molecule.elements,
      bonds: molecule.bonds,
      points,
      discs: discsSeenBy(camera, points),
      offset: [canvas.offsetLeft, canvas.offsetTop],
      hotAtoms,
      hotBond: hover.bond,
      rubber,
    });
  }

  // ---- the pointer: the editor's tool on the canvas (canvas-input.js), which the page hands
  // the pointer to while the editor is open

  const local = (event) => localIn(canvas, event);

  // What is under a place of the canvas (editor-pick.js). Nothing is, while a relaxation
  // moves the molecule.
  function under(x, y) {
    if (relaxing) return NOTHING_UNDER;
    const camera = page.camera();
    const points = pointsSeenBy(camera);
    return targetAt(points, discsSeenBy(camera, points), molecule.bonds, x, y);
  }

  function clickAtom(atom) {
    const was = molecule.elements[atom];
    if (tool === 'erase') {
      apply((m) => E.erase(m, atom));
      return;
    }
    if (tool !== 'draw') return;
    if (was === 'H') {
      if (element === 'H') return;
      // a hydrogen with one bond gives its place; a lone one, or one between two atoms, changes
      const hasOneBond = E.neighbours(molecule, atom).length === 1;
      apply((m) => (hasOneBond ? E.replaceHydrogen(m, atom, element) : E.setElement(m, atom, element)));
      return;
    }
    if (element === 'H') {
      apply((m) => E.addHydrogen(m, atom));
      return;
    }
    if (was === element) {
      page.setStatus(`This atom is ${element} already. Click one of its hydrogens to grow the molecule from it.`);
      return;
    }
    apply((m) => E.setElement(m, atom, element));
  }

  function clickBond(bond) {
    if (tool === 'draw') apply((m) => E.cycleBond(m, bond));
    if (tool === 'erase') apply((m) => E.removeBond(m, bond));
  }

  function down(event) {
    const [x, y] = local(event);
    const hit = under(x, y);
    drag = { x: event.clientX, y: event.clientY, moved: 0, mode: 'view', atom: hit.atom, bond: hit.bond, to: -1 };
    if (hit.atom >= 0 && tool === 'move') {
      drag.mode = 'move';
      drag.before = molecule;
      drag.depth = project(placeOf(hit.atom), page.camera(), canvas.clientWidth, canvas.clientHeight)[2];
    } else if (hit.atom >= 0 && tool === 'draw') {
      drag.mode = 'bond';
    }
    page.redraw({ cloud: false });
  }

  // With no button down: what is under the pointer is shown as taken hold of.
  function hoverAt(x, y) {
    const now = under(x, y);
    if (now.atom !== hover.atom || now.bond !== hover.bond) {
      hover = now;
      page.redraw({ cloud: false });
    }
    let cursor = '';
    const isOnSomething = now.atom >= 0 || now.bond >= 0;
    if (isOnSomething && tool !== 'move') cursor = 'pointer';
    if (now.atom >= 0 && tool === 'move') cursor = 'move';
    canvas.style.cursor = cursor;
  }

  function move(event) {
    const [x, y] = local(event);
    if (!drag) {
      hoverAt(x, y);
      return;
    }
    const dx = event.clientX - drag.x;
    const dy = event.clientY - drag.y;
    drag.x = event.clientX;
    drag.y = event.clientY;
    drag.moved += Math.abs(dx) + Math.abs(dy);
    if (drag.mode === 'move') {
      // the atom follows the pointer in the plane of the screen it was taken in
      const basis = cameraBasis(page.camera());
      const bohrPerPixel = drag.depth / ((2.3 * canvas.clientHeight) / 2);
      const by = [0, 1, 2].map((axis) => (basis.rt[axis] * dx - basis.up[axis] * dy) * bohrPerPixel);
      molecule = E.moveAtom(molecule, drag.atom, by);
      isRelaxed = false;
      page.show(sceneNow(), { follow: true });
    } else if (drag.mode === 'bond') {
      drag.cursor = [x, y];
      const hasLeftItsAtom = drag.moved > CLICK_MOVES_UNDER;
      drag.to = hasLeftItsAtom ? atomNear(pointsSeenBy(page.camera()), x, y, drag.atom) : -1;
    } else {
      page.turnView(dx, dy);
    }
    page.redraw({ cloud: drag.mode === 'view' });
  }

  // An atom that was moved is one step for undo.
  function keepTheMoveForUndo(released) {
    history.push(released.before);
    future = [];
  }

  function up(event) {
    const released = drag;
    drag = null;
    canvas.style.cursor = '';
    page.redraw({ cloud: false });
    if (!released) return;
    const wasMoved = released.mode === 'move' && released.before !== molecule;
    // (the pointer was taken away, not let go: what was begun is kept, and nothing is clicked)
    if (event.type !== 'pointerup') {
      if (wasMoved) {
        keepTheMoveForUndo(released);
        refreshBars();
      }
      return;
    }
    if (released.mode === 'move') {
      if (wasMoved) {
        keepTheMoveForUndo(released);
        molecule = E.centred(molecule);
        show(true);
      }
      return;
    }
    if (released.mode === 'bond' && released.to >= 0) {
      apply((m) => E.connect(m, released.atom, released.to));
      return;
    }
    if (released.moved >= CLICK_MOVES_UNDER) return;
    if (released.atom >= 0) {
      clickAtom(released.atom);
    } else if (released.bond >= 0) {
      clickBond(released.bond);
    } else if (tool === 'draw' && !relaxing) {
      const [x, y] = local(event);
      apply((m) => E.placeAtom(m, element, page.unproject(x, y, page.camera().distance)));
    }
  }

  edit.pointer = { down, move, up };
  edit.draw = draw;

  // ---- the controls of the bars

  // The element the Draw tool puts in.
  function pick(taken) {
    element = taken;
    tool = 'draw';
    refreshBars();
    if (edit.active) sayHint();
  }
  const elementPicker = createElementPicker(
    { row: $('edit-element'), dialog: $('elements'), table: $('element-table'), close: $('elements-close') },
    { picked: pick },
  );
  elementPicker.show(element);

  for (const button of $('edit-tool').children) {
    button.addEventListener('click', () => {
      tool = button.dataset.v;
      refreshBars();
      sayHint();
    });
  }
  $('edit-cloud').addEventListener('change', (event) => {
    edit.cloud = event.target.checked;
    page.redraw();
  });
  $('edit-undo').addEventListener('click', undo);
  $('edit-redo').addEventListener('click', redo);
  $('edit-relax').addEventListener('click', relax);
  $('edit-keep').addEventListener('click', keep);
  $('edit-new-world').addEventListener('click', intoNewWorld);
  $('edit-add').addEventListener('click', intoTheWorld);
  $('edit-cancel').addEventListener('click', cancel);
  $('edit-delete').addEventListener('click', remove);
  $('edit-charge').addEventListener('change', (event) => {
    const asked = Math.round(Number(event.target.value)) || 0;
    const charge = Math.max(-4, Math.min(4, asked));
    const isChanged = charge !== molecule.charge && apply((m) => ({ ...m, charge }));
    // (the field shows the charge the molecule has)
    if (!isChanged) refreshBars();
  });
  window.addEventListener('keydown', (event) => {
    if (!edit.active) return;
    if (!(event.ctrlKey || event.metaKey)) return;
    if (event.target.matches?.('input, textarea, select')) return;
    const key = event.key.toLowerCase();
    const isUndo = key === 'z' && !event.shiftKey;
    const isRedo = key === 'y' || (key === 'z' && event.shiftKey);
    if (!isUndo && !isRedo) return;
    event.preventDefault();
    if (isUndo) undo();
    else redo();
  });

  // The coordinates as text, out and in.
  const xyzWindow = createXyzWindow({
    text: () => E.toXYZ(molecule, nameField.value.trim() || page.formula(sceneNow())),
    replace(text) {
      const next = E.fromXYZ(text, molecule.charge);
      apply(() => next);
    },
  });
  $('edit-xyz').addEventListener('click', () => xyzWindow.open());

  // A molecule by its name or from SMILES (ui/find.js). On the page it opens in the editor;
  // in the editor it takes the place of the molecule there, and the window opens on the
  // SMILES of that one.
  const finder = createFinder({
    firstText() {
      if (!edit.active) return null;
      try {
        return { text: toSMILES(molecule), remark: '' };
      } catch (error) {
        return { text: '', remark: error.message };
      }
    },
    found(found, name, message) {
      news = `${message} It is relaxed before it leaves the editor.`;
      if (!edit.active) {
        enter({ molecule: found, name });
        return;
      }
      if (!nameField.value.trim()) nameField.value = name.slice(0, NAME_UP_TO);
      const isTaken = apply(() => found);
      if (!isTaken) news = null;
    },
  });
  $('find-open').addEventListener('click', () => finder.open());
  $('edit-smiles').addEventListener('click', () => finder.open());

  // for the page (enter) and the checks
  Object.assign(edit, {
    enter,
    cancel,
    keep,
    intoNewWorld,
    intoTheWorld,
    relax,
    undo,
    redo,
    search: finder.search,
    build: finder.build,
    molecule: () => molecule,
    tool(name, withElement) {
      if (withElement) pick(withElement);
      tool = name;
      refreshBars();
    },
    busy: () => Boolean(relaxing),
  });
  return edit;
}
