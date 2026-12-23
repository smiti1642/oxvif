// The settings page of a mock camera. It reads the state of the mock as one
// JSON document, lets a person edit a copy, and sends back what changed.
(() => {
  'use strict';

  const STATE = '/mock/web/state';
  const REFRESH_MS = 2000;
  const LIVE_MS = 1000;

  let server = null; // { state, meta } as last read
  let draft = null; // the copy that the controls edit
  let loadedAt = 0;
  let timers = [];
  let nextId = 0;

  const clone = (value) => JSON.parse(JSON.stringify(value));
  const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
  const isDirty = () => !same(draft, server.state);

  const read = (root, path) =>
    path.split('.').reduce((value, key) => (value == null ? undefined : value[key]), root);

  const write = (root, path, value) => {
    const keys = path.split('.');
    let target = root;
    keys.slice(0, -1).forEach((key, index) => {
      if (target[key] == null) target[key] = /^\d+$/.test(keys[index + 1]) ? [] : {};
      target = target[key];
    });
    target[keys[keys.length - 1]] = value;
  };

  const h = (tag, props, ...children) => {
    const element = document.createElement(tag);
    for (const [name, value] of Object.entries(props || {})) {
      if (name === 'class') element.className = value;
      else if (name.startsWith('on')) element.addEventListener(name.slice(2), value);
      else if (value === true) element.setAttribute(name, '');
      else if (value !== false && value != null) element.setAttribute(name, value);
    }
    for (const child of children.flat(Infinity)) if (child != null) element.append(child);
    return element;
  };

  const api = async (method, path, body) => {
    const response = await fetch(path, {
      method,
      headers: body === undefined ? {} : { 'Content-Type': 'application/json' },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    const text = await response.text();
    let data = text;
    try {
      data = text ? JSON.parse(text) : null;
    } catch (error) {
      // Plain text answers stay as they are.
    }
    if (!response.ok) throw new Error((data && data.error) || text || response.statusText);
    return data;
  };

  const toast = (message, isError) => {
    const element = document.getElementById('toast');
    element.textContent = message;
    element.className = isError ? 'toast error' : 'toast';
    element.hidden = false;
    clearTimeout(toast.timer);
    toast.timer = setTimeout(() => (element.hidden = true), isError ? 6000 : 2200);
  };

  const accept = (document_) => {
    server = document_;
    draft = clone(server.state);
    loadedAt = Date.now();
  };

  const load = async () => accept(await api('GET', STATE));

  // Controls. Each one edits `root` at `path` and tells the page that the draft changed.

  const touched = () => {
    const save = document.getElementById('save');
    if (save) save.disabled = !isDirty();
  };

  // Typing fires `input`; autofill and some tools fire only `change`.
  const onEdit = (element, handler) => {
    element.addEventListener('input', handler);
    element.addEventListener('change', handler);
  };

  const text = (root, path, options = {}) => {
    const element = h('input', {
      class: 'input',
      type: options.type || 'text',
      id: options.id,
      placeholder: options.placeholder,
      autocomplete: 'off',
      spellcheck: 'false',
    });
    const value = read(root, path);
    element.value = value == null ? '' : value;
    onEdit(element, () => {
      write(root, path, element.value);
      touched();
    });
    return element;
  };

  const number = (root, path, options = {}) => {
    const element = h('input', {
      class: 'input',
      type: 'number',
      id: options.id,
      min: options.min,
      max: options.max,
      step: options.step == null ? 'any' : options.step,
    });
    const value = read(root, path);
    element.value = value == null ? '' : value;
    onEdit(element, () => {
      const parsed = element.value === '' ? NaN : Number(element.value);
      element.classList.toggle('invalid', !Number.isFinite(parsed));
      if (Number.isFinite(parsed)) {
        write(root, path, parsed);
        touched();
      }
    });
    return element;
  };

  // `choices` are values, or [value, label] pairs. A value the list lacks is kept.
  const select = (root, path, choices, options = {}) => {
    const current = read(root, path);
    const pairs = choices.map((choice) => (Array.isArray(choice) ? choice : [choice, String(choice)]));
    if (!pairs.some(([value]) => same(value, current))) pairs.unshift([current, String(current)]);
    const element = h(
      'select',
      { class: 'input', id: options.id },
      pairs.map(([, label], index) => h('option', { value: index }, label)),
    );
    element.value = pairs.findIndex(([value]) => same(value, current));
    onEdit(element, () => {
      write(root, path, pairs[element.value][0]);
      touched();
    });
    return element;
  };

  const checkbox = (root, path, options = {}) => {
    const element = h('input', { type: 'checkbox', id: options.id });
    element.checked = Boolean(read(root, path));
    onEdit(element, () => {
      write(root, path, element.checked);
      touched();
    });
    return element;
  };

  const value = (content) => h('span', { class: 'value' }, content == null ? '' : String(content));

  // A labelled line. `make` gets the id that ties the label to the control.
  const row = (label, make, hint) => {
    const id = `field-${(nextId += 1)}`;
    return h(
      'div',
      { class: 'row' },
      h('label', { class: 'row-label', for: id }, label),
      h('div', {}, make(id)),
      h('span', { class: 'hint' }, hint || ''),
    );
  };

  const section = (title, ...content) => h('section', { class: 'panel' }, h('h2', {}, title), content);

  const grid = (headers, rows) =>
    h(
      'table',
      { class: 'grid' },
      h('thead', {}, h('tr', {}, headers.map((header) => h('th', {}, header)))),
      h('tbody', {}, rows),
    );

  const cells = (...content) => h('tr', {}, content.map((cell) => h('td', {}, cell)));

  const button = (label, onclick, kind) =>
    h('button', { class: `button ${kind || ''}`.trim(), type: 'button', onclick }, label);

  const empty = (message) => h('p', { class: 'hint' }, message);

  // Run something that changes the mock outside the draft, then show the new state.
  const act = async (work, done) => {
    if (isDirty()) return toast('Save or discard your changes first.', true);
    try {
      await work();
      await load();
      render();
      if (done) toast(done);
    } catch (error) {
      toast(error.message, true);
    }
    return undefined;
  };

  const clock = (unixSeconds) => new Date(unixSeconds * 1000).toISOString().replace('T', ' ').replace(/\..*/, ' UTC');

  const duration = (seconds) => {
    const days = Math.floor(seconds / 86400);
    const hours = Math.floor((seconds % 86400) / 3600);
    const minutes = Math.floor((seconds % 3600) / 60);
    return `${days} d ${hours} h ${minutes} min`;
  };

  const elapsed = () => Math.floor((Date.now() - loadedAt) / 1000);

  // Pages. Each returns the content of the right-hand side and may name its own buttons.

  const basicInfo = () => [
    section(
      'Basic Info',
      row('Manufacturer', (id) => text(draft, 'info.manufacturer', { id })),
      row('Model', (id) => text(draft, 'info.model', { id })),
      row('Firmware Version', (id) => text(draft, 'info.firmware_version', { id })),
      row('Serial No.', (id) => text(draft, 'info.serial_number', { id })),
      row('Hardware ID', (id) => text(draft, 'info.hardware_id', { id })),
    ),
    section(
      'Status',
      row('Address', () => value(server.meta.address)),
      row('MAC Address', () => value(draft.interface.mac)),
      row('System Time', () => value(clock(server.meta.unix_time + elapsed()))),
      row('Operation Time', () => value(duration(server.meta.uptime_s + elapsed()))),
      row('Mock Version', () => value(`oxvif ${server.meta.version}`)),
    ),
  ];

  const network = () => [
    section(
      'IPv4',
      row('Obtain IP Address', (id) => select(draft, 'interface.ipv4_from_dhcp', [[false, 'Static'], [true, 'DHCP']], { id })),
      row('IP Address', (id) => text(draft, 'interface.ipv4_address', { id })),
      row('Prefix Length', (id) => number(draft, 'interface.ipv4_prefix_length', { id, min: 0, max: 32, step: 1 })),
      row('Default Gateway', (id) => text(draft, 'gateway_ipv4.0', { id })),
    ),
    section(
      'Basic',
      row('Hostname', (id) => text(draft, 'hostname', { id })),
      row('Hostname from DHCP', (id) => checkbox(draft, 'hostname_from_dhcp', { id })),
      row('Interface', () => value(`${draft.interface.name} (${draft.interface.token})`)),
      row('Enabled', (id) => checkbox(draft, 'interface.enabled', { id })),
      row('MTU', (id) => number(draft, 'interface.mtu', { id, min: 68, max: 9000, step: 1 })),
      row('MAC Address', (id) => text(draft, 'interface.mac', { id })),
      row('Discovery', (id) => select(draft, 'discovery_mode', ['Discoverable', 'NonDiscoverable'], { id }), 'What the camera reports; it does not start or stop WS-Discovery.'),
    ),
    empty('These are the values the camera reports over ONVIF. The mock keeps listening on its own address.'),
  ];

  const dns = () => [
    section(
      'DNS',
      row('From DHCP', (id) => checkbox(draft, 'dns.from_dhcp', { id })),
      row('Preferred DNS Server', (id) => text(draft, 'dns.servers.0', { id })),
      row('Alternate DNS Server', (id) => text(draft, 'dns.servers.1', { id })),
    ),
  ];

  const port = () => [
    section(
      'Port',
      grid(
        ['Protocol', 'Enabled', 'Port'],
        draft.protocols.map((protocol) =>
          cells(value(protocol.name), checkbox(protocol, 'enabled'), number(protocol, 'ports.0', { min: 1, max: 65535, step: 1 })),
        ),
      ),
    ),
  ];

  const video = () =>
    draft.video_encoders.map((encoder) => {
      const sizes = (encoder.resolutions || []).map(([width, height]) => [`${width}x${height}`, `${width}×${height}`]);
      const size = { value: `${encoder.width}x${encoder.height}` };
      const resolution = (id) => {
        if (!sizes.length) return [number(encoder, 'width', { id, min: 1, step: 1 }), ' × ', number(encoder, 'height', { min: 1, step: 1 })];
        const element = select(size, 'value', sizes, { id });
        onEdit(element, () => {
          const [width, height] = size.value.split('x').map(Number);
          encoder.width = width;
          encoder.height = height;
          touched();
        });
        return element;
      };
      return section(
        `${encoder.name} (${encoder.token})`,
        row('Name', (id) => text(encoder, 'name', { id })),
        row('Video Compression', (id) => select(encoder, 'encoding', ['H264', 'H265', 'JPEG'], { id })),
        row('Resolution', resolution),
        row('Frame Rate (fps)', (id) => number(encoder, 'frame_rate_limit', { id, min: 0 })),
        row('Bit Rate (kbps)', (id) => number(encoder, 'bitrate_limit', { id, min: 0, step: 1 })),
        row('I Frame Interval', (id) => number(encoder, 'gov_length', { id, min: 0, step: 1 })),
        row('Image Quality', (id) => number(encoder, 'quality', { id, min: 0 })),
        row('Profile', (id) => text(encoder, 'profile', { id })),
      );
    });

  const image = () =>
    draft.imaging_sources.map((source) => {
      const level = { min: 0, max: source.level_max };
      return section(
        `Video Source ${source.source_token}`,
        row('Brightness', (id) => number(source, 'brightness', { id, ...level }), `0 to ${source.level_max}`),
        row('Saturation', (id) => number(source, 'color_saturation', { id, ...level })),
        row('Contrast', (id) => number(source, 'contrast', { id, ...level })),
        row('Sharpness', (id) => number(source, 'sharpness', { id, ...level })),
        row('Exposure', (id) => select(source, 'exposure_mode', ['AUTO', 'MANUAL'], { id })),
        row('White Balance', (id) => select(source, 'white_balance_mode', ['AUTO', 'MANUAL'], { id })),
        row('Backlight Compensation', (id) => select(source, 'backlight_compensation', ['OFF', 'ON'], { id })),
        row('Wide Dynamic Range', (id) => select(source, 'wide_dynamic_range_mode', ['OFF', 'ON'], { id })),
        row('WDR Level', (id) => number(source, 'wide_dynamic_range_level', { id, ...level })),
        row('IR Cut Filter', (id) => select(source, 'ir_cut_filter', ['AUTO', 'ON', 'OFF'], { id })),
        row('Focus', (id) => select(source, 'focus_mode', ['AUTO', 'MANUAL'], { id })),
      );
    });

  const osd = () => {
    const entries = draft.osd.osds;
    if (!entries.length) return [section('OSD', empty('The camera has no OSD.'))];
    return [
      section(
        'OSD',
        grid(
          ['Token', 'Type', 'Position', 'X', 'Y', 'Text', ''],
          entries.map((entry, index) =>
            cells(
              value(entry.token),
              value(entry.text ? entry.text.text_type : entry.osd_type),
              select(entry, 'position_type', ['UpperLeft', 'UpperRight', 'LowerLeft', 'LowerRight', 'Custom']),
              number(entry, 'position_x', { min: -1, max: 1, step: 0.01 }),
              number(entry, 'position_y', { min: -1, max: 1, step: 0.01 }),
              entry.text && entry.text.text_type === 'Plain' ? text(entry, 'text.plain_text') : value(''),
              button('Delete', () => {
                entries.splice(index, 1);
                render();
              }, 'small danger'),
            ),
          ),
        ),
      ),
    ];
  };

  const ptz = () => {
    const channels = Object.entries(draft.ptz.channels);
    if (!channels.length) return [section('PTZ', empty('The camera has no PTZ.'))];
    return channels.map(([name, channel]) =>
      section(
        `PTZ ${name}`,
        row('Pan', (id) => number(channel, 'pan', { id, step: 0.01 })),
        row('Tilt', (id) => number(channel, 'tilt', { id, step: 0.01 })),
        row('Zoom', (id) => number(channel, 'zoom', { id, step: 0.01 })),
        row('Home Pan', (id) => number(channel, 'home_pan', { id, step: 0.01 })),
        row('Home Tilt', (id) => number(channel, 'home_tilt', { id, step: 0.01 })),
        row('Home Zoom', (id) => number(channel, 'home_zoom', { id, step: 0.01 })),
        grid(
          ['Preset', 'Name', 'Pan', 'Tilt', 'Zoom', ''],
          channel.presets.map((preset, index) =>
            cells(
              value(preset.token),
              text(preset, 'name'),
              number(preset, 'pan', { step: 0.01 }),
              number(preset, 'tilt', { step: 0.01 }),
              number(preset, 'zoom', { step: 0.01 }),
              [
                button('Go to', () => {
                  Object.assign(channel, { pan: preset.pan, tilt: preset.tilt, zoom: preset.zoom });
                  render();
                }, 'small'),
                ' ',
                button('Delete', () => {
                  channel.presets.splice(index, 1);
                  render();
                }, 'small danger'),
              ],
            ),
          ),
        ),
        h('div', { class: 'actions' }, button('Add preset at this position', () => {
          const taken = new Set(channel.presets.map((preset) => preset.token));
          let count = channel.presets.length + 1;
          while (taken.has(`Preset_${count}`)) count += 1;
          channel.presets.push({ token: `Preset_${count}`, name: `Preset ${count}`, pan: channel.pan, tilt: channel.tilt, zoom: channel.zoom });
          render();
        })),
      ),
    );
  };

  const stateBadge = (state) => h('span', { class: `state ${state === 'active' ? 'on' : 'off'}` }, state);

  const drive = (token, action) => () =>
    act(() => api('POST', `/mock/digital-input/${encodeURIComponent(token)}/${action}`), `Alarm input ${token}: ${action.replace(/^set\?state=/, '')}`);

  const alarmInput = () => [
    section(
      'Alarm Input',
      draft.digital_inputs.length
        ? grid(
            ['Input', 'Idle State', 'State', 'Trigger'],
            draft.digital_inputs.map((input) =>
              cells(value(input.token), select(input, 'idle_state', ['closed', 'open']), stateBadge(input.logical_state), [
                button('Active', drive(input.token, 'set?state=active'), 'small'),
                ' ',
                button('Inactive', drive(input.token, 'set?state=inactive'), 'small'),
                ' ',
                button('Pulse', drive(input.token, 'pulse'), 'small'),
              ]),
            ),
          )
        : empty('The camera has no alarm input.'),
    ),
    empty('A trigger sends the ONVIF event of a digital input to subscribed clients.'),
  ];

  const alarmOutput = () => [
    section(
      'Alarm Output',
      draft.relay_outputs.length
        ? grid(
            ['Output', 'Mode', 'Delay Time', 'Idle State', 'State'],
            draft.relay_outputs.map((relay) =>
              cells(
                value(relay.token),
                select(relay, 'mode', ['Bistable', 'Monostable']),
                text(relay, 'delay_time'),
                select(relay, 'idle_state', ['closed', 'open']),
                stateBadge(relay.logical_state),
              ),
            ),
          )
        : empty('The camera has no alarm output.'),
    ),
    empty('A client changes the state of an output with SetRelayOutputState.'),
  ];

  const user = () => [
    section(
      'User',
      grid(
        ['No.', 'Username', 'User Type', 'Password', ''],
        draft.users.map((entry, index) =>
          cells(
            value(index + 1),
            text(entry, 'username'),
            select(entry, 'level', ['Administrator', 'Operator', 'User', 'Anonymous']),
            text(entry, 'password', { type: 'password' }),
            button('Delete', () => {
              draft.users.splice(index, 1);
              render();
            }, 'small danger'),
          ),
        ),
      ),
      h('div', { class: 'actions' }, button('Add', () => {
        draft.users.push({ username: '', level: 'User', password: '' });
        render();
      })),
    ),
    empty(server.meta.auth_enforced ? 'The mock checks the login of ONVIF requests against these users.' : 'This mock does not check logins: any ONVIF request is answered.'),
  ];

  const time = () => [
    section(
      'Time',
      row('System Time', () => value(clock(server.meta.unix_time + elapsed())), 'The clock of the computer that runs the mock.'),
      row('Time Zone', (id) => text(draft, 'timezone', { id }), 'POSIX form, such as CST-8.'),
      row('Daylight Saving Time', (id) => checkbox(draft, 'daylight_savings', { id })),
    ),
    section(
      'NTP',
      row('From DHCP', (id) => checkbox(draft, 'ntp.from_dhcp', { id })),
      row('NTP Server 1', (id) => text(draft, 'ntp.servers.0', { id })),
      row('NTP Server 2', (id) => text(draft, 'ntp.servers.1', { id })),
    ),
  ];

  const exportState = () => {
    const link = h('a', {
      href: URL.createObjectURL(new Blob([JSON.stringify(server.state, null, 2)], { type: 'application/json' })),
      download: `${server.state.hostname || 'mock-camera'}-state.json`,
    });
    link.click();
    URL.revokeObjectURL(link.href);
  };

  const importState = (file) =>
    act(async () => api('PUT', STATE, JSON.parse(await file.text())), 'Configuration imported.');

  const maintenance = () => {
    const picker = h('input', { type: 'file', accept: 'application/json,.json', hidden: true });
    picker.addEventListener('change', () => picker.files[0] && importState(picker.files[0]));
    const restore = h('span', {});
    const offer = () => restore.replaceChildren(button('Default', ask, 'danger'));
    const ask = () =>
      restore.replaceChildren(
        'Restore the state the mock started with? ',
        button('Restore', () => act(() => api('POST', '/mock/web/reset'), 'Defaults restored.'), 'danger'),
        ' ',
        button('Cancel', offer),
      );
    offer();
    return {
      plain: true,
      content: [
        section(
          'Config Management',
          row('Restore Defaults', () => restore, 'Also drops waiting faults and the request log.'),
          row('Exporting', () => button('Export', exportState), 'The state as JSON.'),
          row('Importing', () => [button('Import…', () => picker.click()), picker], 'The camera restarts with the imported state.'),
        ),
      ],
    };
  };

  const faults = () => {
    const form = { action: 'GetProfiles', code: 'ter:NotAuthorized', reason: 'Injected fault' };
    const list = h('div', {});
    const show = async () => {
      const { faults: waiting } = await api('GET', '/mock/web/faults');
      list.replaceChildren(
        waiting.length
          ? grid(['Operation', 'Code', 'Reason'], waiting.map((fault) => cells(value(fault.action), value(fault.code), value(fault.reason))))
          : empty('No fault is waiting.'),
      );
    };
    const send = async (path, done) => {
      try {
        await api('POST', path);
        await show();
        toast(done);
      } catch (error) {
        toast(error.message, true);
      }
    };
    show().catch((error) => toast(error.message, true));
    return {
      plain: true,
      content: [
        section(
          'Inject a Fault',
          row('Operation', (id) => text(form, 'action', { id }), 'The next request whose action ends with this fails once.'),
          row('Fault Code', (id) => select(form, 'code', ['ter:NotAuthorized', 'ter:InvalidArgVal', 'ter:ActionNotSupported', 'env:Receiver', 'env:Sender'], { id })),
          row('Reason', (id) => text(form, 'reason', { id })),
          h('div', { class: 'actions' },
            button('Inject', () => send(`/admin/inject_fault?${new URLSearchParams(form)}`, 'Fault injected.'), 'primary'),
            button('Clear All', () => send('/admin/clear_faults', 'Faults cleared.')),
          ),
        ),
        section('Waiting Faults', list),
      ],
    };
  };

  const requests = () => {
    const list = h('div', {}, empty('Loading…'));
    const show = async () => {
      const log = await api('GET', '/mock/web/requests');
      if (!log.recording) {
        list.replaceChildren(empty('This mock does not record requests. Start it with record_requests(true), or with oxvif serve --mock.'));
        return;
      }
      const rows = log.requests
        .slice()
        .reverse()
        .flatMap((request) => {
          const body = h('tr', { hidden: true }, h('td', { colspan: 3 }, h('pre', { class: 'body' }, request.body || '(not well-formed XML)')));
          const line = cells(value(request.number), value(request.action.split('/').pop()), value(request.path));
          line.addEventListener('click', () => {
            body.hidden = !body.hidden;
            line.classList.toggle('open', !body.hidden);
          });
          return [line, body];
        });
      list.replaceChildren(
        empty(`${log.total} kept, ${log.dropped} dropped. The latest ${log.requests.length} are shown; select one to see its body.`),
        rows.length ? grid(['No.', 'Operation', 'Path'], rows) : empty('No request yet.'),
      );
    };
    const run = (work) => () => work().catch((error) => toast(error.message, true));
    run(show)();
    return {
      plain: true,
      content: [
        section('Request Log', list),
        h('div', { class: 'actions' },
          button('Refresh', run(show)),
          button('Clear', run(async () => {
            await api('DELETE', '/mock/web/requests');
            await show();
          })),
        ),
      ],
    };
  };

  const GROUPS = [
    ['Common', [['basic-info', 'Basic Info', basicInfo]]],
    ['Network', [['network', 'Network', network], ['dns', 'DNS', dns], ['port', 'Port', port]]],
    ['Video & Audio', [['video', 'Video', video]]],
    ['Image', [['image', 'Image', image], ['osd', 'OSD', osd]]],
    ['PTZ', [['ptz', 'PTZ', ptz]]],
    ['Events', [['alarm-input', 'Alarm Input', alarmInput], ['alarm-output', 'Alarm Output', alarmOutput]]],
    ['Security', [['user', 'User', user]]],
    ['System', [['time', 'Time', time], ['maintenance', 'Maintenance', maintenance]]],
    ['Testing', [['faults', 'Fault Injection', faults], ['requests', 'Request Log', requests]]],
  ];

  const save = async () => {
    const names = draft.users.map((entry) => entry.username.trim());
    if (names.some((name) => !name) || new Set(names).size !== names.length) {
      return toast('Every user needs a name of its own.', true);
    }
    const patch = {};
    for (const key of Object.keys(draft)) if (!same(draft[key], server.state[key])) patch[key] = draft[key];
    try {
      accept(await api('PATCH', STATE, patch));
      render();
      toast('Saved.');
    } catch (error) {
      toast(error.message, true);
    }
    return undefined;
  };

  const setup = (pageId) => {
    const sidebar = h('nav', { class: 'sidebar', 'aria-label': 'Setup' });
    let page = null;
    for (const [group, items] of GROUPS) {
      const open = items.some(([id]) => id === pageId);
      sidebar.append(h('h2', { class: open ? 'active' : '' }, group));
      for (const [id, title, make] of items) {
        const active = id === pageId;
        if (active) page = { title, make };
        sidebar.append(h('a', { href: `#/setup/${id}`, class: active ? 'active' : '' }, title));
      }
    }
    if (!page) {
      location.hash = '#/setup/basic-info';
      return h('div', {});
    }
    const made = page.make();
    const plain = !Array.isArray(made);
    const content = h('div', { class: 'content' }, h('h1', {}, page.title), plain ? made.content : made);
    if (!plain) {
      content.append(
        h('div', { class: 'actions' },
          h('button', { class: 'button primary', type: 'button', id: 'save', disabled: !isDirty(), onclick: save }, 'Save'),
          button('Refresh', async () => {
            try {
              await load();
              render();
            } catch (error) {
              toast(error.message, true);
            }
          }),
        ),
      );
    }
    return h('div', { class: 'setup' }, sidebar, content);
  };

  const live = () => {
    const profiles = draft.profiles.profiles;
    const picked = { token: live.token && profiles.some((p) => p.token === live.token) ? live.token : profiles[0] && profiles[0].token };
    const picture = h('img', { alt: 'Picture of the mock camera', src: `/mock/snapshot.jpg?${Date.now()}` });
    timers.push(setInterval(() => (picture.src = `/mock/snapshot.jpg?${Date.now()}`), LIVE_MS));
    const caption = () => {
      const profile = profiles.find((p) => p.token === picked.token);
      if (!profile) return 'The camera has no profile.';
      const encoder = draft.video_encoders.find((e) => e.token === profile.video_encoder_config_token);
      const stream = encoder
        ? `${encoder.encoding} ${encoder.width}×${encoder.height} at ${encoder.frame_rate_limit} fps, ${encoder.bitrate_limit} kbps`
        : 'no video encoder';
      return `${profile.name} (${profile.token}): ${stream}. The picture is a test pattern, the same for every profile.`;
    };
    return h(
      'div',
      { class: 'live' },
      h('div', { class: 'live-bar' }, profiles.map((profile) =>
        button(profile.name, () => {
          live.token = profile.token;
          render();
        }, profile.token === picked.token ? 'active' : ''),
      )),
      h('div', { class: 'live-frame' }, picture),
      h('div', { class: 'live-caption' }, caption()),
    );
  };

  const render = () => {
    timers.forEach(clearInterval);
    timers = [];
    nextId = 0;
    const [, tab, pageId] = location.hash.split('/');
    const isLive = tab !== 'setup';
    document.querySelectorAll('.tabs a').forEach((link) => link.classList.toggle('active', link.dataset.tab === (isLive ? 'live' : 'setup')));
    document.getElementById('device').replaceChildren(
      h('span', {}, `${draft.info.model} · ${draft.hostname}`),
      h('span', { class: 'badge' }, server.meta.auth_enforced ? 'Logins checked' : 'Logins not checked'),
    );
    const notice = document.getElementById('notice');
    notice.hidden = !server.meta.replays_recording;
    notice.textContent = 'This camera answers from a recording of a real camera. A change here shows only in what was not recorded.';
    document.getElementById('main').replaceChildren(isLive ? live() : setup(pageId));
    if (!isLive) {
      timers.push(
        setInterval(async () => {
          // Leave a page alone while somebody edits it. The controls on the page
          // write into `draft`, so a new draft always comes with a new page.
          const busy = () => {
            const focused = document.activeElement;
            return isDirty() || document.hidden || (focused && focused.matches('.content input, .content select'));
          };
          if (busy()) return;
          try {
            const fresh = await api('GET', STATE);
            if (busy()) return;
            if (!same(fresh.state, server.state) || ['basic-info', 'time'].includes(pageId)) {
              accept(fresh);
              render();
            }
          } catch (error) {
            // The next tick tries again.
          }
        }, REFRESH_MS),
      );
    }
  };

  window.addEventListener('hashchange', () => {
    if (!server) return;
    // Edits that were not saved stay on their page only.
    draft = clone(server.state);
    render();
  });

  load()
    .then(() => {
      if (!location.hash) location.hash = '#/live';
      else render();
    })
    .catch((error) => {
      document.getElementById('main').replaceChildren(h('p', { class: 'loading' }, `The mock did not answer: ${error.message}`));
    });
})();
