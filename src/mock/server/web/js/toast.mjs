// The line at the bottom of the page that says what just happened.

const SHOWN_MS = 2200;
const PROBLEM_SHOWN_MS = 6000;

/** @param {HTMLElement} element */
export function createToast(element) {
  /** @type {ReturnType<typeof setTimeout> | undefined} */
  let timer;

  /**
   * @param {string} message
   * @param {boolean} isProblem
   */
  const show = (message, isProblem) => {
    element.textContent = message;
    element.classList.toggle('error', isProblem);
    element.setAttribute('aria-live', isProblem ? 'assertive' : 'polite');
    element.hidden = false;
    clearTimeout(timer);
    timer = setTimeout(() => {
      element.hidden = true;
    }, isProblem ? PROBLEM_SHOWN_MS : SHOWN_MS);
  };

  return {
    /** @param {string} message */
    say: (message) => show(message, false),
    /** @param {unknown} problem An error, or what to say. */
    fail: (problem) => show(problem instanceof Error ? problem.message : String(problem), true),
  };
}

/** @typedef {ReturnType<typeof createToast>} Toast */
