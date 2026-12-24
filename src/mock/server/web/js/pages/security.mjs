import { actions, button, cells, grid, note, section, select, text, value } from '../controls.mjs';

/** @import { Page } from './index.mjs' */

const USER_LEVELS = ['Administrator', 'Operator', 'User', 'Anonymous'];

/**
 * Why these users cannot be saved, or `null`. ONVIF names a user by its name
 * alone, so two users cannot share one.
 * @param {{ username: string }[]} users
 */
export function userProblem(users) {
  const names = users.map((entry) => entry.username.trim());
  const isTaken = new Set(names).size !== names.length;
  return names.includes('') || isTaken ? 'Every user needs a name of its own.' : null;
}

/** @type {Page} */
export const user = {
  id: 'user',
  title: 'User',
  check: (draft) => userProblem(draft.users),
  view: ({ draft, meta, redraw }) => {
    /** @type {any[]} */
    const users = draft.users;
    return [
      section(
        'User',
        grid(
          ['No.', 'Username', 'User Type', 'Password', ''],
          users.map((entry, index) =>
            cells(
              value(index + 1),
              text(entry, 'username'),
              select(entry, 'level', USER_LEVELS),
              text(entry, 'password', { type: 'password' }),
              button(
                'Delete',
                () => {
                  users.splice(index, 1);
                  redraw();
                },
                'small danger',
              ),
            ),
          ),
        ),
        actions(
          button('Add', () => {
            users.push({ username: '', level: 'User', password: '' });
            redraw();
          }),
        ),
      ),
      note(
        meta.auth_enforced
          ? 'The mock checks the login of ONVIF requests against these users.'
          : 'This mock does not check logins: any ONVIF request is answered.',
      ),
    ];
  },
};
