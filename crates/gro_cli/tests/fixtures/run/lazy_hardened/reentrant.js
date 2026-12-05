// A program's code that the streams' script reaches as it loads, a setter on `Object.prototype` its
// top level assigns through, using a global of the streams there: that use throws its own error,
// and the load and a later use work. Prints one JSON object.
/** @type {Array<string>} */
const seen = [];
Object.defineProperty(Object.prototype, Symbol.asyncIterator, {
	configurable: true,
	set() {
		try {
			void WritableStream;
			seen.push('used');
		} catch (error) {
			seen.push(`${error.constructor.name}: ${error.message}`);
		}
	}
});
const first = typeof ReadableStream;
delete (/** @type {any} */ (Object.prototype)[Symbol.asyncIterator]);
console.log(JSON.stringify({ seen: [...new Set(seen)], first, later: typeof WritableStream }));
