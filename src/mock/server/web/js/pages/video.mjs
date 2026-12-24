import { choice, number, row, section, select, text } from '../controls.mjs';

/** @import { Page } from './index.mjs' */

const PIXELS = { min: 1, integer: true };
const COUNT = { min: 0, integer: true };

/**
 * The sizes that the encoder offers, or two boxes when it offers none.
 * @param {any} encoder
 */
function resolution(encoder) {
  /** @type {[number, number][]} */
  const offered = encoder.resolutions ?? [];
  if (!offered.length) return [number(encoder, 'width', PIXELS), ' × ', number(encoder, 'height', PIXELS)];
  /** @type {[number, number]} */
  const current = [encoder.width, encoder.height];
  const isCurrent = offered.some(([width, height]) => width === current[0] && height === current[1]);
  // A size that the encoder does not offer stays in the list while it is the size in use.
  const sizes = isCurrent ? offered : [current, ...offered];
  return choice(
    current,
    sizes.map((size) => [size, `${size[0]}×${size[1]}`]),
    ([width, height]) => Object.assign(encoder, { width, height }),
  );
}

/** @type {Page} */
export const video = {
  id: 'video',
  title: 'Video',
  view: ({ draft }) =>
    draft.video_encoders.map((/** @type {any} */ encoder) =>
      section(
        `${encoder.name} (${encoder.token})`,
        row('Name', text(encoder, 'name')),
        row('Video Compression', select(encoder, 'encoding', ['H264', 'H265', 'JPEG'])),
        row('Resolution', resolution(encoder)),
        row('Frame Rate (fps)', number(encoder, 'frame_rate_limit', { min: 0 })),
        row('Bit Rate (kbps)', number(encoder, 'bitrate_limit', COUNT)),
        row('I Frame Interval', number(encoder, 'gov_length', COUNT)),
        row('Image Quality', number(encoder, 'quality', { min: 0 })),
        row('Profile', text(encoder, 'profile')),
      ),
    ),
};
