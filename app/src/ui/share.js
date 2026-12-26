// The "Share" panel of the top bar: the world as a link (share.js). The person chooses how
// much the link carries, sees how long each link would be, and copies one.
import { SHARED_KINDS, lengthSaid } from '../share.js';

// What each kind of link carries and what whoever opens it gets, under the choice.
const ABOUT = {
  view: 'Whoever opens it gets a new world of these atoms at time zero, looked at as you look at it. Its run is its own.',
  moment: 'Whoever opens it gets this world as it stands, moving as it moves, and lets it go on from here.',
  experiment: 'Whoever opens it gets the world at time zero, and its run goes the same way again: what was done later is done at its time.',
};

const NOTHING_UPLOADED = 'The numbers: characters in the link. All of the world is in the link itself, nothing is uploaded.';

// What the page does for the panel:
//   link(kind)    the link of this kind, of the world as it is at this moment: a promise of
//                 { link }, or of { error } with words for the person
// Returns { show }: the panel has opened, and says how long each link is now.
export function createSharePanel({ link }) {
  const $ = (id) => document.getElementById(id);
  const choices = [...document.querySelectorAll('input[name="shared"]')];
  const copyButton = $('share-copy');
  const field = $('share-link');
  const about = $('share-about');
  const said = $('share-said');
  // What cannot be shared now, by its kind: the words that say why.
  let refused = {};

  const choiceOf = (kind) => choices.find((choice) => choice.value === kind);
  const chosen = () => choices.find((choice) => choice.checked).value;

  function showChosen() {
    const kind = chosen();
    about.textContent = refused[kind] ?? ABOUT[kind];
    copyButton.disabled = Boolean(refused[kind]);
  }

  async function measure(kind) {
    const made = await link(kind);
    const choice = choiceOf(kind);
    const length = $(`share-length-${kind}`);
    if (made.error) {
      refused[kind] = made.error;
      choice.disabled = true;
      length.textContent = '';
      return;
    }
    choice.disabled = false;
    length.textContent = lengthSaid(made.link.length);
  }

  async function show() {
    refused = {};
    field.hidden = true;
    said.textContent = NOTHING_UPLOADED;
    for (const kind of SHARED_KINDS) {
      await measure(kind);
    }
    // A kind that cannot be shared now does not stay chosen while another can.
    const canBeShared = SHARED_KINDS.filter((kind) => !refused[kind]);
    if (refused[chosen()] && canBeShared.length) choiceOf(canBeShared[0]).checked = true;
    showChosen();
  }

  // The browser did not let the link into the clipboard: it is shown, to be copied by hand.
  function showToCopyByHand(text) {
    field.value = text;
    field.hidden = false;
    field.focus();
    field.select();
    said.textContent = 'The browser did not let the link be copied. It is in the field above: copy it from there.';
  }

  async function copy() {
    const made = await link(chosen());
    if (made.error) {
      said.textContent = made.error;
      return;
    }
    try {
      await navigator.clipboard.writeText(made.link);
    } catch {
      showToCopyByHand(made.link);
      return;
    }
    field.hidden = true;
    said.textContent = `Copied: a link of ${lengthSaid(made.link.length)} characters.`;
  }

  for (const choice of choices) {
    choice.addEventListener('change', showChosen);
  }
  copyButton.addEventListener('click', copy);

  return { show };
}
