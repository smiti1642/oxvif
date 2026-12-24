import { button, cells, grid, note, number, row, section, select, text, value } from '../controls.mjs';

/** @import { Page } from './index.mjs' */

const AUTO_OR_MANUAL = ['AUTO', 'MANUAL'];
const OFF_OR_ON = ['OFF', 'ON'];
const OSD_POSITIONS = ['UpperLeft', 'UpperRight', 'LowerLeft', 'LowerRight', 'Custom'];
const OSD_COORDINATE = { min: -1, max: 1, step: 0.01, optional: true };

/** @type {Page} */
export const image = {
  id: 'image',
  title: 'Image',
  view: ({ draft }) =>
    draft.imaging_sources.map((/** @type {any} */ source) => {
      const level = { min: 0, max: source.level_max };
      return section(
        `Video Source ${source.source_token}`,
        row('Brightness', number(source, 'brightness', level), `0 to ${source.level_max}`),
        row('Saturation', number(source, 'color_saturation', level)),
        row('Contrast', number(source, 'contrast', level)),
        row('Sharpness', number(source, 'sharpness', level)),
        row('Exposure', select(source, 'exposure_mode', AUTO_OR_MANUAL)),
        row('White Balance', select(source, 'white_balance_mode', AUTO_OR_MANUAL)),
        row('Backlight Compensation', select(source, 'backlight_compensation', OFF_OR_ON)),
        row('Wide Dynamic Range', select(source, 'wide_dynamic_range_mode', OFF_OR_ON)),
        row('WDR Level', number(source, 'wide_dynamic_range_level', level)),
        row('IR Cut Filter', select(source, 'ir_cut_filter', ['AUTO', 'ON', 'OFF'])),
        row('Focus', select(source, 'focus_mode', AUTO_OR_MANUAL)),
      );
    }),
};

/** @type {Page} */
export const osd = {
  id: 'osd',
  title: 'OSD',
  view: ({ draft, redraw }) => {
    /** @type {any[]} */
    const entries = draft.osd.osds;
    if (!entries.length) return [section('OSD', note('The camera has no OSD.'))];
    return [
      section(
        'OSD',
        grid(
          ['Token', 'Type', 'Position', 'X', 'Y', 'Text', ''],
          entries.map((entry, index) =>
            cells(
              value(entry.token),
              value(entry.text ? entry.text.text_type : entry.osd_type),
              select(entry, 'position_type', OSD_POSITIONS),
              number(entry, 'position_x', OSD_COORDINATE),
              number(entry, 'position_y', OSD_COORDINATE),
              entry.text?.text_type === 'Plain' ? text(entry, 'text.plain_text') : value(''),
              button(
                'Delete',
                () => {
                  entries.splice(index, 1);
                  redraw();
                },
                'small danger',
              ),
            ),
          ),
        ),
      ),
    ];
  },
};
