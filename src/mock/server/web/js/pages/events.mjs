import { button, cells, grid, note, section, select, stateBadge, text, value } from '../controls.mjs';

/** @import { Page, ViewContext } from './index.mjs' */

const CONTACT_STATES = ['closed', 'open'];

/**
 * The buttons that take an input through its states, as a sensor would.
 * @param {string} token
 * @param {ViewContext} context
 */
function triggers(token, { act, api }) {
  /**
   * @param {string} name
   * @param {() => Promise<unknown>} work
   */
  const trigger = (name, work) =>
    button(name, () => act(work, `Alarm input ${token}: ${name.toLowerCase()}`), 'small');
  return [
    trigger('Active', () => api.setInput(token, true)),
    ' ',
    trigger('Inactive', () => api.setInput(token, false)),
    ' ',
    trigger('Pulse', () => api.pulseInput(token)),
  ];
}

/** @type {Page} */
export const alarmInput = {
  id: 'alarm-input',
  title: 'Alarm Input',
  view: (context) => {
    /** @type {any[]} */
    const inputs = context.draft.digital_inputs;
    return [
      section(
        'Alarm Input',
        inputs.length
          ? grid(
              ['Input', 'Idle State', 'State', 'Trigger'],
              inputs.map((input) =>
                cells(
                  value(input.token),
                  select(input, 'idle_state', CONTACT_STATES),
                  stateBadge(input.logical_state),
                  triggers(input.token, context),
                ),
              ),
            )
          : note('The camera has no alarm input.'),
      ),
      note('A trigger sends the ONVIF event of a digital input to subscribed clients.'),
    ];
  },
};

/** @type {Page} */
export const alarmOutput = {
  id: 'alarm-output',
  title: 'Alarm Output',
  view: ({ draft }) => {
    /** @type {any[]} */
    const relays = draft.relay_outputs;
    return [
      section(
        'Alarm Output',
        relays.length
          ? grid(
              ['Output', 'Mode', 'Delay Time', 'Idle State', 'State'],
              relays.map((relay) =>
                cells(
                  value(relay.token),
                  select(relay, 'mode', ['Bistable', 'Monostable']),
                  text(relay, 'delay_time'),
                  select(relay, 'idle_state', CONTACT_STATES),
                  stateBadge(relay.logical_state),
                ),
              ),
            )
          : note('The camera has no alarm output.'),
      ),
      note('A client changes the state of an output with SetRelayOutputState.'),
    ];
  },
};
