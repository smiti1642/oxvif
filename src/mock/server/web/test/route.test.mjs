import assert from 'node:assert/strict';
import { test } from 'node:test';

import { parseRoute, setupHash } from '../js/route.mjs';

test('an address of Setup names its page', () => {
  assert.deepEqual(parseRoute('#/setup/alarm-input'), { view: 'setup', page: 'alarm-input' });
  assert.deepEqual(parseRoute('#/setup'), { view: 'setup', page: '' });
  assert.deepEqual(parseRoute(setupHash('ptz')), { view: 'setup', page: 'ptz' });
});

test('every other address is the live view', () => {
  for (const hash of ['', '#', '#/live', '#/elsewhere/41', 'setup']) {
    assert.deepEqual(parseRoute(hash), { view: 'live' }, hash);
  }
});
