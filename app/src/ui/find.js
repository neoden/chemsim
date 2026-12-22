// The window "Find or build a molecule": a compound by its name from PubChem, or a molecule
// built from its formula in SMILES. One window serves the page, where the molecule opens in
// the editor, and the editor, where it takes the place of the one being edited.
import { fromSMILES, isSMILES } from '../smiles.js';
import { findCompound } from '../pubchem.js';

// firstText(): what the field has when the window opens: { text, remark }, or null to
// leave the field as it is. found(molecule, name, message): a molecule was found or built
// (editor.js), with what to call it and what to say of where it came from; the window is
// closed by then.
// Returns open(), and for the checks search() and build().
export function createFinder({ firstText, found }) {
  const $ = (id) => document.getElementById(id);
  const dialog = $('find');
  const field = $('find-text');
  const report = $('find-problem');
  const buttonsThatAsk = [$('find-pubchem'), $('find-build')];
  // The question PubChem is being asked, while it is: it can be given up.
  let asking = null;

  // isFine: the words are no complaint.
  function tell(message, isFine = false) {
    report.textContent = message;
    report.classList.toggle('fine', isFine);
  }

  function open() {
    const first = firstText();
    if (first) {
      field.value = first.text;
      tell(first.remark, true);
    } else {
      tell('');
    }
    dialog.showModal();
    field.select();
  }

  function arrive(molecule, name, message) {
    dialog.close();
    found(molecule, name, message);
  }

  function build() {
    try {
      const molecule = fromSMILES(field.value.trim());
      arrive(molecule, '', 'Built from SMILES: a rough geometry.');
    } catch (error) {
      tell(error.message);
    }
  }

  async function search() {
    if (asking) return;
    asking = new AbortController();
    for (const button of buttonsThatAsk) button.disabled = true;
    tell('Asking PubChem…', true);
    try {
      const compound = await findCompound(field.value, { signal: asking.signal });
      const from = `${compound.name} from PubChem (CID ${compound.cid})`;
      if (compound.molecule) {
        arrive(compound.molecule, compound.name, `${from}, with the 3D structure kept there.`);
      } else if (compound.smiles) {
        const built = fromSMILES(compound.smiles);
        arrive(built, compound.name, `${from}. PubChem has no 3D structure for it, so a rough one was built from its SMILES, ${compound.smiles}.`);
      } else {
        tell(`PubChem has ${compound.name}, but no structure for it.`);
      }
    } catch (error) {
      if (error.name !== 'AbortError') tell(error.message);
    }
    asking = null;
    for (const button of buttonsThatAsk) button.disabled = false;
  }

  $('find-pubchem').addEventListener('click', search);
  $('find-build').addEventListener('click', build);
  $('find-close').addEventListener('click', () => dialog.close());
  dialog.addEventListener('close', () => asking?.abort());
  $('find-copy').addEventListener('click', async () => {
    try {
      await navigator.clipboard.writeText(field.value);
      tell('Copied.', true);
    } catch {
      field.select();
      tell('Select the text and copy it by hand.', true);
    }
  });
  // Enter: what reads as SMILES is built, anything else is a name to look up.
  field.addEventListener('keydown', (event) => {
    if (event.key !== 'Enter') return;
    event.preventDefault();
    if (!field.value.trim()) return;
    if (isSMILES(field.value)) build();
    else search();
  });

  return { open, search, build };
}
