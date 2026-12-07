/**
 * The abort listener the Node spawn, watch, and net host modules take from a caller's signal.
 *
 * Copies `addAbortListener` at load, as the host modules copy the Node functions they call,
 * so a later patch of `node:events` can't change which listener a signal gets.
 *
 * @module
 */

import * as node_events from 'node:events';

// a listener that `stopImmediatePropagation` can't reach, which a plain `addEventListener` isn't
const { addAbortListener } = node_events as unknown as {
	addAbortListener: (signal: AbortSignal, listener: () => void) => Disposable;
};

/**
 * Listens for `signal`'s abort, surviving `stopImmediatePropagation`.
 * @throws `TypeError` - for a forged signal, one `instanceof` passes that can't take a listener
 */
export const listen_for_abort = (signal: AbortSignal, listener: () => void): Disposable => {
	try {
		return addAbortListener(signal, listener);
	} catch (error) {
		throw new TypeError('`signal` is an `AbortSignal`', { cause: error });
	}
};

/**
 * Disposes `listener` and never throws, so a forged signal's `removeEventListener` can't crash the host from an event.
 */
export const dispose_abort_listener = (listener: Disposable | null): void => {
	try {
		listener?.[Symbol.dispose]();
	} catch {
		// nothing to report and nothing left to clean up
	}
};
