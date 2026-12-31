// The requests that the page sends to the mock. None of them is ONVIF: they are
// the HTTP hooks of the mock, on the address that served the page.

/** @import { DeviceState, Snapshot } from './store.mjs' */

/**
 * @typedef {object} Fault
 * @property {string} action
 * @property {string} code
 * @property {string | null} [subcode] The ONVIF error under the code, as a
 *   camera sends one. A fault without it is the code alone.
 * @property {string} reason
 */

/**
 * @typedef {object} RequestLog
 * @property {boolean} recording
 * @property {number} total
 * @property {number} dropped
 * @property {{ number: number, action: string, path: string, body: string }[]} requests
 */

const STATE = '/mock/web/state';
const TIMEOUT_MS = 10_000;

/** A request that the mock refused, or that got no answer. */
export class ApiError extends Error {
  /**
   * @param {string} message
   * @param {number} status The HTTP status, or 0 when no answer came.
   */
  constructor(message, status) {
    super(message);
    this.name = 'ApiError';
    this.status = status;
  }
}

/**
 * @param {string} text
 * @returns {any}
 */
function parse(text) {
  if (!text) return null;
  try {
    return JSON.parse(text);
  } catch {
    return text;
  }
}

/**
 * @param {typeof fetch} send
 * @param {string} method
 * @param {string} path
 * @param {unknown} [body]
 * @returns {Promise<any>}
 */
async function request(send, method, path, body) {
  let response;
  let text;
  try {
    response = await send(path, {
      method,
      cache: 'no-store',
      headers: body === undefined ? {} : { 'Content-Type': 'application/json' },
      body: body === undefined ? undefined : JSON.stringify(body),
      signal: AbortSignal.timeout(TIMEOUT_MS),
    });
    text = await response.text();
  } catch (error) {
    const late = error instanceof Error && error.name === 'TimeoutError';
    throw new ApiError(late ? 'The mock took too long to answer.' : 'The mock did not answer.', 0);
  }
  const answer = parse(text);
  if (!response.ok) {
    const reason = typeof answer?.error === 'string' ? answer.error : text;
    throw new ApiError(reason || response.statusText || `HTTP ${response.status}`, response.status);
  }
  return answer;
}

/** @param {typeof fetch} [send] What sends a request; the tests pass their own. */
export function createApi(send = fetch) {
  /**
   * @param {string} method
   * @param {string} path
   * @param {unknown} [body]
   */
  const call = (method, path, body) => request(send, method, path, body);
  /** @param {string} token */
  const input = (token) => `/mock/digital-input/${encodeURIComponent(token)}`;

  return {
    /** @returns {Promise<Snapshot>} */
    readState: () => call('GET', STATE),
    /**
     * @param {unknown} patch A JSON merge patch of the state.
     * @returns {Promise<Snapshot>}
     */
    patchState: (patch) => call('PATCH', STATE, patch),
    /**
     * @param {DeviceState} state
     * @returns {Promise<Snapshot>}
     */
    replaceState: (state) => call('PUT', STATE, state),
    /** Back to the state at startup, without waiting faults and recorded requests. */
    reset: () => call('POST', '/mock/web/reset'),

    /** @returns {Promise<Fault[]>} The faults that wait for a request. */
    readFaults: async () => (await call('GET', '/mock/web/faults')).faults,
    /** @param {Fault} fault */
    injectFault: ({ action, code, subcode, reason }) => {
      const query = new URLSearchParams({ action, code, reason });
      if (subcode) query.set('subcode', subcode);
      return call('POST', `/admin/inject_fault?${query}`);
    },
    clearFaults: () => call('POST', '/admin/clear_faults'),

    /** @returns {Promise<RequestLog>} */
    readRequests: () => call('GET', '/mock/web/requests'),
    clearRequests: () => call('DELETE', '/mock/web/requests'),

    /**
     * @param {string} token
     * @param {boolean} active
     */
    setInput: (token, active) =>
      call('POST', `${input(token)}/set?state=${active ? 'active' : 'inactive'}`),
    /** @param {string} token */
    pulseInput: (token) => call('POST', `${input(token)}/pulse`),

    /** The address of the picture, new on every call so that no cache answers. */
    pictureUrl: () => `/mock/snapshot.jpg?${Date.now()}`,
  };
}

/** @typedef {ReturnType<typeof createApi>} Api */
