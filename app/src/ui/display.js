// What is drawn, in the bar over the scene: the orbital, the potential on the surface or the
// surfaces of equal potential; the value of those surfaces, the scale of the colours, the body,
// the wobble; and the legend under the picture for what is drawn.
import { espFull } from '../view.js';
import { HARTREE_EV } from '../../engine/src/units.js';

export function createDisplay({ view, set, onView }) {
  const $ = (id) => document.getElementById(id);
  function refresh() {
    const esp = view.mode === 'esp', equi = view.mode === 'equi';
    for (const b of $('view-mode').children) b.setAttribute('aria-pressed', String(b.dataset.v === view.mode));
    $('body').checked = view.body;
    $('body').disabled = esp || equi; // the surface of the cloud is drawn in place of the body
    $('wobble').checked = view.wobble;
    $('legend-orbital').hidden = esp || equi;
    $('legend-esp').hidden = !esp;
    $('legend-equi').hidden = !equi;
    $('equi-field').hidden = !equi;
    // the slider runs from 0.1 to 10 V, evenly in the logarithm
    const ev = view.equiVolts, shown = ev.toFixed(ev < 1 ? 2 : 1);
    $('equi-value').value = Math.round(50 * Math.log10(ev / 0.1));
    $('equi-out').textContent = `±${shown} V`;
    $('equi-neg').textContent = `−${shown} V`;
    $('equi-pos').textContent = `+${shown} V`;
    $('esp-range-field').hidden = !esp;
    for (const b of $('esp-range').children) b.setAttribute('aria-pressed', String(b.dataset.v === view.espRange));
    const volts = espFull(view) * HARTREE_EV;
    $('esp-min').textContent = `−${volts.toFixed(volts < 1 ? 2 : 1)} V`;
    $('esp-max').textContent = `+${volts.toFixed(volts < 1 ? 2 : 1)} V`;
  }
  // the camera stays where it is when the mode changes: the modes are compared at one zoom
  for (const b of $('view-mode').children) b.addEventListener('click', () => set({ mode: b.dataset.v }));
  $('equi-value').addEventListener('input', (e) => set({ equiVolts: 0.1 * 10 ** (+e.target.value / 50) }));
  for (const b of $('esp-range').children) b.addEventListener('click', () => set({ espRange: b.dataset.v }));
  $('body').addEventListener('change', (e) => set({ body: e.target.checked }));
  $('wobble').addEventListener('change', (e) => set({ wobble: e.target.checked }));
  onView(['mode', 'equiVolts', 'espRange', 'espScale', 'body', 'wobble'], refresh);
  refresh();
}
