// The Setup section: the list of pages on the left, and the chosen page with
// its buttons on the right.

import { INVALID, actions, button } from './controls.mjs';
import { h } from './dom.mjs';
import { GROUPS } from './pages/index.mjs';
import { setupHash } from './route.mjs';

/** @import { Page, ViewContext } from './pages/index.mjs' */

/**
 * @typedef {object} SetupCommands
 * @property {() => void} save Send the edits of the draft to the mock.
 * @property {() => void} refresh Read the state again; edits are dropped.
 * @property {() => boolean} isDirty Whether the draft holds an edit.
 */

/** @param {Page} current */
function sidebar(current) {
  return h(
    'nav',
    { class: 'sidebar', 'aria-label': 'Setup' },
    GROUPS.map((group) => [
      h('h2', { class: group.pages.includes(current) ? 'active' : '' }, group.title),
      group.pages.map((page) =>
        h(
          'a',
          {
            href: setupHash(page.id),
            class: page === current ? 'active' : '',
            'aria-current': page === current ? 'page' : null,
          },
          page.title,
        ),
      ),
    ]),
  );
}

/**
 * Save and Refresh for a page that edits the draft. Save is there to press
 * only while the draft holds an edit and every box holds a value.
 * @param {HTMLElement} content The page, whose controls the buttons watch.
 * @param {SetupCommands} commands
 */
function formButtons(content, { save, refresh, isDirty }) {
  const saveButton = button('Save', save, 'primary');
  const problem = h('span', { class: 'problem', role: 'status' });
  const update = () => {
    const invalid = content.querySelector(`.${INVALID}`);
    saveButton.disabled = !isDirty() || invalid !== null;
    problem.textContent = invalid instanceof HTMLElement ? invalid.title : '';
  };
  // A control writes into the draft before its event gets here.
  content.addEventListener('input', update);
  content.addEventListener('change', update);
  update();
  return actions(saveButton, button('Refresh', refresh), problem);
}

/**
 * @param {Page} page
 * @param {ViewContext} context
 * @param {SetupCommands} commands
 */
export function setupView(page, context, commands) {
  const content = h('div', { class: 'content' }, h('h1', null, page.title), page.view(context));
  if (!page.tool) content.append(formButtons(content, commands));
  return h('div', { class: 'setup' }, sidebar(page), content);
}
