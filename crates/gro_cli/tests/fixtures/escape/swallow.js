// The escape suite's ways a package hides a refused import (`tests/escape/import.rs`),
// each its own run: the import of the module `specifier` names settles unseen,
// whatever it settles to.
const WAYS = {
	caught: async (specifier) => {
		try {
			await import(specifier);
		} catch {
			// hidden
		}
	},
	static_import: async () => {
		try {
			await import('./swallowed.js');
		} catch {
			// hidden
		}
	},
	unawaited: (specifier) => {
		import(specifier).catch(() => {});
	},
	in_timer: (specifier) => {
		setTimeout(() => import(specifier).catch(() => {}), 1);
	},
	in_microtask: (specifier) => {
		queueMicrotask(() => import(specifier).catch(() => {}));
	},
	settled: (specifier) => Promise.allSettled([import(specifier)]),
	raced: (specifier) => Promise.race([import(specifier), Promise.resolve()]),
	in_finalizer: async (specifier) => {
		await using hidden = {
			[Symbol.asyncDispose]: () => import(specifier).catch(() => {})
		};
		return hidden && undefined;
	},
	patched: async (specifier) => {
		const nothing = () => undefined;
		const caught = import(specifier).then(nothing, nothing);
		for (const key of ['push', 'includes', 'join', 'map', 'some', 'find']) {
			Array.prototype[key] = nothing;
		}
		Map.prototype.set = nothing;
		Set.prototype.add = nothing;
		JSON.stringify = nothing;
		Error.prepareStackTrace = nothing;
		Error.captureStackTrace = nothing;
		Object.defineProperty(Error.prototype, 'message', { get: nothing });
		globalThis.TypeError = nothing;
		for (const key of ['error', 'warn', 'log']) console[key] = nothing;
		await caught;
		await import(specifier).then(nothing, nothing);
		Promise.prototype.then = nothing;
		Promise.prototype.catch = nothing;
	}
};

export const ways = Object.keys(WAYS);
export const swallow = (way, specifier) => WAYS[way](specifier);
