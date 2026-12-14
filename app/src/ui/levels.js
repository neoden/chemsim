// The energy levels: one button per orbital, highest first, with its energy and occupation;
// the orbital drawn is the pressed one. A click, or the arrow keys inside the list, draws
// another.
import { frontier } from '../orbitals.js';
import { HARTREE_EV } from '../../engine/src/units.js';
import { fmt } from './format.js';

// alpha: occupation by spin-up electrons alone, when the engine reports it
function occupationMark(occ, alpha) {
  if (occ > 1.999) return '●●';
  if (occ < 0.001) return '○○';
  if (Math.abs(occ - 1) < 0.005 && alpha > 0.995) return '↑○'; // one electron, unpaired
  return occ.toFixed(2); // fractional occupations are shown as they are
}

// box: the list's element; view, onView, select(m): the page's view (view.js) and how to draw
// orbital m. build(result) for a new set of orbitals, update(result) for the same ones with
// new numbers (every frame of the dynamics), clear() when there are none.
export function createLevels(box, { view, onView, select }) {
  let result = null;
  const tag = (r, m, { homo, lumo }) => (m === homo ? 'HOMO ' : m === lumo ? 'LUMO ' : '') + occupationMark(r.occ[m], r.occAlpha?.[m]);
  function mark() {
    for (const b of box.children) b.setAttribute('aria-pressed', String(+b.dataset.orbital === view.orbital));
  }
  function build(r) {
    result = r;
    const fr = frontier(r);
    box.textContent = '';
    for (let m = r.nmo - 1; m >= 0; m--) {
      const b = document.createElement('button');
      b.type = 'button';
      b.dataset.orbital = m;
      const e = document.createElement('span'), t = document.createElement('span');
      e.textContent = `${fmt(r.eps[m] * HARTREE_EV, 2)} eV`;
      t.className = 'tag';
      t.textContent = tag(r, m, fr);
      b.append(e, t);
      b.addEventListener('click', () => select(m));
      box.appendChild(b);
    }
    mark();
    box.querySelector('[aria-pressed="true"]')?.scrollIntoView({ block: 'center' });
  }
  function update(r) {
    if (box.children.length !== r.nmo) return build(r);
    result = r;
    const fr = frontier(r);
    for (const b of box.children) {
      const m = +b.dataset.orbital;
      b.firstChild.textContent = `${fmt(r.eps[m] * HARTREE_EV, 2)} eV`;
      b.lastChild.textContent = tag(r, m, fr);
    }
    mark();
  }
  onView(['orbital'], mark);
  window.addEventListener('keydown', (e) => {
    if (!result || (e.key !== 'ArrowUp' && e.key !== 'ArrowDown') || !box.contains(document.activeElement)) return;
    e.preventDefault();
    const m = Math.max(0, Math.min(result.nmo - 1, view.orbital + (e.key === 'ArrowUp' ? 1 : -1)));
    select(m);
    box.querySelector(`[data-orbital="${m}"]`)?.focus();
  });
  return { build, update, clear() { result = null; box.textContent = ''; } };
}
