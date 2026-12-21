// The "Experiment" tab of the left panel: what the loaded experiment is about. For now it
// carries the text the page's ready-made experiments have: what to do, and what should
// happen.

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

// pane: the element of the tab. show(experiment): an entry of experiments.js, or null
// when the scene was put together by hand.
export function createExperimentTab(pane) {
  function show(experiment) {
    pane.textContent = '';
    const title = document.createElement('h2');
    pane.append(title);
    if (!experiment) {
      title.textContent = 'Untitled experiment';
      const note = document.createElement('p');
      note.className = 'note';
      note.textContent = 'No ready-made experiment is loaded: the scene is what you put in it. The experiments and the molecules are under the title in the top bar.';
      pane.append(note);
      return;
    }
    title.textContent = experiment.title;
    pane.append(section('What to do', experiment.pull ?? experiment.todo));
    pane.append(section('What should happen', experiment.expect));
  }

  show(null);
  return { show };
}
