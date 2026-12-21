// The panel of layers: what is drawn in the scene. One picture of the electrons (the cloud
// of a level, the potential on the surface, the surfaces of equal potential, or none), and
// what is drawn on top of it, each on or off (the body, the skeleton, the names and the
// charges of the atoms, the cut, the wall). The small settings of a layer stand under it. Also here: the wobble of the view,
// and the legend under the picture for what is drawn.
// The cut has a module of its own (cut.js); this one only counts it.
import { espFull } from '../view.js';
import { HARTREE_EV } from '../../engine/src/units.js';

// The slider of the surfaces of equal potential runs from 0.1 V to 10 V, evenly in the
// logarithm: 50 steps to a factor of ten.
const LOWEST_VOLTS = 0.1;
const STEPS_PER_TENFOLD = 50;

// A potential as the panel writes it: two decimals under one volt, one above.
function voltsText(volts) {
  return volts.toFixed(volts < 1 ? 2 : 1);
}

// view, set, onView: the page's view of the world (view.js).
export function createLayers({ view, set, onView }) {
  const $ = (id) => document.getElementById(id);
  const pictures = [...document.querySelectorAll('input[name="picture"]')];
  const rangeButtons = [...$('esp-range').children];

  function showPicture() {
    const isPotential = view.mode === 'esp';
    const isEquipotentials = view.mode === 'equi';
    for (const picture of pictures) {
      picture.checked = picture.value === view.mode;
    }
    $('esp-range-field').hidden = !isPotential;
    $('equi-field').hidden = !isEquipotentials;
    // Without a picture of the electrons the legend has the body alone to explain.
    $('legend-orbital').hidden = isPotential || isEquipotentials || (view.mode === 'none' && !view.body);
    $('legend-orbital').classList.toggle('no-cloud', view.mode === 'none');
    $('legend-esp').hidden = !isPotential;
    $('legend-equi').hidden = !isEquipotentials;
    // The surface of the cloud is drawn in place of the body.
    $('body').disabled = isPotential || isEquipotentials;
  }

  function showPotentialScale() {
    for (const button of rangeButtons) {
      button.setAttribute('aria-pressed', String(button.dataset.v === view.espRange));
    }
    const fullColourAt = voltsText(espFull(view) * HARTREE_EV);
    $('esp-min').textContent = `−${fullColourAt} V`;
    $('esp-max').textContent = `+${fullColourAt} V`;
  }

  function showEquipotentialValue() {
    const shown = voltsText(view.equiVolts);
    $('equi-value').value = Math.round(STEPS_PER_TENFOLD * Math.log10(view.equiVolts / LOWEST_VOLTS));
    $('equi-out').textContent = `±${shown} V`;
    $('equi-neg').textContent = `−${shown} V`;
    $('equi-pos').textContent = `+${shown} V`;
  }

  // The number on the button of the panel: how many things are drawn on top of the
  // electrons.
  function showCount() {
    const onTop = [view.body, view.skeleton, view.names, view.charges, view.cut.on, view.wallRing];
    const count = onTop.filter((isOn) => isOn).length;
    $('layers-count').textContent = String(count);
  }

  function refresh() {
    showPicture();
    showPotentialScale();
    showEquipotentialValue();
    $('body').checked = view.body;
    $('names').checked = view.names;
    $('skeleton-on').checked = view.skeleton;
    $('charges').checked = view.charges;
    $('wall-ring-on').checked = view.wallRing;
    $('wobble').checked = view.wobble;
    showCount();
  }

  // The camera stays where it is when the picture changes: the pictures are compared at
  // one zoom.
  for (const picture of pictures) {
    picture.addEventListener('change', () => set({ mode: picture.value }));
  }
  for (const button of rangeButtons) {
    button.addEventListener('click', () => set({ espRange: button.dataset.v }));
  }
  $('equi-value').addEventListener('input', (event) => {
    const steps = Number(event.target.value);
    set({ equiVolts: LOWEST_VOLTS * 10 ** (steps / STEPS_PER_TENFOLD) });
  });
  $('body').addEventListener('change', (event) => set({ body: event.target.checked }));
  $('names').addEventListener('change', (event) => set({ names: event.target.checked }));
  $('skeleton-on').addEventListener('change', (event) => set({ skeleton: event.target.checked }));
  $('charges').addEventListener('change', (event) => set({ charges: event.target.checked }));
  $('wall-ring-on').addEventListener('change', (event) => set({ wallRing: event.target.checked }));
  $('wobble').addEventListener('change', (event) => set({ wobble: event.target.checked }));

  onView(['mode', 'equiVolts', 'espRange', 'espScale', 'body', 'skeleton', 'names', 'charges', 'wallRing', 'wobble', 'cut'], refresh);
  refresh();
}
