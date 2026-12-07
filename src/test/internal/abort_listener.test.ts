import { assert, test } from 'vitest';

import { dispose_abort_listener, listen_for_abort } from '#lib/internal/abort_listener.ts';

// `instanceof` passes through the prototype, and the brand checks never run on the proxy
const forge_signal = (methods: Record<string, () => unknown>): AbortSignal =>
	new Proxy(Object.create(AbortSignal.prototype), {
		get: (target, key) => {
			if (key === 'aborted') return false;
			if (typeof key === 'string' && key in methods) return methods[key];
			return Reflect.get(target, key);
		}
	});

test('`listen_for_abort` hears an abort that an earlier listener stops propagating', () => {
	const controller = new AbortController();
	controller.signal.addEventListener('abort', (event) => event.stopImmediatePropagation());
	let heard = 0;
	listen_for_abort(controller.signal, () => heard++);
	controller.abort();
	assert.strictEqual(heard, 1);
});

test("`listen_for_abort`'s disposal removes the listener", () => {
	const controller = new AbortController();
	let heard = 0;
	const listener = listen_for_abort(controller.signal, () => heard++);
	listener[Symbol.dispose]();
	controller.abort();
	assert.strictEqual(heard, 0);
});

test('`listen_for_abort` refuses a forged signal that takes no listener as a `TypeError`', () => {
	const forged = new Error('forged');
	const signal = forge_signal({
		addEventListener: () => {
			throw forged;
		}
	});
	let error: unknown;
	try {
		listen_for_abort(signal, () => undefined);
	} catch (e) {
		error = e;
	}
	assert(error instanceof TypeError);
	assert.strictEqual(error.message, '`signal` is an `AbortSignal`');
	assert.strictEqual(error.cause, forged);
});

test("`dispose_abort_listener` swallows a forged signal's throwing removal, and takes `null`", () => {
	const signal = forge_signal({
		addEventListener: () => undefined,
		removeEventListener: () => {
			throw new Error('forged');
		}
	});
	const listener = listen_for_abort(signal, () => undefined);
	dispose_abort_listener(listener);
	dispose_abort_listener(null);
});

test('`dispose_abort_listener` removes the listener', () => {
	const controller = new AbortController();
	let heard = 0;
	dispose_abort_listener(listen_for_abort(controller.signal, () => heard++));
	controller.abort();
	assert.strictEqual(heard, 0);
});
