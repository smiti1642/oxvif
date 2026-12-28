// What the page knows of the mock.

import { diff, equal } from './patch.mjs';

/**
 * The `DeviceState` of the mock as JSON. Rust defines its shape
 * (`src/mock/state.rs`); the page reads it without a second definition.
 * @typedef {Record<string, any>} DeviceState
 */

/**
 * What the mock says about itself next to the state.
 * @typedef {object} Meta
 * @property {string} address
 * @property {string} version
 * @property {boolean} auth_enforced
 * @property {boolean} records_requests
 * @property {boolean} replays_recording
 * @property {number} uptime_s
 * @property {number} unix_time
 * @property {{ profile: string, address: string, plays: boolean }[]} streams
 *   The profiles that have a stream address. `plays` is false where the test
 *   picture cannot have the size of the encoder.
 * @property {string | null} video_file The file that plays in place of the
 *   test picture.
 */

/** @typedef {{ state: DeviceState, meta: Meta }} Snapshot */

/**
 * The state as last read from the mock, and the copy of it that the controls
 * of a page edit.
 */
export class Store {
  /** @type {Snapshot | null} */
  #snapshot = null;
  /** @type {DeviceState} */
  #draft = {};
  #readAt = 0;
  #issued = 0;
  #accepted = 0;
  #onDraft;
  #now;

  /**
   * @param {object} [options]
   * @param {() => void} [options.onDraft] Called when the draft was replaced.
   *   Controls write into the draft they were made for, so whoever shows them
   *   has to make them again.
   * @param {() => number} [options.now] The clock, in milliseconds.
   */
  constructor({ onDraft = () => {}, now = Date.now } = {}) {
    this.#onDraft = onDraft;
    this.#now = now;
  }

  /** Whether the mock has answered at least once. */
  get loaded() {
    return this.#snapshot !== null;
  }

  /** The state as last read. Nobody changes it; edits go to `draft`. */
  get state() {
    return this.#current().state;
  }

  get meta() {
    return this.#current().meta;
  }

  get draft() {
    return this.#draft;
  }

  get dirty() {
    return !equal(this.#draft, this.state);
  }

  /** Whole seconds since the state was read: what a time of `meta` lacks by now. */
  get age() {
    return Math.floor((this.#now() - this.#readAt) / 1000);
  }

  /**
   * Whether `state` is something else than what was last read.
   * @param {DeviceState} state
   */
  differs(state) {
    return !equal(state, this.state);
  }

  /** The edits of the draft as a merge patch. */
  patch() {
    return diff(this.state, this.#draft) ?? {};
  }

  /** The number of a request that is about to be sent; `accept` takes it back. */
  ticket() {
    this.#issued += 1;
    return this.#issued;
  }

  /**
   * Take what the mock answered, and start a new draft from it.
   *
   * Answers can arrive out of order. One whose request was sent before a
   * request that is already answered is left out, so an old reading never
   * replaces a newer one.
   * @param {Snapshot} snapshot
   * @param {number} [ticket] From `ticket`, taken before the request was sent.
   * @returns {boolean} Whether the answer was taken.
   */
  accept(snapshot, ticket = this.ticket()) {
    if (ticket < this.#accepted) return false;
    this.#accepted = ticket;
    this.#snapshot = snapshot;
    this.#readAt = this.#now();
    this.#startDraft();
    return true;
  }

  discard() {
    this.#startDraft();
  }

  #startDraft() {
    this.#draft = structuredClone(this.state);
    this.#onDraft();
  }

  #current() {
    if (this.#snapshot === null) throw new Error('The state of the mock was not read yet.');
    return this.#snapshot;
  }
}
