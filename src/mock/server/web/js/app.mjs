// The page as a whole: it reads the state of the mock, shows the view that the
// address names, and keeps following the mock while nobody is editing.

import { createApi } from './api.mjs';
import { byId, h } from './dom.mjs';
import { createLiveView } from './live.mjs';
import { FIRST_PAGE, findPage } from './pages/index.mjs';
import { parseRoute, setupHash } from './route.mjs';
import { setupView } from './setup.mjs';
import { Store } from './store.mjs';
import { createToast } from './toast.mjs';

/** @import { Page, ViewContext } from './pages/index.mjs' */

const FOLLOW_MS = 2000;
const REPLAY_NOTICE =
  'This camera answers from a recording of a real camera. A change here shows only in what was not recorded.';
const SILENT_NOTICE = 'The mock does not answer. The page shows what it last read.';

/** Start the page. It expects the elements of `index.html`. */
export function start() {
  const api = createApi();
  const toast = createToast(byId('toast'));
  const main = byId('main');
  const liveView = createLiveView();
  const store = new Store({ onDraft: draw });

  /**
   * What the view on screen has running; stopped when another view is drawn.
   * @type {ReturnType<typeof setInterval>[]}
   */
  let timers = [];
  let isWriting = false;
  let isFollowing = false;
  let isSilent = false;

  /**
   * @param {() => Promise<unknown>} work
   * @param {string} [done]
   */
  async function attempt(work, done) {
    try {
      await work();
      if (done) toast.say(done);
    } catch (error) {
      toast.fail(error);
    }
  }

  /**
   * One write at a time: while one is on its way, a second press does nothing.
   * @param {() => Promise<unknown>} work
   */
  async function exclusively(work) {
    if (isWriting) return;
    isWriting = true;
    try {
      await work();
    } finally {
      isWriting = false;
    }
  }

  async function load() {
    const ticket = store.ticket();
    store.accept(await api.readState(), ticket);
  }

  /** @type {ViewContext['act']} */
  async function act(work, done) {
    if (store.dirty) {
      toast.fail('Save or discard your changes first.');
      return;
    }
    await exclusively(() =>
      attempt(async () => {
        await work();
        await load();
      }, done),
    );
  }

  /** @param {Page} page */
  function save(page) {
    return exclusively(() =>
      attempt(async () => {
        const problem = page.check?.(store.draft);
        if (problem) throw new Error(problem);
        const ticket = store.ticket();
        store.accept(await api.patchState(store.patch()), ticket);
      }, 'Saved.'),
    );
  }

  /** Whether somebody is in the middle of a change that a new reading would undo. */
  function isEditing() {
    const focused = document.activeElement;
    const isInControl = focused?.closest('.content') != null && focused.matches('input, select');
    return isWriting || store.dirty || isInControl;
  }

  /** @param {boolean} silent */
  function setSilent(silent) {
    if (isSilent === silent) return;
    isSilent = silent;
    drawNotice();
  }

  /**
   * Read the state again and show it when it changed. This is also the first
   * reading, and the next try after one that failed.
   */
  async function follow() {
    if (isFollowing || (store.loaded && (document.hidden || isEditing()))) return;
    isFollowing = true;
    try {
      const ticket = store.ticket();
      const fresh = await api.readState();
      setSilent(false);
      // The editing may have begun while the request was on its way.
      const isNews = !store.loaded || (!isEditing() && store.differs(fresh.state));
      if (isNews) store.accept(fresh, ticket);
    } catch {
      setSilent(true);
    } finally {
      isFollowing = false;
    }
  }

  function drawNotice() {
    const notice = byId('notice');
    const replays = store.loaded && store.meta.replays_recording;
    notice.textContent = isSilent ? SILENT_NOTICE : replays ? REPLAY_NOTICE : '';
    notice.hidden = notice.textContent === '';
  }

  /** @param {'live' | 'setup'} view */
  function drawTopBar(view) {
    for (const link of document.querySelectorAll('.tabs a')) {
      const isCurrent = link.getAttribute('data-tab') === view;
      link.classList.toggle('active', isCurrent);
      if (isCurrent) link.setAttribute('aria-current', 'page');
      else link.removeAttribute('aria-current');
    }
    byId('device').replaceChildren(
      h('span', null, `${store.state.info.model} · ${store.state.hostname}`),
      h('span', { class: 'badge' }, store.meta.auth_enforced ? 'Logins checked' : 'Logins not checked'),
    );
  }

  /** Draw what the address names, from the draft as it is. */
  function draw() {
    for (const timer of timers) clearInterval(timer);
    timers = [];

    const route = parseRoute(location.hash);
    const page = route.view === 'setup' ? findPage(route.page) : undefined;
    if (route.view === 'setup' && !page) {
      location.replace(setupHash(FIRST_PAGE));
      return;
    }

    /** @type {ViewContext} */
    const context = {
      draft: store.draft,
      state: store.state,
      meta: store.meta,
      age: () => store.age,
      api,
      toast,
      redraw: draw,
      attempt,
      act,
      every: (milliseconds, work) => timers.push(setInterval(work, milliseconds)),
    };
    drawTopBar(route.view);
    drawNotice();
    main.replaceChildren(
      page
        ? setupView(page, context, {
            save: () => save(page),
            refresh: () => exclusively(() => attempt(load)),
            isDirty: () => store.dirty,
          })
        : liveView(context),
    );
  }

  window.addEventListener('hashchange', () => {
    if (!store.loaded) return;
    // Edits that were not saved do not follow to another view.
    if (store.dirty) {
      store.discard();
      toast.say('The changes that were not saved were dropped.');
    } else {
      draw();
    }
  });
  window.addEventListener('unhandledrejection', (event) => toast.fail(event.reason));

  setInterval(follow, FOLLOW_MS);
  follow();
}
