import assert from 'node:assert/strict';
import { test } from 'node:test';

import { read, write } from '../js/path.mjs';

test('read follows a path through objects and lists', () => {
  const state = { dns: { servers: ['192.0.2.21', '192.0.2.22'] }, hostname: 'cam-21' };
  assert.equal(read(state, 'hostname'), 'cam-21');
  assert.equal(read(state, 'dns.servers.1'), '192.0.2.22');
});

test('read gives undefined when a step is missing', () => {
  assert.equal(read({ dns: null }, 'dns.servers.0'), undefined);
  assert.equal(read({}, 'ntp.servers'), undefined);
  assert.equal(read({ list: [] }, 'list.3'), undefined);
});

test('read sees only what the state holds itself', () => {
  assert.equal(read({}, 'toString'), undefined);
  assert.equal(read({ list: [1] }, 'list.length'), 1);
});

test('write sets a value and keeps the rest', () => {
  const state = { interface: { mtu: 1500, mac: 'm-22' } };
  write(state, 'interface.mtu', 1422);
  assert.deepEqual(state, { interface: { mtu: 1422, mac: 'm-22' } });
});

test('write makes the steps that are missing: a list before an index, else an object', () => {
  const state = {};
  write(state, 'ntp.servers.0', 'time-23');
  write(state, 'info.model', 'Dome-23');
  assert.deepEqual(state, { ntp: { servers: ['time-23'] }, info: { model: 'Dome-23' } });
  assert.equal(Array.isArray(state.ntp.servers), true);
});

test('a path that could reach the prototype of an object is refused', () => {
  for (const path of ['__proto__.polluted', 'a.constructor.prototype.polluted', 'a..b', '']) {
    assert.throws(() => write({ a: {} }, path, 'value-24'), TypeError, path);
    assert.throws(() => read({ a: {} }, path), TypeError, path);
  }
  assert.equal({}.polluted, undefined);
});
