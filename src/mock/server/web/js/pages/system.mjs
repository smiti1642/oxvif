import { button, checkbox, liveValue, row, section, text, textSlots } from '../controls.mjs';
import { download, h } from '../dom.mjs';
import { clock, stateFileName } from '../format.mjs';

/** @import { Page, ViewContext } from './index.mjs' */

/** @type {Page} */
export const time = {
  id: 'time',
  title: 'Time',
  view: ({ draft, meta, age, every }) => {
    const [first, second] = textSlots(draft, 'ntp.servers', 2);
    return [
      section(
        'Time',
        row(
          'System Time',
          liveValue(every, () => clock(meta.unix_time + age())),
          'The clock of the computer that runs the mock.',
        ),
        row('Time Zone', text(draft, 'timezone'), 'POSIX form, such as CST-8.'),
        row('Daylight Saving Time', checkbox(draft, 'daylight_savings')),
      ),
      section(
        'NTP',
        row('From DHCP', checkbox(draft, 'ntp.from_dhcp')),
        row('NTP Server 1', first),
        row('NTP Server 2', second),
      ),
    ];
  },
};

/**
 * What a file holds, as the state that it should be.
 * @param {File} file
 */
async function stateFrom(file) {
  try {
    return JSON.parse(await file.text());
  } catch {
    throw new Error(`${file.name} is no JSON file.`);
  }
}

/**
 * A button that asks once more before it restores the state at startup.
 * @param {ViewContext} context
 */
function restoreButton({ act, api }) {
  const place = h('span');
  const offer = () => place.replaceChildren(button('Default', ask, 'danger'));
  const ask = () =>
    place.replaceChildren(
      'Restore the state the mock started with? ',
      button('Restore', () => act(api.reset, 'Defaults restored.'), 'danger'),
      ' ',
      button('Cancel', offer),
    );
  offer();
  return place;
}

/**
 * A button that takes a file and makes its content the state of the camera.
 * @param {ViewContext} context
 */
function importButton({ act, api }) {
  const picker = h('input', { type: 'file', accept: 'application/json,.json', hidden: true });
  picker.addEventListener('change', () => {
    const [file] = picker.files ?? [];
    // An empty picker takes the same file again.
    picker.value = '';
    if (file) act(async () => api.replaceState(await stateFrom(file)), 'Configuration imported.');
  });
  return [button('Import…', () => picker.click()), picker];
}

/** @type {Page} */
export const maintenance = {
  id: 'maintenance',
  title: 'Maintenance',
  tool: true,
  view: (context) => {
    const { api, attempt } = context;
    const exportState = () =>
      attempt(async () => {
        const { state } = await api.readState();
        download(stateFileName(state.hostname), JSON.stringify(state, null, 2), 'application/json');
      });
    return [
      section(
        'Config Management',
        row('Restore Defaults', restoreButton(context), 'Also drops waiting faults and the request log.'),
        row('Exporting', button('Export', exportState), 'The state as JSON.'),
        row('Importing', importButton(context), 'The camera restarts with the imported state.'),
      ),
    ];
  },
};
