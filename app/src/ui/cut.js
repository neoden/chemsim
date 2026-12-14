// The cut's panel: on or off, its depth, and what its face shows.
import { BOHR_ANGSTROM } from '../../engine/src/units.js';

// setCut(patch): changes the cut, kept inside its disc; limit(): how far the cut may go from
// the middle of the view, bohr (the radius of the disc of the scene). refresh() when the
// scene changes, since the depth is shown against its disc.
export function createCutPanel({ view, onView, setCut, limit }) {
  const $ = (id) => document.getElementById(id);
  function refresh() {
    const c = view.cut;
    $('cut-on').checked = c.on;
    $('cut-controls').hidden = !c.on;
    $('cut-depth').value = String(Math.round(c.depth / limit() * 80));
    const a = c.depth * BOHR_ANGSTROM;
    $('cut-depth-out').textContent = `${Math.abs(a) < 0.05 ? '0.0' : (a > 0 ? '+' : '−') + Math.abs(a).toFixed(1)} Å`;
    for (const b of $('cut-field').children) b.setAttribute('aria-pressed', String(b.dataset.v === c.field));
  }
  $('cut-on').addEventListener('change', (e) => setCut({ on: e.target.checked }));
  $('cut-depth').addEventListener('input', (e) => setCut({ depth: +e.target.value / 80 * limit() }));
  for (const b of $('cut-field').children) b.addEventListener('click', () => setCut({ field: b.dataset.v }));
  onView(['cut'], refresh);
  refresh();
  return { refresh };
}
