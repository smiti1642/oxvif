import { liveValue, row, section, text, value } from '../controls.mjs';
import { clock, duration } from '../format.mjs';

/** @import { Page } from './index.mjs' */

/** @type {Page} */
export const basicInfo = {
  id: 'basic-info',
  title: 'Basic Info',
  view: ({ draft, meta, age, every }) => [
    section(
      'Basic Info',
      row('Manufacturer', text(draft, 'info.manufacturer')),
      row('Model', text(draft, 'info.model')),
      row('Firmware Version', text(draft, 'info.firmware_version')),
      row('Serial No.', text(draft, 'info.serial_number')),
      row('Hardware ID', text(draft, 'info.hardware_id')),
    ),
    section(
      'Status',
      row('Address', value(meta.address)),
      row('MAC Address', value(draft.interface.mac)),
      row('System Time', liveValue(every, () => clock(meta.unix_time + age()))),
      row('Operation Time', liveValue(every, () => duration(meta.uptime_s + age()))),
      row('Mock Version', value(`oxvif ${meta.version}`)),
    ),
  ],
};
