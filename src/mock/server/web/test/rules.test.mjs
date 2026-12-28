// The rules of the page that need no page to run.

import assert from 'node:assert/strict';
import { test } from 'node:test';

import { filled, parseNumber } from '../js/controls.mjs';
import { describeProfile, describeStream } from '../js/live.mjs';
import { freePresetNumber } from '../js/pages/ptz.mjs';
import { userProblem } from '../js/pages/security.mjs';

test('the text of a number box is a number, or says why not', () => {
  assert.deepEqual(parseNumber('1500'), { value: 1500 });
  assert.deepEqual(parseNumber(' -0.25 '), { value: -0.25 });
  assert.deepEqual(parseNumber('0'), { value: 0 });
  for (const text of ['', '   ', 'wide-71', '1e999', 'NaN']) {
    assert.deepEqual(parseNumber(text), { problem: 'A number is needed.' }, text);
  }
});

test('a whole number is asked for only where the state holds one', () => {
  assert.deepEqual(parseNumber('29.97'), { value: 29.97 });
  assert.deepEqual(parseNumber('29.97', { integer: true }), { problem: 'A whole number is needed.' });
  assert.deepEqual(parseNumber('30', { integer: true }), { value: 30 });
  assert.deepEqual(parseNumber('', { integer: true }), { problem: 'A number is needed.' });
});

test('an empty box stands for no value only where the state may hold none', () => {
  assert.deepEqual(parseNumber('', { optional: true }), { value: null });
  assert.deepEqual(parseNumber('  ', { optional: true }), { value: null });
  assert.deepEqual(parseNumber('x-72', { optional: true }), { problem: 'A number is needed.' });
});

test('empty boxes leave no hole in a list', () => {
  assert.deepEqual(filled(['', ' 192.0.2.73 ']), ['192.0.2.73']);
  assert.deepEqual(filled(['a-73', '', 'b-73']), ['a-73', 'b-73']);
  assert.deepEqual(filled(['  ', '']), []);
});

test('every user needs a name of its own', () => {
  const problem = 'Every user needs a name of its own.';
  assert.equal(userProblem([]), null);
  assert.equal(userProblem([{ username: 'admin' }, { username: 'viewer-74' }]), null);
  assert.equal(userProblem([{ username: 'admin' }, { username: ' admin ' }]), problem);
  assert.equal(userProblem([{ username: 'admin' }, { username: '   ' }]), problem);
});

test('a new preset gets a token that no preset has', () => {
  assert.equal(freePresetNumber([]), 1);
  assert.equal(freePresetNumber([{ token: 'Preset_1' }]), 2);
  // One was deleted: the count alone would name Preset_3 twice.
  assert.equal(freePresetNumber([{ token: 'Preset_1' }, { token: 'Preset_3' }]), 4);
  assert.equal(freePresetNumber([{ token: 'home-75' }]), 2);
});

test('a profile is described by the encoder it uses', () => {
  const encoders = [
    { token: 'enc-main', encoding: 'H264', width: 1920, height: 1080, frame_rate_limit: 25, bitrate_limit: 4096 },
    { token: 'enc-sub', encoding: 'H265', width: 640, height: 360, frame_rate_limit: 12.5, bitrate_limit: 512 },
  ];
  assert.equal(
    describeProfile({ name: 'sub-76', token: 'P2', video_encoder_config_token: 'enc-sub' }, encoders),
    'sub-76 (P2): H265 640×360 at 12.5 fps, 512 kbps. The picture is a test pattern, the same for every profile.',
  );
  assert.match(describeProfile({ name: 'bare-77', token: 'P3' }, encoders), /^bare-77 \(P3\): no video encoder\./);
  assert.equal(describeProfile(undefined, encoders), 'The camera has no profile.');
});

test('a stream is described by who may play it, its address and what a player gets', () => {
  const meta = {
    streams: [
      { profile: 'P1', address: 'rtsp://127.0.0.1:8554/mock/stream/P1', plays: false },
      { profile: 'P 2', address: 'rtsp://127.0.0.1:8554/mock/stream/P%202', plays: true },
    ],
    video_file: null,
    auth_enforced: false,
  };
  assert.deepEqual(describeStream({ token: 'P 2' }, /** @type {any} */ (meta)), {
    who: 'A player',
    address: 'rtsp://127.0.0.1:8554/mock/stream/P%202',
    gets: 'a moving H.264 test picture at the size and rate of the encoder',
  });
  assert.deepEqual(describeStream({ token: 'P1' }, /** @type {any} */ (meta)), {
    who: 'A player',
    address: 'rtsp://127.0.0.1:8554/mock/stream/P1',
    gets: '404 Not Found, because the test picture cannot have the size of this encoder',
  });
  // A file plays whatever the encoder is set to, so every stream plays it. A
  // camera that asks for a login asks a player for it too.
  const streams = meta.streams.map((stream) => ({ ...stream, plays: true }));
  const film = { streams, video_file: 'yard-81.mp4', auth_enforced: true };
  for (const [token, address] of [
    ['P1', 'rtsp://127.0.0.1:8554/mock/stream/P1'],
    ['P 2', 'rtsp://127.0.0.1:8554/mock/stream/P%202'],
  ]) {
    assert.deepEqual(describeStream({ token }, /** @type {any} */ (film)), {
      who: 'A player that logs in as a user of the camera',
      address,
      gets: 'the video file yard-81.mp4, whatever the encoder is set to',
    });
  }
  // A profile without a video encoder, and a camera without a profile.
  assert.equal(describeStream({ token: 'P3' }, /** @type {any} */ (meta)), null);
  assert.equal(describeStream(undefined, /** @type {any} */ (meta)), null);
});
