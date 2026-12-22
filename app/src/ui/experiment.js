// The "Experiment" tab of the left panel: what the world is an experiment of. Of a saved
// experiment: what was saved, and the way to have its run again.
import { timeText } from './format.js';

function heading(text) {
  const span = document.createElement('span');
  span.className = 'heading';
  span.textContent = text;
  return span;
}

// A part of the text under its heading.
function section(title, text) {
  const part = document.createElement('section');
  const words = document.createElement('span');
  words.textContent = text;
  part.append(heading(title), words);
  return part;
}

function counted(count, one, several) {
  return `${count} ${count === 1 ? one : several}`;
}

// What a saved experiment holds, in a sentence. about: as saved.js tells of one.
function heldSaid(about) {
  const parts = [];
  if (about.actions === 0) {
    parts.push('Nothing done to the world it began with');
  } else if (about.later === 0) {
    parts.push(`${counted(about.actions, 'action', 'actions')} at time zero`);
  } else {
    parts.push(`${counted(about.actions, 'action', 'actions')}, ${about.later} after time zero`);
  }
  if (about.notes) parts.push(counted(about.notes, 'note', 'notes'));
  if (about.lengthFs !== null) parts.push(`a run of ${timeText(about.lengthFs)}`);
  return `${parts.join(' · ')}.`;
}

// Who saved it and when, or '' if the experiment does not say.
function savedSaid(about) {
  if (!about.saved) return '';
  const when = new Date(about.saved);
  if (Number.isNaN(when.getTime())) return '';
  const who = about.by === 'agent' ? 'by the agent' : 'by you';
  const day = when.toLocaleDateString(undefined, { year: 'numeric', month: 'short', day: 'numeric' });
  return `Saved ${who}, ${day}.`;
}

// pane: the element of the tab.
// showNone(): the world is no saved experiment. showSaved(about, again): a saved
// experiment, as saved.js tells of one; again(): opens it once more.
export function createExperimentTab(pane) {
  function begin(titleText) {
    pane.textContent = '';
    const title = document.createElement('h2');
    title.textContent = titleText;
    pane.append(title);
  }

  function note(text) {
    const words = document.createElement('p');
    words.className = 'note';
    words.textContent = text;
    pane.append(words);
  }

  function showNone() {
    begin('Untitled experiment');
    note('The world is what you put in it. “Save” in the top bar keeps it as an experiment; the saved ones and the molecules are under the title.');
  }

  function showSaved(about, again) {
    begin(about.name);
    const said = savedSaid(about);
    if (said) note(said);
    pane.append(section('Holds', heldSaid(about)));
    const button = document.createElement('button');
    button.type = 'button';
    button.id = 'saved-again';
    button.textContent = 'Start again';
    button.title = 'The saved experiment from time zero once more, with everything that was done later ahead';
    button.addEventListener('click', again);
    pane.append(button);
    note('Its run goes the same way again: what was done after time zero is done at its time as the world goes on. “Reset” in the top bar goes back to how the world was set up and leaves the later actions out.');
  }

  showNone();
  return { showNone, showSaved };
}
