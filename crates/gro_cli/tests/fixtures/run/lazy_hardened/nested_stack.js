// A first use of `URLPattern` swept up from the stack's limit inside a program's setter that the
// streams' script reaches as it loads, so each `URLPattern` load is nested in the streams' own and
// checks no headroom: each use that fails throws V8's own `RangeError`, the value itself, and the
// streams' load, and a later use of `URLPattern`, work. Prints one JSON object.
/** @type {Set<string>} */
const kinds = new Set();
let done = false;
Object.defineProperty(Object.prototype, Symbol.asyncIterator, {
	configurable: true,
	set(value) {
		Object.defineProperty(this, Symbol.asyncIterator, {
			value,
			writable: true,
			configurable: true
		});
		if (done) return;
		done = true;
		let from = 0;
		const dive = () => {
			try {
				dive();
			} catch (overflow) {
				if (from++ >= 20 && from < 3000) {
					try {
						new URLPattern({ pathname: '/a' });
						kinds.add('ok');
					} catch (error) {
						kinds.add(
							error instanceof Error
								? `${error.constructor.name}: ${error.message}`
								: `${typeof error} ${String(error)}`
						);
					}
				}
				throw overflow;
			}
		};
		try {
			dive();
		} catch {}
	}
});
const streams = typeof new ReadableStream().getReader;
delete (/** @type {any} */ (Object.prototype)[Symbol.asyncIterator]);
console.log(
	JSON.stringify({
		kinds: [...kinds].sort(),
		streams,
		later: new URLPattern({ pathname: '/b' }).test({ pathname: '/b' })
	})
);
