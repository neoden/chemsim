// The summary over the panels: the method and the energy at rest, or the time, temperature
// and energies of a run; the gap, what is in the scene, the unpaired electrons, the solvent.
import { frontier } from '../orbitals.js';
import { mediumLabel } from '../solvents.js';
import { HARTREE_EV } from '../../engine/src/units.js';
import { fmt } from './format.js';

// list: a <dl>. show({ result, md, formula, unpaired, solvent, method }): result, the orbitals
// (null when the scene could not be computed); md, the run once time has gone in it (null
// while the world stands at zero, and of a scene without a world); formula, what is in the
// scene; solvent, the medium it is in as the engine names it (null: vacuum, which is not
// shown); method, what it is computed with, as the engine names it.
export function createInfo(list) {
  function show({ result: r, md, formula, unpaired, solvent, method }) {
    const { homo, lumo } = r ? frontier(r) : { homo: -1, lumo: -1 };
    const rows = !r ? [['Method', method], ['Total energy', '—']] : md ? [
      ['Time', `${md.time.toFixed(md.time < 100 ? 1 : 0)} fs`],
      ['Temperature', `${md.temperature.toFixed(0)} K`],
      ['E potential', `${fmt(md.epot, 5)} Eh`],
      ['E kinetic', `${fmt(md.ekin, 5)} Eh`],
      ['E total', `${fmt(md.etot, 5)} Eh`],
      ['Steps per second', md.running && md.rate ? md.rate.toFixed(0) : '—'],
    ] : [
      ['Method', method],
      ['Total energy', `${fmt(r.energy, 5)} Eh`],
    ];
    if (homo >= 0 && lumo >= 0) rows.push(['HOMO–LUMO gap', `${fmt((r.eps[lumo] - r.eps[homo]) * HARTREE_EV, 2)} eV`]);
    if (!md && r) {
      rows.push(['Basis functions', String(r.nao)]);
      rows.push(['Calculation time', `${r.ms < 10 ? r.ms.toFixed(1) : r.ms.toFixed(0)} ms`]);
    }
    rows.push(['Now in the scene', formula]);
    if (unpaired) rows.push(['Unpaired e⁻', String(unpaired)]);
    if (solvent) rows.push(['Solvent', mediumLabel(solvent)]);
    list.textContent = '';
    for (const [k, v] of rows) {
      const dt = document.createElement('dt'), dd = document.createElement('dd');
      dt.textContent = k; dd.textContent = v;
      list.append(dt, dd);
    }
  }
  return { show };
}
