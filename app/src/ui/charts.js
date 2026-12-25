// The charts of the records (ui/records.js has their frame): the energies of the run and
// the spectrum of its vibrations, each drawn from the moments of the film while it is in
// sight. Before time has gone, and while there is nothing to draw yet, a chart says in a
// line what it will show.
import { drawEnergy, drawSpectrum, spectrumAt } from '../chart.js';
import { createSpectrum, measuresOf, WINDOWS_FS, WINDOW_AT_FIRST_FS } from '../spectrum.js';
import { timeText } from './format.js';

const SPECTRUM_BEFORE_TIME_GOES = 'The frequencies the atoms vibrate at are drawn here once time goes.';
const TOO_FEW_MOMENTS = 'The run is too fast for a spectrum: at this speed the film keeps too few of its steps. '
  + 'Slower, every step is kept.';

// Where the browser keeps how the spectrum is drawn: { scale, windowFs }.
const STORE = 'chemsim.spectrum';

// What the browser kept of how the spectrum is drawn, as far as it can be read: scale is
// 'linear' or 'log', windowFs one of WINDOWS_FS, and either is null when it was not kept.
function keptChoices() {
  const choices = { scale: null, windowFs: null };
  try {
    const kept = JSON.parse(localStorage.getItem(STORE)) ?? {};
    if (kept.scale === 'linear' || kept.scale === 'log') choices.scale = kept.scale;
    if (WINDOWS_FS.includes(kept.windowFs)) choices.windowFs = kept.windowFs;
  } catch {
    // nothing that can be read was kept
  }
  return choices;
}

function keepChoices(choices) {
  try {
    localStorage.setItem(STORE, JSON.stringify(choices));
  } catch {
    // a browser that keeps nothing: the spectrum is as at first the next time
  }
}

