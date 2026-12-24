// The Live View section: the picture of the camera, and what a profile sends.

import { button } from './controls.mjs';
import { h } from './dom.mjs';

/** @import { ViewContext } from './pages/index.mjs' */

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

/** The view, which remembers the profile that was picked for as long as the page is open. */
export function createLiveView() {
  /** @type {string | undefined} */
  let picked;

  /** @param {ViewContext} context */
  return function liveView({ state, api, redraw, every }) {
    /** @type {any[]} */
    const profiles = state.profiles.profiles;
    const profile = profiles.find((each) => each.token === picked) ?? profiles[0];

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
    );
  };
}
