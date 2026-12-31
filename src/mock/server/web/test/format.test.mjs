import assert from 'node:assert/strict';
import { test } from 'node:test';

import { clock, duration, faultName, faultOf, operationOf, stateFileName } from '../js/format.mjs';

test('clock writes a time in UTC, to the second', () => {
  assert.equal(clock(0), '1970-01-01 00:00:00 UTC');
  assert.equal(clock(1798070739), '2026-12-24 00:05:39 UTC');
});

test('duration counts days, hours and minutes', () => {
  assert.equal(duration(0), '0 d 0 h 0 min');
  assert.equal(duration(59), '0 d 0 h 0 min');
  assert.equal(duration(2 * 86400 + 3 * 3600 + 4 * 60 + 5), '2 d 3 h 4 min');
});

test('the name of an exported state keeps only plain characters of the hostname', () => {
  assert.equal(stateFileName('front-door_31.lab'), 'front-door_31.lab-state.json');
  assert.equal(stateFileName('..\\..\\evil/32:name'), 'evil-32-name-state.json');
  assert.equal(stateFileName('<script>33</script>'), 'script-33-script-state.json');
  assert.equal(stateFileName(''), 'mock-camera-state.json');
  assert.equal(stateFileName(undefined), 'mock-camera-state.json');
  assert.equal(stateFileName('...'), 'mock-camera-state.json');
  assert.equal(stateFileName('x'.repeat(200)), `${'x'.repeat(64)}-state.json`);
});

test('an operation is the end of its action', () => {
  assert.equal(operationOf('http://www.onvif.org/ver10/media/wsdl/GetProfiles'), 'GetProfiles');
  assert.equal(operationOf('Unqualified-34'), 'Unqualified-34');
});

test('a fault is named by its code and the subcode under it', () => {
  assert.equal(faultName({ code: 'env:Sender', subcode: 'ter:Denied-35' }), 'env:Sender / ter:Denied-35');
  assert.equal(faultName({ code: 'ter:Flat-36', subcode: null }), 'ter:Flat-36');
  assert.equal(faultName({ code: 'env:Receiver' }), 'env:Receiver');
});

test('the name of a fault gives its parts back', () => {
  assert.deepEqual(faultOf('env:Receiver / ter:Missing-37'), { code: 'env:Receiver', subcode: 'ter:Missing-37' });
  assert.deepEqual(faultOf('env:Sender'), { code: 'env:Sender' });
});
