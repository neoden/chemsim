// The frame of the page: the parts that would stand the same around any world. The panels
// that open under the buttons of the top bar, the left panel with its tabs, the records
// under the scene and how they fold. Nothing here knows what is in the world.

// How far under its button a panel opens, and how close to the edge of the window it may
// come, px.
const GAP_UNDER_BUTTON = 6;
const GAP_AT_EDGE = 8;

// The panels of the top bar. One is open at a time. A panel closes on a click outside it,
// on Escape, when its button is pressed again, and when another panel opens.
// bar: the top bar, in which the panels are placed; changed(): called after a panel has
// opened or closed.
function createPopovers(bar, changed) {
  const popovers = [];
  let open = null;

  // Puts the panel under its button: its left edge at the left edge of the button, moved
  // left as far as it takes to stay in the window.
  function place(popover) {
    const barBox = bar.getBoundingClientRect();
    const buttonBox = popover.button.getBoundingClientRect();
    const farthestLeft = barBox.width - popover.panel.offsetWidth - GAP_AT_EDGE;
    const underButton = buttonBox.left - barBox.left;
    const left = Math.max(GAP_AT_EDGE, Math.min(underButton, farthestLeft));
    popover.panel.style.left = `${left}px`;
    popover.panel.style.top = `${buttonBox.bottom - barBox.top + GAP_UNDER_BUTTON}px`;
  }

  function close() {
    if (!open) return;
    open.panel.hidden = true;
    open.button.setAttribute('aria-expanded', 'false');
    open = null;
    changed();
  }

  function show(popover) {
    close();
    open = popover;
    popover.panel.hidden = false;
    popover.button.setAttribute('aria-expanded', 'true');
    place(popover);
    changed();
  }

  function toggle(popover) {
    if (open === popover) {
      close();
    } else {
      show(popover);
    }
  }

  // name: what the page calls the panel; button: opens and closes it, and the panel stands
  // under it; others: more buttons that open and close the same panel.
  function add(name, button, panel, others = []) {
    const popover = { name, button, panel, buttons: [button, ...others] };
    popovers.push(popover);
    for (const one of popover.buttons) {
      one.addEventListener('click', () => toggle(popover));
    }
  }

  function isPartOfOpen(element) {
    if (open.panel.contains(element)) return true;
    return open.buttons.some((button) => button.contains(element));
  }

  // Before anything else hears of the press: the scene takes hold of the pointer.
  document.addEventListener('pointerdown', (event) => {
    if (open && !isPartOfOpen(event.target)) close();
  }, true);

  document.addEventListener('keydown', (event) => {
    if (event.key !== 'Escape' || !open) return;
    const button = open.button;
    close();
    button.focus();
  });

  window.addEventListener('resize', () => {
    if (open) place(open);
  });

  return {
    add,
    close,
    isOpen: (name) => open?.name === name,
  };
}

// The left panel: a button of the top bar shows and hides it; one of its tabs is in sight.
// A tab is a button with data-tab="name"; what it shows is the element #tab-name.
// changed(): called after the panel was opened or closed or another tab came into sight.
function createLeftPanel(panel, toggleButton, changed) {
  const tabs = [...panel.querySelectorAll('[data-tab]')];
  let tabInSight = tabs.find((tab) => tab.getAttribute('aria-selected') === 'true').dataset.tab;

  function showTab(name) {
    tabInSight = name;
    for (const tab of tabs) {
      const isIt = tab.dataset.tab === name;
      tab.setAttribute('aria-selected', String(isIt));
      document.getElementById(`tab-${tab.dataset.tab}`).hidden = !isIt;
    }
    changed();
  }

  function setOpen(isOpen) {
    panel.hidden = !isOpen;
    toggleButton.setAttribute('aria-expanded', String(isOpen));
    changed();
  }

  toggleButton.addEventListener('click', () => setOpen(panel.hidden));
  for (const tab of tabs) {
    tab.addEventListener('click', () => showTab(tab.dataset.tab));
  }

  return {
    // Opens the panel on this tab.
    open(name) {
      showTab(name);
      setOpen(true);
    },
    // Whether this tab is what a person sees now.
    shows: (name) => !panel.hidden && tabInSight === name,
  };
}

// The records under the scene fold to their heading alone, to give the scene the room.
function createRecords(section, body, toggleButton) {
  toggleButton.addEventListener('click', () => {
    const isFolded = !body.hidden;
    body.hidden = isFolded;
    section.classList.toggle('folded', isFolded);
    toggleButton.setAttribute('aria-expanded', String(!isFolded));
  });
}

// popoverChanged(): a panel of the top bar has opened or closed. leftChanged(): the left
// panel was opened or closed, or shows another tab.
// Returns popovers (add, close, isOpen) and left (open(tab), shows(tab)).
export function createFrame({ popoverChanged, leftChanged }) {
  const $ = (id) => document.getElementById(id);
  const popovers = createPopovers($('top'), popoverChanged);
  const left = createLeftPanel($('left'), $('left-toggle'), leftChanged);
  createRecords($('records'), $('records-body'), $('records-toggle'));
  return { popovers, left };
}
