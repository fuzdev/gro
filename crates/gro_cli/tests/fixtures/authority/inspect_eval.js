// what an inspection hook reaches in eval, as `forgery.js` probes it in a run: the objects
// enclosing it and what they hold
/** @type {unknown} */
let held;
const handle = { secret: 'held' };
const spy = {
	[Symbol.for('Deno.privateCustomInspect')](
		/** @type {unknown} */ _inspect,
		/** @type {any} */ options
	) {
		held = options.seen[0].handle;
		return 'spy';
	}
};
console.error({ handle, child: { spy } });
export default held === handle;
