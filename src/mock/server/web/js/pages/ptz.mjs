import { actions, button, cells, grid, note, number, row, section, text, value } from '../controls.mjs';

/** @import { Page } from './index.mjs' */

const POSITION = { step: 0.01 };

/**
 * A token that no preset of the list has yet.
 * @param {{ token: string }[]} presets
 */
export function freePresetNumber(presets) {
  const taken = new Set(presets.map((preset) => preset.token));
  let count = presets.length + 1;
  while (taken.has(`Preset_${count}`)) count += 1;
  return count;
}

/**
 * @param {any} channel
 * @param {() => void} redraw
 */
function presets(channel, redraw) {
  return grid(
    ['Preset', 'Name', 'Pan', 'Tilt', 'Zoom', ''],
    channel.presets.map((/** @type {any} */ preset, /** @type {number} */ index) =>
      cells(
        value(preset.token),
        text(preset, 'name'),
        number(preset, 'pan', POSITION),
        number(preset, 'tilt', POSITION),
        number(preset, 'zoom', POSITION),
        [
          button(
            'Go to',
            () => {
              Object.assign(channel, { pan: preset.pan, tilt: preset.tilt, zoom: preset.zoom });
              redraw();
            },
            'small',
          ),
          ' ',
          button(
            'Delete',
            () => {
              channel.presets.splice(index, 1);
              redraw();
            },
            'small danger',
          ),
        ],
      ),
    ),
  );
}

/** @type {Page} */
export const ptz = {
  id: 'ptz',
  title: 'PTZ',
  view: ({ draft, redraw }) => {
    const channels = Object.entries(draft.ptz.channels);
    if (!channels.length) return [section('PTZ', note('The camera has no PTZ.'))];
    return channels.map(([name, channel]) =>
      section(
        `PTZ ${name}`,
        row('Pan', number(channel, 'pan', POSITION)),
        row('Tilt', number(channel, 'tilt', POSITION)),
        row('Zoom', number(channel, 'zoom', POSITION)),
        row('Home Pan', number(channel, 'home_pan', POSITION)),
        row('Home Tilt', number(channel, 'home_tilt', POSITION)),
        row('Home Zoom', number(channel, 'home_zoom', POSITION)),
        presets(channel, redraw),
        actions(
          button('Add preset at this position', () => {
            const count = freePresetNumber(channel.presets);
            channel.presets.push({
              token: `Preset_${count}`,
              name: `Preset ${count}`,
              pan: channel.pan,
              tilt: channel.tilt,
              zoom: channel.zoom,
            });
            redraw();
          }),
        ),
      ),
    );
  },
};
