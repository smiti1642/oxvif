// The few things the page needs to make elements.

const REVOKE_AFTER_MS = 1000;

/**
 * Make an element.
 *
 * Text becomes a text node and never markup, and a listener has to be a
 * function. So a value that a client wrote into the camera, such as a hostname
 * or a user name, can only ever show as text.
 * @template {keyof HTMLElementTagNameMap} K
 * @param {K} tag
 * @param {Record<string, unknown> | null} [props] `class`, attributes, and
 *   `on…` listeners. `true` sets an attribute without a value; `false`, `null`
 *   and `undefined` set none.
 * @param {...unknown} children Nodes and text, in lists of any depth. `null`,
 *   `undefined` and `false` are left out.
 * @returns {HTMLElementTagNameMap[K]}
 */
export function h(tag, props, ...children) {
  const element = document.createElement(tag);
  for (const [name, value] of Object.entries(props ?? {})) {
    if (name.startsWith('on')) {
      if (typeof value !== 'function') throw new TypeError(`${name} of <${tag}> has to be a function`);
      element.addEventListener(name.slice(2), /** @type {EventListener} */ (value));
    } else if (name === 'class') {
      element.className = String(value);
    } else if (value === true) {
      element.setAttribute(name, '');
    } else if (value !== false && value != null) {
      element.setAttribute(name, String(value));
    }
  }
  for (const child of children.flat(Infinity)) {
    if (child == null || child === false) continue;
    element.append(child instanceof Node ? child : String(child));
  }
  return element;
}

/**
 * The element of the page with this id. The page is one fixed file, so a
 * missing element is a mistake in it.
 * @param {string} id
 */
export function byId(id) {
  const element = document.getElementById(id);
  if (!element) throw new Error(`The page has no #${id}.`);
  return element;
}

/**
 * Hand text to the person as a file.
 * @param {string} name
 * @param {string} text
 * @param {string} type The media type of the file.
 */
export function download(name, text, type) {
  const url = URL.createObjectURL(new Blob([text], { type }));
  h('a', { href: url, download: name }).click();
  // The browser reads the address after the click returns.
  setTimeout(() => URL.revokeObjectURL(url), REVOKE_AFTER_MS);
}
