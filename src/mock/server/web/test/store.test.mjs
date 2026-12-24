import assert from 'node:assert/strict';
import { test } from 'node:test';

import { Store } from '../js/store.mjs';

const snapshot = (hostname, uptime = 5) => ({
  state: { hostname, interface: { mtu: 1500 }, users: [{ username: 'admin' }] },
  meta: { uptime_s: uptime },
});

test('nothing can be read before the mock has answered', () => {
  const store = new Store();
  assert.equal(store.loaded, false);
  assert.throws(() => store.state, /not read yet/);
});

test('an answer starts a draft that is a copy of its own', () => {
  const store = new Store();
  assert.equal(store.accept(snapshot('cam-51')), true);
  assert.equal(store.loaded, true);
  assert.equal(store.dirty, false);
  assert.deepEqual(store.patch(), {});

  store.draft.interface.mtu = 1451;
  store.draft.users.push({ username: 'viewer-51' });
  assert.equal(store.state.interface.mtu, 1500);
  assert.equal(store.state.users.length, 1);
  assert.equal(store.dirty, true);
  assert.deepEqual(store.patch(), {
    interface: { mtu: 1451 },
    users: [{ username: 'admin' }, { username: 'viewer-51' }],
  });
});

test('discard drops the edits', () => {
  const store = new Store();
  store.accept(snapshot('cam-52'));
  store.draft.hostname = 'edited-52';
  store.discard();
  assert.equal(store.draft.hostname, 'cam-52');
  assert.equal(store.dirty, false);
});

test('whoever shows the draft hears of every new draft', () => {
  let drafts = 0;
  const store = new Store({ onDraft: () => (drafts += 1) });
  store.accept(snapshot('cam-53'));
  assert.equal(drafts, 1);
  const first = store.draft;
  store.discard();
  assert.equal(drafts, 2);
  assert.notEqual(store.draft, first);
  // An answer that is left out starts no draft.
  const late = store.ticket();
  store.accept(snapshot('newer-53'), store.ticket());
  assert.equal(drafts, 3);
  assert.equal(store.accept(snapshot('older-53'), late), false);
  assert.equal(drafts, 3);
});

test('an answer to an earlier request never replaces a later one', () => {
  const store = new Store();
  const reading = store.ticket();
  const saving = store.ticket();
  assert.equal(store.accept(snapshot('saved-54'), saving), true);
  assert.equal(store.accept(snapshot('stale-54'), reading), false);
  assert.equal(store.state.hostname, 'saved-54');
  // In order, both are taken.
  const next = store.ticket();
  assert.equal(store.accept(snapshot('next-54'), next), true);
  assert.equal(store.state.hostname, 'next-54');
});

test('differs compares a state with the one last read', () => {
  const store = new Store();
  store.accept(snapshot('cam-55'));
  assert.equal(store.differs(snapshot('cam-55').state), false);
  assert.equal(store.differs(snapshot('other-55').state), true);
});

test('age counts whole seconds since the answer', () => {
  let now = 1_000_000;
  const store = new Store({ now: () => now });
  store.accept(snapshot('cam-56'));
  assert.equal(store.age, 0);
  now += 2999;
  assert.equal(store.age, 2);
  now += 1;
  assert.equal(store.age, 3);
  store.accept(snapshot('cam-56b'));
  assert.equal(store.age, 0);
});
