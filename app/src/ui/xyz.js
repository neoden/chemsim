// The window "Coordinates (XYZ)" of the molecule editor: the molecule as text, which can be
// copied out, or changed and put back in the place of the molecule.

// text(): the molecule as XYZ text. replace(text): puts the molecule of this text in its
// place; throws an Error with words for the person if the text is no geometry.
// Returns open().
export function createXyzWindow({ text, replace }) {
  const $ = (id) => document.getElementById(id);
  const dialog = $('xyz');
  const field = $('xyz-text');
  const problem = $('xyz-problem');

  function open() {
    field.value = text();
    problem.textContent = '';
    dialog.showModal();
  }

  $('xyz-copy').addEventListener('click', async () => {
    try {
      await navigator.clipboard.writeText(field.value);
      problem.textContent = 'Copied.';
    } catch {
      field.select();
      problem.textContent = 'Select the text and copy it by hand.';
    }
  });
  $('xyz-close').addEventListener('click', () => dialog.close());
  $('xyz-apply').addEventListener('click', () => {
    try {
      replace(field.value);
      dialog.close();
    } catch (error) {
      problem.textContent = error.message;
    }
  });

  return { open };
}
