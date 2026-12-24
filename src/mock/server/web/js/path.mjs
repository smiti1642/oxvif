// Dotted paths into the state document, such as `interface.mtu` or `dns.servers.0`.

const UNSAFE = new Set(['__proto__', 'prototype', 'constructor']);

/**
 * The keys of a path. A path is written in the page, never read from the mock,
 * so one that could reach the prototype of an object is a mistake in the page.
 * @param {string} path
 * @returns {string[]}
 */
function keysOf(path) {
  const keys = path.split('.');
  if (keys.some((key) => key === '' || UNSAFE.has(key))) {
    throw new TypeError(`"${path}" is no path into the state`);
  }
  return keys;
}

/** @param {string} key */
const isIndex = (key) => /^\d+$/.test(key);

/**
 * The value at `path`, or `undefined` when a step on the way is missing.
 * @param {unknown} root
 * @param {string} path
 * @returns {any}
 */
export function read(root, path) {
  /** @type {any} */
  let value = root;
  for (const key of keysOf(path)) {
    if (value == null || !Object.hasOwn(value, key)) return undefined;
    value = value[key];
  }
  return value;
}

/**
 * Set the value at `path`. A missing step becomes an object, or a list when
 * the key after it is an index.
 * @param {any} root
 * @param {string} path
 * @param {unknown} value
 */
export function write(root, path, value) {
  const keys = keysOf(path);
  let target = root;
  keys.slice(0, -1).forEach((key, index) => {
    if (target[key] == null) target[key] = isIndex(keys[index + 1]) ? [] : {};
    target = target[key];
  });
  target[keys[keys.length - 1]] = value;
}
