import assert from 'node:assert/strict';
import { test } from 'node:test';

import { diff, equal } from '../js/patch.mjs';

/** RFC 7396, as the mock applies it: what `diff` has to be the inverse of. */
function merge(target, patch) {
  if (typeof patch !== 'object' || patch === null || Array.isArray(patch)) return patch;
  const merged = typeof target === 'object' && target !== null && !Array.isArray(target) ? { ...target } : {};
  for (const [key, change] of Object.entries(patch)) {
    if (change === null) delete merged[key];
    else merged[key] = merge(merged[key], change);
  }
  return merged;
}

const camera = () => ({
  hostname: 'cam-11',
  interface: { mtu: 1500, mac: '02:00:00:00:00:11', enabled: true },
  dns: { from_dhcp: false, servers: ['192.0.2.1', '192.0.2.2'] },
  users: [{ username: 'admin', level: 'Administrator' }],
});

test('equal compares values, not the order of members', () => {
  assert.equal(equal({ a: 1, b: [1, { c: 2 }] }, { b: [1, { c: 2 }], a: 1 }), true);
  assert.equal(equal({ a: 1 }, { a: 1, b: undefined }), false);
  assert.equal(equal([1, 2], [2, 1]), false);
  assert.equal(equal([1, 2], [1, 2, 3]), false);
  assert.equal(equal({ a: null }, { a: {} }), false);
  assert.equal(equal(1, '1'), false);
  // A member that only the prototype has is no member.
  assert.equal(equal({ toString: 1 }, {}), false);
});

test('no edit is no patch', () => {
  assert.equal(diff(camera(), camera()), undefined);
  assert.equal(diff(7, 7), undefined);
});

test('an edit deep in an object names that member alone', () => {
  const after = camera();
  after.interface.mtu = 1400;
  assert.deepEqual(diff(camera(), after), { interface: { mtu: 1400 } });
});

test('a list is sent as a whole', () => {
  const after = camera();
  after.dns.servers[1] = '192.0.2.9';
  after.users.push({ username: 'viewer-12', level: 'User' });
  assert.deepEqual(diff(camera(), after), {
    dns: { servers: ['192.0.2.1', '192.0.2.9'] },
    users: [{ username: 'admin', level: 'Administrator' }, { username: 'viewer-12', level: 'User' }],
  });
});

test('a member that is gone becomes null, and a new one is sent whole', () => {
  const after = camera();
  delete after.interface.mac;
  after.interface.enabled = undefined;
  after.ntp = { servers: ['192.0.2.13'] };
  assert.deepEqual(diff(camera(), after), {
    interface: { mac: null, enabled: null },
    ntp: { servers: ['192.0.2.13'] },
  });
});

test('a value of another kind replaces the old one', () => {
  assert.deepEqual(diff({ a: { b: 1 } }, { a: [1] }), { a: [1] });
  assert.deepEqual(diff({ a: [1] }, { a: { b: 1 } }), { a: { b: 1 } });
  assert.equal(diff('old-14', 'new-14'), 'new-14');
});

test('members named like those of every object are members too', () => {
  assert.deepEqual(diff({ constructor: 1, toString: 2 }, { toString: 3 }), { constructor: null, toString: 3 });
});

test('the mock gets the draft back when it applies the patch', () => {
  const after = camera();
  after.hostname = 'cam-15';
  after.interface = { mtu: 9000, enabled: true, name: 'eth9' };
  after.dns.servers = [];
  after.users = [];
  after.ptz = { channels: { node_1: { pan: 0.25, presets: [] } } };
  assert.deepEqual(merge(camera(), diff(camera(), after)), after);
});

test('a patch leaves alone what somebody else changed in the meantime', () => {
  const after = camera();
  after.interface.mtu = 1400;
  // A client set the hostname and the MAC address after the page read the state.
  const meanwhile = camera();
  meanwhile.hostname = 'renamed-16';
  meanwhile.interface.mac = '02:00:00:00:00:16';
  const merged = merge(meanwhile, diff(camera(), after));
  assert.equal(merged.hostname, 'renamed-16');
  assert.deepEqual(merged.interface, { mtu: 1400, mac: '02:00:00:00:00:16', enabled: true });
});
