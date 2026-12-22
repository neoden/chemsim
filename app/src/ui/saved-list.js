// The saved experiments in the panel under the title of the top bar: the list, and what is
// done with the one that is chosen in it. "Open", "Export" (a file goes out), "Delete"
// (asks once) and "Import…" (a file comes in).

// How long "Delete" waits for the second press, ms.
const ASKS_FOR = 4000;

// Hands a text to the person as a file of this name.
function download(fileName, text) {
  const link = document.createElement('a');
  const address = URL.createObjectURL(new Blob([text], { type: 'application/json' }));
  link.href = address;
  link.download = fileName;
  document.body.append(link);
  link.click();
  link.remove();
  URL.revokeObjectURL(address);
}

// What the page does for the list:
//   open(id)          opens the saved experiment
//   file(id)          its file, { name, text }
//   remove(id)        takes it out of the browser
//   taken(text, name) a file came in: its text and its name
// Returns show(all, chosen): writes the list. all: [{ id, text }], what each is listed as;
// chosen: the id of the one to stand chosen, or null to leave the choice as it is.
export function createSavedList({ open, file, remove, taken }) {
  const $ = (id) => document.getElementById(id);
  const list = $('saved');
  const deleteButton = $('saved-delete');
  const picker = $('saved-file');
  const forOne = [$('saved-open'), $('saved-export'), deleteButton];
  // "Delete" was pressed once and asks: the timer that takes the question back, or null.
  let asking = null;

  function stopAsking() {
    if (asking !== null) clearTimeout(asking);
    asking = null;
    deleteButton.textContent = 'Delete';
  }

  function show(all, chosen = null) {
    const before = chosen ?? list.value;
    list.textContent = '';
    for (const one of all) {
      const option = document.createElement('option');
      option.value = one.id;
      option.textContent = one.text;
      list.append(option);
    }
    if (!all.length) {
      const none = document.createElement('option');
      none.value = '';
      none.textContent = 'None yet';
      list.append(none);
    }
    const isListed = all.some((one) => one.id === before);
    if (isListed) list.value = before;
    for (const button of forOne) {
      button.disabled = all.length === 0;
    }
    stopAsking();
  }

  list.addEventListener('change', stopAsking);
  $('saved-open').addEventListener('click', () => open(list.value));
  $('saved-export').addEventListener('click', () => {
    const out = file(list.value);
    if (out) download(out.name, out.text);
  });
  deleteButton.addEventListener('click', () => {
    if (asking === null) {
      deleteButton.textContent = 'Really?';
      asking = setTimeout(stopAsking, ASKS_FOR);
      return;
    }
    stopAsking();
    remove(list.value);
  });
  $('saved-import').addEventListener('click', () => picker.click());
  picker.addEventListener('change', async () => {
    const chosenFile = picker.files[0];
    // (the same file can be chosen again)
    picker.value = '';
    if (!chosenFile) return;
    taken(await chosenFile.text(), chosenFile.name);
  });

  return { show };
}
