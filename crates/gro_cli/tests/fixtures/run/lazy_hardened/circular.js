// A load of the streams' script from inside its own top level, through a setter on
// `Object.prototype` that script reaches and a `CompressionStream`, whose script loads the streams:
// the isolate isn't terminating, so the inner use throws `deno_core`'s error for the circular load,
// which the program catches.
let caught = 'none';
let once = true;
Object.defineProperty(Object.prototype, Symbol.asyncIterator, {
	configurable: true,
	set() {
		if (!once) return;
		once = false;
		try {
			new CompressionStream('gzip');
			caught = 'returned';
		} catch (error) {
			caught = String(error);
		}
	}
});
new ReadableStream();
console.log(caught);
