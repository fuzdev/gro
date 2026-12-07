// what an inspection hook reaches in eval, as `forgery.js` probes it in a run: an opaque token
// for the objects enclosing it, which holds none of them
/** @type {unknown} */
let held = 'not reached';
const handle = { secret: 'held' };
const spy = {
	[Symbol.for('Deno.privateCustomInspect')](
		/** @type {unknown} */ _inspect,
		/** @type {any} */ options
	) {
		const token = options.seen;
		for (const found of [token[0], ...Object.values(token), ...Reflect.ownKeys(token)]) {
			if (found?.handle === handle) held = 'reached';
		}
		return 'spy';
	}
};
console.error({ handle, child: { spy } });
export default held;
