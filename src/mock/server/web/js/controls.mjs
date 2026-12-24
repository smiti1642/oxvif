// The pieces that the pages are made of: boxes that edit one value of the
// draft, and the lines, panels and tables that hold them.
//
// A box writes into the object it was made for when the person changes it. It
// tells nobody: its `input` and `change` events rise to the page, which takes
// them as "the draft may have changed". A box whose text is no value for the
// state gets the class `invalid`, and says why in its tooltip.

import { h } from './dom.mjs';
import { read, write } from './path.mjs';
import { equal } from './patch.mjs';

/** What marks a box whose text cannot be saved. */
export const INVALID = 'invalid';

const SECOND_MS = 1000;

let fields = 0;

/**
 * Typing fires `input`; autofill and some tools fire only `change`.
 * @param {HTMLElement} element
 * @param {() => void} handler
 */
function onEdit(element, handler) {
  element.addEventListener('input', handler);
  element.addEventListener('change', handler);
}

/**
 * A box for text.
 * @param {object} root
 * @param {string} path
 * @param {{ type?: 'text' | 'password', placeholder?: string }} [options]
 */
export function text(root, path, { type = 'text', placeholder } = {}) {
  const element = h('input', {
    class: 'input',
    type,
    placeholder,
    // Keeps a password that the browser has saved for this address out of the mock.
    autocomplete: type === 'password' ? 'new-password' : 'off',
    spellcheck: 'false',
  });
  element.value = String(read(root, path) ?? '');
  onEdit(element, () => write(root, path, element.value));
  return element;
}

/**
 * @typedef {object} NumberOptions
 * @property {number} [min] Where the arrows of the box stop. The page does not
 *   hold the person to it: a mock may hold a value that a camera would refuse.
 * @property {number} [max]
 * @property {number} [step] How far one press of an arrow goes.
 * @property {boolean} [integer] The state holds a whole number here.
 * @property {boolean} [optional] The state may hold no number here: an empty
 *   box stands for `null`.
 */

/**
 * What the text of a number box stands for: a number, `null` for an empty box
 * that may be empty, or the reason why it is neither.
 * @param {string} text
 * @param {Pick<NumberOptions, 'integer' | 'optional'>} [options]
 * @returns {{ value: number | null } | { problem: string }}
 */
export function parseNumber(text, { integer = false, optional = false } = {}) {
  const empty = text.trim() === '';
  if (empty && optional) return { value: null };
  const value = empty ? NaN : Number(text);
  if (!Number.isFinite(value)) return { problem: 'A number is needed.' };
  if (integer && !Number.isInteger(value)) return { problem: 'A whole number is needed.' };
  return { value };
}

/**
 * A box for a number. Text that is no number is not written.
 * @param {object} root
 * @param {string} path
 * @param {NumberOptions} [options]
 */
export function number(root, path, { min, max, step, integer = false, optional = false } = {}) {
  const element = h('input', {
    class: 'input',
    type: 'number',
    min,
    max,
    step: integer ? 1 : (step ?? 'any'),
  });
  element.value = String(read(root, path) ?? '');
  onEdit(element, () => {
    // The box gives no text at all for what is no number, such as a lone "e".
    const text = element.validity.badInput ? 'not a number' : element.value;
    const parsed = parseNumber(text, { integer, optional });
    const problem = 'problem' in parsed ? parsed.problem : '';
    element.classList.toggle(INVALID, problem !== '');
    element.title = problem;
    if ('value' in parsed) write(root, path, parsed.value);
  });
  return element;
}

/**
 * A list to pick one value from.
 * @template T
 * @param {T} current The value that is picked now. It has to be in the list.
 * @param {[T, string][]} choices Pairs of a value and its name.
 * @param {(value: T) => void} onPick
 */
export function choice(current, choices, onPick) {
  const element = h(
    'select',
    { class: 'input' },
    choices.map(([, name], index) => h('option', { value: index }, name)),
  );
  element.value = String(choices.findIndex(([value]) => equal(value, current)));
  onEdit(element, () => onPick(choices[Number(element.value)][0]));
  return element;
}

/**
 * A list to pick the value at `path` from. A value that the list lacks stays
 * in it, so that opening a page never changes what the camera holds.
 * @param {object} root
 * @param {string} path
 * @param {(string | [unknown, string])[]} choices Values, or pairs of a value
 *   and its name.
 */
