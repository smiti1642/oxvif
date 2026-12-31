import assert from 'node:assert/strict';
import { test } from 'node:test';

import { ApiError, createApi } from '../js/api.mjs';

/** An API whose requests are kept instead of sent. */
function recording(answer = () => new Response('{}')) {
  const sent = [];
  const api = createApi(async (path, init) => {
    sent.push({ path, ...init });
    return answer();
  });
  return { api, sent };
}

test('a reading is a GET that no cache may answer', async () => {
  const { api, sent } = recording(() => Response.json({ state: { hostname: 'cam-61' }, meta: {} }));
  const snapshot = await api.readState();
  assert.equal(snapshot.state.hostname, 'cam-61');
  assert.equal(sent.length, 1);
  assert.equal(sent[0].path, '/mock/web/state');
  assert.equal(sent[0].method, 'GET');
  assert.equal(sent[0].cache, 'no-store');
  assert.equal(sent[0].body, undefined);
  assert.deepEqual(sent[0].headers, {});
  assert.ok(sent[0].signal instanceof AbortSignal);
});

test('a change is sent as JSON', async () => {
  const { api, sent } = recording();
  await api.patchState({ hostname: 'cam-62' });
  await api.replaceState({ hostname: 'whole-62' });
  assert.deepEqual(
    sent.map(({ method, path, body, headers }) => [method, path, body, headers]),
    [
      ['PATCH', '/mock/web/state', '{"hostname":"cam-62"}', { 'Content-Type': 'application/json' }],
      ['PUT', '/mock/web/state', '{"hostname":"whole-62"}', { 'Content-Type': 'application/json' }],
    ],
  );
});

test('every hook goes to its own address', async () => {
  const { api, sent } = recording(() => Response.json({ faults: [] }));
  await api.reset();
  await api.readFaults();
  await api.clearFaults();
  await api.readRequests();
  await api.clearRequests();
  assert.deepEqual(
    sent.map(({ method, path }) => `${method} ${path}`),
    [
      'POST /mock/web/reset',
      'GET /mock/web/faults',
      'POST /admin/clear_faults',
      'GET /mock/web/requests',
      'DELETE /mock/web/requests',
    ],
  );
});

test('a token or a reason cannot change the address it is sent to', async () => {
  const { api, sent } = recording();
  await api.setInput('in/1?x=63', true);
  await api.setInput('DI_0', false);
  await api.pulseInput('a b#64');
  await api.injectFault({ action: 'Get&Profiles', code: 'ter:NotAuthorized', reason: 'why = 65?' });
  await api.injectFault({ action: 'GetUsers', code: 'env:Sender', subcode: 'ter:Not&Allowed', reason: 'r-70' });
  await api.injectFault({ action: 'GetUsers', code: 'env:Receiver', subcode: null, reason: 'r-71' });
  assert.deepEqual(
    sent.map(({ method, path }) => `${method} ${path}`),
    [
      'POST /mock/digital-input/in%2F1%3Fx%3D63/set?state=active',
      'POST /mock/digital-input/DI_0/set?state=inactive',
      'POST /mock/digital-input/a%20b%2364/pulse',
      'POST /admin/inject_fault?action=Get%26Profiles&code=ter%3ANotAuthorized&reason=why+%3D+65%3F',
      'POST /admin/inject_fault?action=GetUsers&code=env%3ASender&reason=r-70&subcode=ter%3ANot%26Allowed',
      'POST /admin/inject_fault?action=GetUsers&code=env%3AReceiver&reason=r-71',
    ],
  );
});

test('the faults that wait come out of their envelope', async () => {
  const waiting = [{ action: 'GetProfiles', code: 'env:Receiver', subcode: 'ter:Action', reason: 'Injected-66' }];
  const { api } = recording(() => Response.json({ faults: waiting }));
  assert.deepEqual(await api.readFaults(), waiting);
});

test('an empty answer is null, and text that is no JSON stays text', async () => {
  assert.equal(await recording(() => new Response(null, { status: 204 })).api.clearRequests(), null);
  assert.equal(await recording(() => new Response('ok-67')).api.clearFaults(), 'ok-67');
});

test('a refusal carries the reason that the mock gave, and its status', async () => {
  const refused = recording(() => Response.json({ error: 'invalid type: string "wide-68"' }, { status: 422 }));
  await assert.rejects(refused.api.patchState({}), (error) => {
    assert.ok(error instanceof ApiError);
    assert.equal(error.message, 'invalid type: string "wide-68"');
    assert.equal(error.status, 422);
    return true;
  });

  const plain = recording(() => new Response('cross-site request refused-69', { status: 403 }));
  await assert.rejects(plain.api.reset(), { name: 'ApiError', message: 'cross-site request refused-69', status: 403 });

  const empty = recording(() => new Response(null, { status: 404, statusText: 'Not Found' }));
  await assert.rejects(empty.api.pulseInput('missing-70'), { message: 'Not Found', status: 404 });
});

test('no answer and a late answer are told apart', async () => {
  const down = createApi(async () => {
    throw new TypeError('fetch failed');
  });
  await assert.rejects(down.readState(), { name: 'ApiError', message: 'The mock did not answer.', status: 0 });

  const slow = createApi(async () => {
    throw new DOMException('The operation timed out.', 'TimeoutError');
  });
  await assert.rejects(slow.readState(), { message: 'The mock took too long to answer.', status: 0 });
});

test('the address of the picture is new on every call', async () => {
  const { api } = recording();
  const first = api.pictureUrl();
  await new Promise((resolve) => setTimeout(resolve, 5));
  assert.match(first, /^\/mock\/snapshot\.jpg\?\d+$/);
  assert.notEqual(api.pictureUrl(), first);
});