// records: the frame of the charts, which knows what is in sight (shows(name)).
// state: the world as the page has it; of it the settings of the thermostat are read.
// Returns draw(moments, lookedAt): moments are the ones to draw, { from, to, at(number) },
// as chart.js takes them, and lookedAt the time of the moment that is looked at, fs, or
// null for now; and clear(): there is no run, and nothing to draw.
export function createCharts({ records, state }) {
  const $ = (id) => document.getElementById(id);
  const spectrum = createSpectrum();
  // How the spectrum is drawn, as the browser kept it or as it is at first.
  //   scale      of the frequencies, 'linear' or 'log': at first as its button stands in
  //              the page
  //   windowFs   how long a window is, fs
  const kept = keptChoices();
  const scaleInThePage = $('spectrum-log').getAttribute('aria-pressed') === 'true' ? 'log' : 'linear';
  let scale = kept.scale ?? scaleInThePage;
  let windowFs = kept.windowFs ?? WINDOW_AT_FIRST_FS;
  $('spectrum-log').setAttribute('aria-pressed', String(scale === 'log'));
  // the lengths a window can have, each with how far apart it tells two frequencies
  for (const length of WINDOWS_FS) {
    const rowStep = Math.round(measuresOf(length).rowStep);
    $('spectrum-window').add(new Option(`${length} fs · ${rowStep} cm⁻¹`, length));
  }
  $('spectrum-window').value = windowFs;
  // What was drawn last, to draw it again when the scale changes.
  let lookedAtLast = null;
  // The moments drawn last, for what the pointer asks about them; null while there are none.
  let drawn = null;

  // A chart is its canvas or, while there is nothing to draw, a line of words.
  function showCanvas(canvasId, noteId, isThere) {
    $(canvasId).hidden = !isThere;
    $(noteId).hidden = isThere;
  }

  // What the spectrum warns of, in a few words over it: that a thermostat is on, which
  // blurs its lines, and that the newest stretch has no picture because the run has become
  // too fast for one. What to do about either is in the hint of the chart ("?").
  function warningOn(picture) {
    const warnings = [];
    if (state.settings.thermostat) warnings.push('thermostat on');
    const newest = picture.columns[picture.columns.length - 1];
    if (newest.strengths === null) warnings.push('now too fast');
    return warnings.join(' · ');
  }

  function drawTheSpectrum(moments, lookedAt) {
    const picture = spectrum.picture(moments, windowFs);
    if (picture.columns.length === 0) {
      const shortestFs = picture.measures.shortestFs;
      const gone = moments.at(moments.to - 1).time - moments.at(moments.from).time;
      const toGo = Math.max(1, Math.ceil(shortestFs - gone));
      $('spectrum-empty').textContent = `A spectrum takes ${shortestFs} fs of the run to begin with: ${toGo} fs to go.`;
      showCanvas('spectrum-chart', 'spectrum-empty', false);
      return;
    }
    const hasAPicture = picture.columns.some((column) => column.strengths !== null);
    if (!hasAPicture) {
      $('spectrum-empty').textContent = TOO_FEW_MOMENTS;
      showCanvas('spectrum-chart', 'spectrum-empty', false);
      return;
    }
    showCanvas('spectrum-chart', 'spectrum-empty', true);
    drawSpectrum($('spectrum-chart'), moments, picture, { lookedAt, warning: warningOn(picture), scale });
  }

  function draw(moments, lookedAt = null) {
    const hasGone = moments.to - moments.from > 1;
    drawn = hasGone ? moments : null;
    lookedAtLast = lookedAt;
    if (!hasGone) {
      clear();
      return;
    }
    if (records.shows('energy')) {
      showCanvas('md-chart', 'energy-empty', true);
      drawEnergy($('md-chart'), moments, lookedAt);
    }
    if (records.shows('spectrum')) drawTheSpectrum(moments, lookedAt);
  }

  function clear() {
    drawn = null;
    showCanvas('md-chart', 'energy-empty', false);
    $('spectrum-empty').textContent = SPECTRUM_BEFORE_TIME_GOES;
    showCanvas('spectrum-chart', 'spectrum-empty', false);
    $('spectrum-readout').hidden = true;
  }

  // Under the pointer on the spectrum: the frequency of the row and the time, said beside
  // the name of the chart.
  $('spectrum-chart').addEventListener('pointermove', (event) => {
    const box = event.currentTarget.getBoundingClientRect();
    const at = drawn ? spectrumAt(event.currentTarget, drawn, event.clientX - box.left, event.clientY - box.top, scale) : null;
    $('spectrum-readout').hidden = at === null;
    if (at === null) return;
    // The frequency of the row, which is not known closer than the rows are apart: said
    // to ten where they are far apart, to one where they are close.
    const rowStep = measuresOf(windowFs).rowStep;
    const ofTheRow = Math.round(at.wavenumber / rowStep) * rowStep;
    const saidTo = rowStep >= 20 ? 10 : 1;
    const rounded = Math.round(ofTheRow / saidTo) * saidTo;
    $('spectrum-readout').textContent = `${rounded} cm⁻¹ · ${timeText(at.time)}`;
  });
  $('spectrum-chart').addEventListener('pointerleave', () => {
    $('spectrum-readout').hidden = true;
  });

  // "Log": the frequencies on a logarithmic scale, or on an even one.
  $('spectrum-log').addEventListener('click', () => {
    scale = scale === 'log' ? 'linear' : 'log';
    $('spectrum-log').setAttribute('aria-pressed', String(scale === 'log'));
    keepChoices({ scale, windowFs });
    if (drawn) draw(drawn, lookedAtLast);
  });

  // The length of a window: the spectrum is worked out anew with it.
  $('spectrum-window').addEventListener('change', (event) => {
    windowFs = Number(event.target.value);
    keepChoices({ scale, windowFs });
    if (drawn) draw(drawn, lookedAtLast);
  });

  // "?": the hint of the spectrum, over the records. It closes when the button is pressed
  // again, on Escape, and on a press anywhere outside it.
  const helpButton = $('spectrum-help');
  const hint = $('spectrum-hint');
  function showHint(isShown) {
    hint.hidden = !isShown;
    helpButton.setAttribute('aria-expanded', String(isShown));
    if (!isShown) return;
    // no higher than the scene over the records: what does not fit is scrolled to
    const roomOverTheRecords = $('records').getBoundingClientRect().top - $('view').getBoundingClientRect().top;
    hint.style.maxHeight = `${Math.max(120, roomOverTheRecords - 12)}px`;
    hint.scrollTop = 0;
  }
  helpButton.addEventListener('click', () => showHint(hint.hidden));
  document.addEventListener('pointerdown', (event) => {
    const isOutside = !hint.contains(event.target) && !helpButton.contains(event.target);
    if (!hint.hidden && isOutside) showHint(false);
  }, true);
  document.addEventListener('keydown', (event) => {
    if (event.key !== 'Escape' || hint.hidden) return;
    showHint(false);
    helpButton.focus();
  });

  return { draw, clear };
}
