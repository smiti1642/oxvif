// How the page writes times, names and operations.

const DAY_S = 86400;
const HOUR_S = 3600;
const MINUTE_S = 60;
const FILE_NAME_LENGTH = 64;

/**
 * A point in time as `2026-12-24 08:05:39 UTC`.
 * @param {number} unixSeconds
 */
export function clock(unixSeconds) {
  return new Date(unixSeconds * 1000).toISOString().replace('T', ' ').replace(/\..*/, ' UTC');
}

/**
 * A length of time as `1 d 2 h 3 min`.
 * @param {number} seconds
 */
export function duration(seconds) {
  const days = Math.floor(seconds / DAY_S);
  const hours = Math.floor((seconds % DAY_S) / HOUR_S);
  const minutes = Math.floor((seconds % HOUR_S) / MINUTE_S);
  return `${days} d ${hours} h ${minutes} min`;
}

/**
 * The name of the file that holds an exported state. The hostname is whatever
 * a client wrote into the camera, so only plain characters are kept.
 * @param {unknown} hostname
 */
export function stateFileName(hostname) {
  const plain = String(hostname ?? '')
    .replace(/[^A-Za-z0-9._-]+/g, '-')
    .replace(/^[.-]+|[.-]+$/g, '')
    .slice(0, FILE_NAME_LENGTH);
  return `${plain || 'mock-camera'}-state.json`;
}

/**
 * `GetProfiles` out of `http://www.onvif.org/ver10/media/wsdl/GetProfiles`.
 * @param {string} action
 */
export function operationOf(action) {
  return action.slice(action.lastIndexOf('/') + 1);
}
