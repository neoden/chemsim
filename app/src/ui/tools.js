// The tools at the left edge of the scene: what the pointer does in the picture. One is
// pressed. "Look" turns the view wherever the drag begins; "Carry" moves the molecule
// whose nucleus the drag begins on. The tool is a field of the page's view (view.js).
// The button that opens the molecule editor stands in the same column and is not one of
// these: the editor is a mode of the page with tools of its own.

// column: the element that holds the buttons; a tool is a button with data-tool="name".
export function createTools(column, { view, set, onView }) {
  const buttons = [...column.querySelectorAll('[data-tool]')];

  function refresh() {
    for (const button of buttons) {
      button.setAttribute('aria-pressed', String(button.dataset.tool === view.tool));
    }
  }

  for (const button of buttons) {
    button.addEventListener('click', () => set({ tool: button.dataset.tool }));
  }
  onView(['tool'], refresh);
  refresh();

  return {
    // The tools stand still while the molecule editor has the scene.
    lock(isLocked) {
      for (const button of buttons) {
        button.inert = isLocked;
      }
    },
  };
}
