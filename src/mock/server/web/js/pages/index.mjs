// The pages of the Setup section, in the order of the list on the left.
//
// To add a page: write it next to the others, and name it in `GROUPS`.

import { basicInfo } from './common.mjs';
import { alarmInput, alarmOutput } from './events.mjs';
import { image, osd } from './image.mjs';
import { dns, network, port } from './network.mjs';
import { ptz } from './ptz.mjs';
import { user } from './security.mjs';
import { maintenance, time } from './system.mjs';
import { faults, requests } from './testing.mjs';
import { video } from './video.mjs';

/**
 * @import { Api } from '../api.mjs'
 * @import { DeviceState, Meta } from '../store.mjs'
 * @import { Toast } from '../toast.mjs'
 */

/**
 * What a view gets to draw itself with.
 * @typedef {object} ViewContext
 * @property {DeviceState} draft The copy of the state that the controls edit.
 * @property {DeviceState} state The state as last read. Only to look at.
 * @property {Meta} meta
 * @property {() => number} age Whole seconds since the state was read: what a
 *   time of `meta` lacks by now.
 * @property {Api} api
 * @property {Toast} toast
 * @property {() => void} redraw Draw the view again from the same draft: after
 *   a line was added or taken away, which no control can show by itself.
 * @property {(work: () => Promise<unknown>, done?: string) => Promise<void>} attempt
 *   Run something, say `done` after it, and say what went wrong if it failed.
 * @property {(work: () => Promise<unknown>, done?: string) => Promise<void>} act
 *   Run something that changes the mock past the draft, then read the state
 *   again. Refused while the draft holds an edit.
 * @property {(milliseconds: number, work: () => void) => void} every Run
 *   something again and again for as long as the view is shown.
 */

/**
 * One page of the Setup section.
 * @typedef {object} Page
 * @property {string} id The end of the address of the page: `#/setup/<id>`.
 * @property {string} title
 * @property {(context: ViewContext) => unknown[]} view The content of the page.
 * @property {boolean} [tool] The page has buttons of its own and edits nothing
 *   in the draft, so it gets no Save.
 * @property {(draft: DeviceState) => string | null} [check] Why the draft
 *   cannot be saved, or `null`.
 */

/** @type {{ title: string, pages: Page[] }[]} */
export const GROUPS = [
  { title: 'Common', pages: [basicInfo] },
  { title: 'Network', pages: [network, dns, port] },
  { title: 'Video & Audio', pages: [video] },
  { title: 'Image', pages: [image, osd] },
  { title: 'PTZ', pages: [ptz] },
  { title: 'Events', pages: [alarmInput, alarmOutput] },
  { title: 'Security', pages: [user] },
  { title: 'System', pages: [time, maintenance] },
  { title: 'Testing', pages: [faults, requests] },
];

/** The page that Setup opens with. */
export const FIRST_PAGE = basicInfo.id;

/**
 * @param {string} id
 * @returns {Page | undefined}
 */
export function findPage(id) {
  return GROUPS.flatMap((group) => group.pages).find((page) => page.id === id);
}
