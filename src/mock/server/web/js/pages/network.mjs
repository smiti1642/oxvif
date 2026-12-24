import {
  cells,
  checkbox,
  grid,
  note,
  number,
  row,
  section,
  select,
  text,
  textSlots,
  value,
} from '../controls.mjs';

/** @import { Page } from './index.mjs' */

const PREFIX_LENGTH = { min: 0, max: 32, integer: true };
const MTU = { min: 68, max: 9000, integer: true };
const PORT = { min: 1, max: 65535, integer: true };

/** @type {Page} */
export const network = {
  id: 'network',
  title: 'Network',
  view: ({ draft }) => {
    const [gateway] = textSlots(draft, 'gateway_ipv4', 1);
    return [
      section(
        'IPv4',
        row('Obtain IP Address', select(draft, 'interface.ipv4_from_dhcp', [[false, 'Static'], [true, 'DHCP']])),
        row('IP Address', text(draft, 'interface.ipv4_address')),
        row('Prefix Length', number(draft, 'interface.ipv4_prefix_length', PREFIX_LENGTH)),
        row('Default Gateway', gateway),
      ),
      section(
        'Basic',
        row('Hostname', text(draft, 'hostname')),
        row('Hostname from DHCP', checkbox(draft, 'hostname_from_dhcp')),
        row('Interface', value(`${draft.interface.name} (${draft.interface.token})`)),
        row('Enabled', checkbox(draft, 'interface.enabled')),
        row('MTU', number(draft, 'interface.mtu', MTU)),
        row('MAC Address', text(draft, 'interface.mac')),
        row(
          'Discovery',
          select(draft, 'discovery_mode', ['Discoverable', 'NonDiscoverable']),
          'What the camera reports; it does not start or stop WS-Discovery.',
        ),
      ),
      note('These are the values the camera reports over ONVIF. The mock keeps listening on its own address.'),
    ];
  },
};

/** @type {Page} */
export const dns = {
  id: 'dns',
  title: 'DNS',
  view: ({ draft }) => {
    const [preferred, alternate] = textSlots(draft, 'dns.servers', 2);
    return [
      section(
        'DNS',
        row('From DHCP', checkbox(draft, 'dns.from_dhcp')),
        row('Preferred DNS Server', preferred),
        row('Alternate DNS Server', alternate),
      ),
    ];
  },
};

/** @type {Page} */
export const port = {
  id: 'port',
  title: 'Port',
  view: ({ draft }) => [
    section(
      'Port',
      grid(
        ['Protocol', 'Enabled', 'Port'],
        draft.protocols.map((/** @type {any} */ protocol) =>
          cells(value(protocol.name), checkbox(protocol, 'enabled'), number(protocol, 'ports.0', PORT)),
        ),
      ),
    ),
  ],
};
