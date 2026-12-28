// The Live View section: the picture of the camera, and what a profile sends.

import { button } from './controls.mjs';
import { h } from './dom.mjs';

/**
 * @import { ViewContext } from './pages/index.mjs'
 * @import { Meta } from './store.mjs'
 */

const PICTURE_MS = 1000;

/**
 * What a profile sends, in one sentence.
 * @param {any} profile
 * @param {any[]} encoders
 */
export function describeProfile(profile, encoders) {
  if (!profile) return 'The camera has no profile.';
  const encoder = encoders.find((each) => each.token === profile.video_encoder_config_token);
  const stream = encoder
    ? `${encoder.encoding} ${encoder.width}×${encoder.height} at ${encoder.frame_rate_limit} fps, ${encoder.bitrate_limit} kbps`
    : 'no video encoder';
  return `${profile.name} (${profile.token}): ${stream}. The picture is a test pattern, the same for every profile.`;
}

/**
 * Who may play the video of a profile, where it is, and what a player gets
 * there. `null` for a profile without a stream address.
 * @param {any} profile
 * @param {Meta} meta
 */
export function describeStream(profile, meta) {
  const stream = meta.streams.find((each) => each.profile === profile?.token);
  if (!stream) return null;
  let gets = '404 Not Found, because the test picture cannot have the size of this encoder';
  if (meta.video_file) gets = `the video file ${meta.video_file}, whatever the encoder is set to`;
  else if (stream.plays) gets = 'a moving H.264 test picture at the size and rate of the encoder';
  const who = meta.auth_enforced ? 'A player that logs in as a user of the camera' : 'A player';
  return { who, address: stream.address, gets };
}

/** The view, which remembers the profile that was picked for as long as the page is open. */
export function createLiveView() {
  /** @type {string | undefined} */
  let picked;

  /** @param {ViewContext} context */
  return function liveView({ state, meta, api, redraw, every }) {
    /** @type {any[]} */
    const profiles = state.profiles.profiles;
    const profile = profiles.find((each) => each.token === picked) ?? profiles[0];

    const stream = describeStream(profile, meta);

    const picture = h('img', { alt: 'Picture of the mock camera', src: api.pictureUrl() });
    every(PICTURE_MS, () => {
      if (!document.hidden) picture.src = api.pictureUrl();
    });

    return h(
      'div',
      { class: 'live' },
      h(
        'div',
        { class: 'live-bar' },
        profiles.map((each) => {
          const pick = button(
            each.name,
            () => {
              picked = each.token;
              redraw();
            },
            each === profile ? 'active' : '',
          );
          pick.setAttribute('aria-pressed', String(each === profile));
          return pick;
        }),
      ),
      h('div', { class: 'live-frame' }, picture),
      h('div', { class: 'live-caption' }, describeProfile(profile, state.video_encoders)),
      stream &&
        h(
          'div',
          { class: 'live-caption' },
          `${stream.who} opens `,
          h('code', {}, stream.address),
          ` and gets ${stream.gets}.`,
        ),
    );
  };
}
