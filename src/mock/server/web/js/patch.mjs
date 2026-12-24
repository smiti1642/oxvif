// JSON merge patches (RFC 7396): the form in which the page sends a change.

/**
 * @param {unknown} value
 * @returns {value is Record<string, unknown>}
 */
function isObject(value) {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

/**
 * Whether two JSON values are the same, whatever the order of their members.
 * @param {unknown} a
 * @param {unknown} b
 * @returns {boolean}
 */
export function equal(a, b) {
  if (a === b) return true;
  if (Array.isArray(a) && Array.isArray(b)) {
    return a.length === b.length && a.every((item, index) => equal(item, b[index]));
  }
  if (isObject(a) && isObject(b)) {
    const keys = Object.keys(a);
    return (
      keys.length === Object.keys(b).length &&
      keys.every((key) => Object.hasOwn(b, key) && equal(a[key], b[key]))
    );
  }
  return false;
}

/**
 * The merge patch that turns `before` into `after`, or `undefined` when they
 * are the same.
 *
 * Objects are compared member by member, so the patch names only what changed
 * and leaves alone what somebody else changed in the meantime. A list is sent
 * as a whole and a member that is gone becomes `null`: a merge patch can say
 * nothing finer.
 * @param {unknown} before
 * @param {unknown} after
 * @returns {unknown}
 */
export function diff(before, after) {
  if (!isObject(before) || !isObject(after)) return equal(before, after) ? undefined : after;
  /** @type {Record<string, unknown>} */
  const patch = {};
  for (const key of Object.keys(before)) {
    if (!Object.hasOwn(after, key) || after[key] === undefined) patch[key] = null;
  }
  for (const [key, value] of Object.entries(after)) {
    if (value === undefined) continue;
    const change = Object.hasOwn(before, key) ? diff(before[key], value) : value;
    if (change !== undefined) patch[key] = change;
  }
  return Object.keys(patch).length ? patch : undefined;
}
