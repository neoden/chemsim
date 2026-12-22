// The controls of the dynamics. In the top bar: start or pause, a step, reset, and the
// thermostat's temperature and the speed said in a word each. In the panel of the settings of
// the run: the temperature, the speed, the time step, coupling, electronic temperature, the
// solvent, the wall, the unpaired electrons. Under the scene: the plot of the energies. It
// shows the run and its settings and hands what the person changes to the page, which knows
// what that means for the run.
import { drawEnergy } from '../chart.js';
import { BOHR_ANGSTROM } from '../../engine/src/units.js';
import { SOLVENTS, mediumLabel } from '../solvents.js';
import { METHODS, methodNamed } from '../methods.js';

const speedFromSlider = (v) => (v >= 100 ? 0 : Math.round(2 * 10 ** (3 * v / 100))); // 2 … 2000 fs/s, then "max"
const sliderFromSpeed = (fs) => (fs <= 0 ? 100 : Math.round(100 * Math.log10(fs / 2) / 3));

// state: the world as the page has it (settings, md, molecule, unpaired). run: what the
// controls do: toggle() (start or pause), step(), reset(), set(key, value) for a setting of
// state.settings, wall(on), wallRadius(angstrom), unpaired(n), wallRadiusNow() (bohr, for the
// field).
// refresh() after the run or its settings change; chart(energies, lookedAt) with every frame,
// and when the moment that is looked at changes (energies: the moments to plot, as chart.js
// takes them; lookedAt: the time of the moment looked at, fs, or null for now).
export function createDynamicsPanel({ state, run }) {
  const $ = (id) => document.getElementById(id);
  // the media a scene can be in: vacuum first, then the solvents
  const VACUUM = '';
  $('md-solvent').add(new Option(mediumLabel(null), VACUUM));
  for (const solvent of SOLVENTS) {
    $('md-solvent').add(new Option(solvent.label, solvent.name));
  }
  // the methods a world can be computed with, each with what it is good and bad at
  for (const method of METHODS) {
    const option = new Option(method.name, method.name);
    option.title = method.about;
    $('md-method').add(option);
  }
  // The plot of the energies is there once time has gone; until then a line says so.
  function showChart(isThere) {
    $('md-chart').hidden = !isThere;
    $('records-empty').hidden = isThere;
  }

  function refresh() {
    const st = state.settings, md = state.md;
    const isRunning = Boolean(md?.running);
    // The button shows what a press will do: its icon follows aria-pressed (style.css).
    $('md-run').setAttribute('aria-label', isRunning ? 'Pause' : 'Start');
    $('md-run').setAttribute('aria-pressed', String(isRunning));
    $('md-reset').disabled = !md;
    if (!md) showChart(false);
    $('chip-temperature').textContent = st.thermostat ? `${st.temperature} K` : 'no thermostat';
    $('chip-speed').textContent = st.speed > 0 ? `${st.speed} fs/s` : 'max';
    $('md-temp').value = st.temperature;
    $('md-temp-out').textContent = `${st.temperature} K`;
    $('md-speed').value = sliderFromSpeed(st.speed);
    $('md-speed-out').textContent = st.speed > 0 ? `${st.speed} fs/s` : 'max';
    $('md-thermo').checked = st.thermostat;
    $('md-dt').value = st.dt; $('md-tau').value = st.tau; $('md-etemp').value = st.etemp;
    const method = methodNamed(st.method);
    $('md-method').value = method.name;
    $('md-method').title = method.about;
    // A method is chosen for a world: there is none in the molecule editor.
    $('md-method').disabled = !md;
    $('md-solvent').value = st.solvent ?? VACUUM;
    $('md-solvent').disabled = !method.hasSolvent;
    $('md-wall').checked = st.wall;
    $('md-wall-r').disabled = !st.wall;
    if (state.molecule) $('md-wall-r').value = (run.wallRadiusNow() * BOHR_ANGSTROM).toFixed(1);
    // unpaired electrons: only the values of the right parity make sense
    const pick = $('unpaired'), n = state.molecule?.electrons ?? 0;
    pick.textContent = '';
    for (let u = n % 2; u <= Math.min(n, 6); u += 2) pick.add(new Option(u === 0 ? '0 — all paired' : String(u), u));
    pick.value = state.unpaired;
  }

  $('md-run').addEventListener('click', () => run.toggle());
  $('md-step').addEventListener('click', () => run.step());
  $('md-reset').addEventListener('click', () => run.reset());
  // while a slider moves
  for (const [id, key, read] of [['md-thermo', 'thermostat', (t) => t.checked], ['md-speed', 'speed', (t) => speedFromSlider(+t.value)]]) {
    $(id).addEventListener('input', (e) => {
      const v = read(e.target);
      if (typeof v === 'number' && !Number.isFinite(v)) return;
      run.set(key, v);
    });
  }
  // The temperature changes the world, which is told once, when the slider is let go;
  // while it moves, the number beside it follows.
  $('md-temp').addEventListener('input', (event) => {
    $('md-temp-out').textContent = `${+event.target.value} K`;
  });
  $('md-temp').addEventListener('change', (event) => {
    const temperature = +event.target.value;
    if (Number.isFinite(temperature)) run.set('temperature', temperature);
  });
  // once a number is typed in, kept within its limits
  for (const [id, key, lo, hi] of [['md-dt', 'dt', 0.05, 2], ['md-tau', 'tau', 5, 5000], ['md-etemp', 'etemp', 0, 30000]]) {
    $(id).addEventListener('change', (e) => run.set(key, Math.max(lo, Math.min(hi, +e.target.value || state.settings[key]))));
  }
  $('md-method').addEventListener('change', (e) => run.set('method', e.target.value));
  $('md-solvent').addEventListener('change', (e) => {
    const chosen = e.target.value;
    run.set('solvent', chosen === VACUUM ? null : chosen);
  });
  $('md-wall').addEventListener('change', (e) => run.wall(e.target.checked));
  $('md-wall-r').addEventListener('change', (e) => {
    const v = +e.target.value;
    run.wallRadius(Number.isFinite(v) && v > 0 ? Math.min(30, v) : null);
  });
  $('unpaired').addEventListener('change', (e) => run.unpaired(+e.target.value));

  return {
    refresh,
    chart(energies, lookedAt = null) {
      const hasGone = energies.to - energies.from > 1;
      showChart(hasGone);
      if (hasGone) drawEnergy($('md-chart'), energies, lookedAt);
    },
  };
}
