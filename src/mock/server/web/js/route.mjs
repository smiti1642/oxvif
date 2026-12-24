// The address of what the page shows: `#/live`, or `#/setup/<page>`.

/** @typedef {{ view: 'live' } | { view: 'setup', page: string }} Route */

/**
 * The address of a page of the Setup section.
 * @param {string} page
 */
export const setupHash = (page) => `#/setup/${page}`;

/**
 * What an address stands for. Anything that is no Setup address is the live view.
 * @param {string} hash
 * @returns {Route}
 */
export function parseRoute(hash) {
  const [, view, page = ''] = hash.split('/');
  return view === 'setup' ? { view: 'setup', page } : { view: 'live' };
}