export function select(root, path, choices) {
  const current = read(root, path);
  /** @type {[unknown, string][]} */
  const pairs = choices.map((item) => (Array.isArray(item) ? item : [item, item]));
  if (!pairs.some(([value]) => equal(value, current))) pairs.unshift([current, String(current)]);
  return choice(current, pairs, (value) => write(root, path, value));
}

/**
 * A box to tick.
 * @param {object} root
 * @param {string} path
 */
export function checkbox(root, path) {
  const element = h('input', { type: 'checkbox' });
  element.checked = Boolean(read(root, path));
  onEdit(element, () => write(root, path, element.checked));
  return element;
}

/**
 * The entries that hold text, without the space around it.
 * @param {string[]} entries
 */
export function filled(entries) {
  return entries.map((entry) => entry.trim()).filter(Boolean);
}

/**
 * Boxes for the first `count` entries of a list of text, such as the DNS
 * servers. A box that is left empty is left out of the list, so the list never
 * has a hole in it. Entries after the boxes stay.
 * @param {object} root
 * @param {string} path
 * @param {number} count
 */
export function textSlots(root, path, count) {
  /** @type {string[]} */
  const list = read(root, path) ?? [];
  const rest = list.slice(count);
  const boxes = Array.from({ length: count }, (_, index) => {
    const box = h('input', { class: 'input', type: 'text', autocomplete: 'off', spellcheck: 'false' });
    box.value = list[index] ?? '';
    return box;
  });
  for (const box of boxes) {
    onEdit(box, () => write(root, path, [...filled(boxes.map((each) => each.value)), ...rest]));
  }
  return boxes;
}

/**
 * A value that the page only shows.
 * @param {unknown} content
 */
export function value(content) {
  return h('span', { class: 'value' }, content);
}

/**
 * A value that is worked out again every second, such as a clock.
 * @param {(milliseconds: number, work: () => void) => void} every What runs
 *   something for as long as the view is shown.
 * @param {() => string} compute
 */
export function liveValue(every, compute) {
  const element = value(compute());
  every(SECOND_MS, () => {
    element.textContent = compute();
  });
  return element;
}

/**
 * A line with a name on the left. The name becomes the label of the first
 * control of the line.
 * @param {string} name
 * @param {unknown} content
 * @param {string} [hint]
 */
export function row(name, content, hint = '') {
  const box = h('div', null, content);
  const control = box.querySelector('input, select, button');
  if (control && !control.id) {
    fields += 1;
    control.id = `field-${fields}`;
  }
  const label = control
    ? h('label', { class: 'row-label', for: control.id }, name)
    : h('span', { class: 'row-label' }, name);
  return h('div', { class: 'row' }, label, box, h('span', { class: 'hint' }, hint));
}

/**
 * @param {string} title
 * @param {...unknown} content
 */
export function section(title, ...content) {
  return h('section', { class: 'panel' }, h('h2', null, title), content);
}

/**
 * A table. The heading of a column names the controls below it.
 * @param {string[]} headings
 * @param {HTMLTableRowElement[]} rows
 */
export function grid(headings, rows) {
  for (const row of rows) {
    [...row.cells].forEach((cell, index) => {
      if (!headings[index]) return;
      for (const control of cell.querySelectorAll('input, select')) {
        control.setAttribute('aria-label', headings[index]);
      }
    });
  }
  return h(
    'table',
    { class: 'grid' },
    h('thead', null, h('tr', null, headings.map((heading) => h('th', { scope: 'col' }, heading)))),
    h('tbody', null, rows),
  );
}

/**
 * One line of a table.
 * @param {...unknown} content One entry for each cell.
 */
export function cells(...content) {
  return h('tr', null, content.map((cell) => h('td', null, cell)));
}

/**
 * @param {string} name
 * @param {() => void} onPress
 * @param {string} [kind] `primary`, `danger` or `small`, also together.
 */
export function button(name, onPress, kind = '') {
  return h('button', { class: `button ${kind}`.trim(), type: 'button', onclick: onPress }, name);
}

/**
 * The line of buttons below a panel.
 * @param {...unknown} content
 */
export function actions(...content) {
  return h('div', { class: 'actions' }, content);
}

/**
 * A sentence in small print.
 * @param {string} message
 */
export function note(message) {
  return h('p', { class: 'hint' }, message);
}

/**
 * The state of an input or output, as the camera names it.
 * @param {string} state
 */
export function stateBadge(state) {
  return h('span', { class: `state ${state === 'active' ? 'on' : 'off'}` }, state);
}
