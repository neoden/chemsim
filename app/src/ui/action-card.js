// The card of an action the person is about to do: what will be done, to what, with what
// numbers, and the buttons "Do" and "Cancel". It stands where the agent's card stands, in
// the upper right corner of the scene, with a blue frame.
//
// The card knows no action: the page gives it a form (main.js makes it from the engine's
// description of the action, actions.js).
//
// open(form):
//   form.when            the time of the world, as text
//   form.takes           what the action is done to: [{ label, names, chosen }], one row
//                        for each thing it takes; a row with one name is not shown: the
//                        title says it
//   form.fields          the numbers: [{ name, label, about, unit, kind, optional }];
//                        kind: 'amount', 'whole' or 'yes_no'
//   form.title(chosen)   what will be done, with what is chosen now
//   form.first(chosen)   resolves with what the fields have before the person writes:
//                        { name: text }. Asked again when what is chosen changes, for the
//                        fields the person has not written in
//   form.hints(chosen, texts)   what is said under the fields: { name: text }
//   form.point(chosen)   the atoms that are chosen now, to be shown in the scene
//   form.do(chosen, texts)      does it. Resolves with null when it is done, or with
//                        { field (a name, or null), text }: why it was not
//   form.closed()        the card was closed, whichever way
export function createActionCard(box) {
  let open = null;

  function close() {
    if (!open) return;
    const form = open.form;
    open = null;
    box.hidden = true;
    box.textContent = '';
    form.closed();
  }

  function element(tag, className, text = '') {
    const made = document.createElement(tag);
    if (className) made.className = className;
    made.textContent = text;
    return made;
  }

  function show(form) {
    close();
    const chosen = form.takes.map((take) => take.chosen);
    const inputs = new Map();
    const hints = new Map();
    // the fields the person has written in themselves: they keep what they have
    const written = new Set();
    const state = { form, chosen };
    open = state;
    // the lists of the rows of what the action takes, by their places
    const selects = [];

    const title = element('p', 'title');
    const when = element('p', 'when', `You are about to · ${form.when}`);
    const problem = element('p', 'problem');
    problem.setAttribute('role', 'status');
    const doButton = element('button', 'yes', 'Do');
    doButton.type = 'submit';
    const cancelButton = element('button', '', 'Cancel');
    cancelButton.type = 'button';
    const buttons = element('div', 'buttons');
    buttons.append(doButton, cancelButton);

    const textsNow = () => {
      const texts = {};
      for (const [name, input] of inputs) {
        texts[name] = input.type === 'checkbox' ? (input.checked ? 'yes' : '') : input.value;
      }
      return texts;
    };

    function sayHints() {
      const said = form.hints(chosen, textsNow());
      for (const [name, line] of hints) {
        line.textContent = said[name] ?? '';
        line.hidden = !line.textContent;
      }
    }

    // What the fields have at first, for what is chosen now. The first number stands
    // selected, to be written over.
    let wasFilled = false;
    async function fill() {
      const first = await form.first([...chosen]);
      if (open !== state) return;
      for (const [name, input] of inputs) {
        if (written.has(name) || first[name] === undefined) continue;
        if (input.type === 'checkbox') input.checked = first[name] === 'yes';
        else input.value = first[name];
      }
      sayHints();
      if (!wasFilled && document.activeElement?.type === 'text' && box.contains(document.activeElement)) {
        document.activeElement.select();
      }
      wasFilled = true;
    }

    function chosenChanged() {
      title.textContent = form.title(chosen);
      form.point(chosen);
      problem.textContent = '';
      fill();
    }

    const body = element('form', 'fields');
    body.noValidate = true;
    form.takes.forEach((take, index) => {
      if (take.names.length < 2) return;
      const row = element('label', 'field');
      const select = document.createElement('select');
      take.names.forEach((name, place) => select.add(new Option(name, String(place))));
      select.value = String(take.chosen);
      select.addEventListener('change', () => {
        const before = chosen[index];
        chosen[index] = Number(select.value);
        // Two things an action takes are never the same one: the other takes what this had.
        form.takes.forEach((other, otherIndex) => {
          const isTheSameList = otherIndex !== index && other.names === take.names;
          if (isTheSameList && chosen[otherIndex] === chosen[index]) {
            chosen[otherIndex] = before;
            selects[otherIndex].value = String(before);
          }
        });
        chosenChanged();
      });
      selects[index] = select;
      row.append(element('span', '', take.label), select);
      body.append(row);
    });

    for (const field of form.fields) {
      const row = element('label', field.kind === 'yes_no' ? 'field check' : 'field');
      row.title = field.about;
      const input = document.createElement('input');
      if (field.kind === 'yes_no') {
        input.type = 'checkbox';
        row.append(input, element('span', '', field.label));
      } else {
        input.type = 'text';
        input.inputMode = field.kind === 'whole' ? 'numeric' : 'decimal';
        input.autocomplete = 'off';
        if (field.optional) input.placeholder = '—';
        row.append(element('span', '', field.label), input, element('em', '', field.unit ?? ''));
      }
      input.addEventListener('input', () => {
        written.add(field.name);
        problem.textContent = '';
        input.classList.remove('wrong');
        sayHints();
      });
      inputs.set(field.name, input);
      body.append(row);
      const hint = element('p', 'hint');
      hint.hidden = true;
      hints.set(field.name, hint);
      body.append(hint);
    }
    body.append(problem, buttons);

    body.addEventListener('submit', async (event) => {
      event.preventDefault();
      if (doButton.disabled) return;
      doButton.disabled = true;
      problem.textContent = '';
      const failed = await form.do([...chosen], textsNow());
      if (open !== state) return;
      doButton.disabled = false;
      if (!failed) {
        close();
        return;
      }
      problem.textContent = failed.text;
      const input = failed.field ? inputs.get(failed.field) : null;
      if (input) {
        input.classList.add('wrong');
        input.focus();
      }
    });
    cancelButton.addEventListener('click', close);

    box.textContent = '';
    box.append(when, title, body);
    box.hidden = false;
    chosenChanged();
    const firstInput = body.querySelector('input[type="text"]');
    (firstInput ?? doButton).focus();
  }

  box.addEventListener('keydown', (event) => {
    if (event.key === 'Escape') close();
  });

  return { open: show, close, isOpen: () => open !== null };
}
