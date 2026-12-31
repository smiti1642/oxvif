import { actions, button, cells, grid, note, row, section, select, text, value } from '../controls.mjs';
import { h } from '../dom.mjs';
import { faultName, faultOf, operationOf } from '../format.mjs';

/**
 * @import { RequestLog } from '../api.mjs'
 * @import { Page } from './index.mjs'
 */

/**
 * The faults that the form offers, each as a camera sends it: the SOAP code,
 * and under it the ONVIF error if there is one.
 */
const FAULTS = [
  'env:Sender / ter:NotAuthorized',
  'env:Sender / ter:InvalidArgVal',
  'env:Receiver / ter:ActionNotSupported',
  'env:Receiver',
  'env:Sender',
];

/**
 * What the form holds. It is no part of the state of the camera, so it lives
 * here and is still there when the page is drawn again.
 */
const faultForm = { action: 'GetProfiles', fault: FAULTS[0], reason: 'Injected fault' };

/** @type {Page} */
export const faults = {
  id: 'faults',
  title: 'Fault Injection',
  tool: true,
  view: ({ api, attempt }) => {
    const list = h('div');
    const show = async () => {
      const waiting = await api.readFaults();
      list.replaceChildren(
        waiting.length
          ? grid(
              ['Operation', 'Code', 'Reason'],
              waiting.map((fault) => cells(value(fault.action), value(faultName(fault)), value(fault.reason))),
            )
          : note('No fault is waiting.'),
      );
    };
    /**
     * @param {() => Promise<unknown>} change
     * @param {string} done
     */
    const send = (change, done) =>
      attempt(async () => {
        await change();
        await show();
      }, done);
    attempt(show);
    return [
      section(
        'Inject a Fault',
        row('Operation', text(faultForm, 'action'), 'The next request whose action ends with this fails once.'),
        row('Fault Code', select(faultForm, 'fault', FAULTS)),
        row('Reason', text(faultForm, 'reason')),
        actions(
          button(
            'Inject',
            () =>
              send(
                () =>
                  api.injectFault({
                    action: faultForm.action,
                    ...faultOf(faultForm.fault),
                    reason: faultForm.reason,
                  }),
                'Fault injected.',
              ),
            'primary',
          ),
          button('Clear All', () => send(api.clearFaults, 'Faults cleared.')),
        ),
      ),
      section('Waiting Faults', list),
    ];
  },
};

/**
 * A request as two lines of the table: what it was, and its body, which the
 * name of the operation opens and closes.
 * @param {RequestLog['requests'][number]} request
 */
function requestLines(request) {
  const body = h(
    'tr',
    { hidden: true },
    h('td', { colspan: 3 }, h('pre', { class: 'body' }, request.body || '(not well-formed XML)')),
  );
  const opener = h('button', { class: 'link', type: 'button', 'aria-expanded': 'false' }, operationOf(request.action));
  const line = cells(value(request.number), opener, value(request.path));
  opener.addEventListener('click', () => {
    body.hidden = !body.hidden;
    opener.setAttribute('aria-expanded', String(!body.hidden));
    line.classList.toggle('open', !body.hidden);
  });
  return [line, body];
}

/** @type {Page} */
export const requests = {
  id: 'requests',
  title: 'Request Log',
  tool: true,
  view: ({ api, attempt }) => {
    const list = h('div', null, note('Loading…'));
    const show = async () => {
      const log = await api.readRequests();
      if (!log.recording) {
        list.replaceChildren(
          note('This mock does not record requests. Start it with record_requests(true), or with oxvif serve --mock.'),
        );
        return;
      }
      const lines = [...log.requests].reverse().flatMap(requestLines);
      list.replaceChildren(
        note(
          `${log.total} kept, ${log.dropped} dropped. The latest ${log.requests.length} are shown; select one to see its body.`,
        ),
        lines.length ? grid(['No.', 'Operation', 'Path'], lines) : note('No request yet.'),
      );
    };
    attempt(show);
    return [
      section('Request Log', list),
      actions(
        button('Refresh', () => attempt(show)),
        button('Clear', () =>
          attempt(async () => {
            await api.clearRequests();
            await show();
          }),
        ),
      ),
    ];
  },
};
