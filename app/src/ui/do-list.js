// "Do… ▾" in the "Selected" block: the list of what can be done with what is selected. The
// button opens it; a row chosen closes it and is told to the page.
//
// button: the "Do…" button. menu: the element of the list, which stands under the button.
//   choose(index)    the person took the row at this place of the list
//   point(atoms)     the pointer is on a row: the atoms it would be done to, by their ids;
//                    null when it has left
// show(rows, why):
//   rows   [{ text, doneTo, hint, atoms }]: what the list has now; text: the action, with
//          "…" when it asks for numbers first; doneTo: what it is done to, in a word
//   why    null, or why nothing can be done now: the button stands still and says so
export function createDoList(button, menu, { choose, point }) {
  let rows = [];

  function close() {
    if (menu.hidden) return;
    menu.hidden = true;
    button.setAttribute('aria-expanded', 'false');
    point(null);
  }

  function open() {
    menu.textContent = '';
    rows.forEach((row, index) => {
      const item = document.createElement('button');
      item.type = 'button';
      item.setAttribute('role', 'menuitem');
      item.title = row.hint;
      if (row.isApart) item.className = 'apart';
      const text = document.createElement('span');
      text.textContent = row.text;
      const doneTo = document.createElement('span');
      doneTo.className = 'done-to';
      doneTo.textContent = row.doneTo;
      item.append(text, doneTo);
      item.addEventListener('click', () => {
        close();
        choose(index);
      });
      item.addEventListener('pointerenter', () => point(row.atoms));
      item.addEventListener('pointerleave', () => point(null));
      item.addEventListener('focus', () => point(row.atoms));
      menu.append(item);
    });
    menu.hidden = false;
    button.setAttribute('aria-expanded', 'true');
    menu.querySelector('button')?.focus();
  }

  button.addEventListener('click', () => {
    if (menu.hidden) open();
    else close();
  });
  // A press anywhere else, or Escape, closes the list.
  document.addEventListener('pointerdown', (event) => {
    if (menu.hidden) return;
    if (menu.contains(event.target) || button.contains(event.target)) return;
    close();
  });
  menu.addEventListener('keydown', (event) => {
    if (event.key === 'Escape') {
      close();
      button.focus();
      return;
    }
    // the arrows go along the rows
    const step = { ArrowDown: 1, ArrowUp: -1 }[event.key];
    if (!step) return;
    event.preventDefault();
    const items = [...menu.querySelectorAll('button')];
    const next = items.indexOf(document.activeElement) + step;
    items[(next + items.length) % items.length].focus();
  });

  const OWN_TITLE = 'What can be done with what is selected';

  function show(nextRows, why = null) {
    rows = nextRows;
    button.disabled = why !== null || rows.length === 0;
    button.title = why ?? (rows.length ? OWN_TITLE : 'Nothing can be done with this');
    if (button.disabled) close();
  }

  return { show, close };
}
