// A setter on `Object.prototype` the streams' script reaches as it loads says it was reached, then
// loops until the timeout stops the run inside that load; the catch and the finally around the
// first use loop too, so a run that reaches either never ends.
Object.defineProperty(Object.prototype, Symbol.asyncIterator, {
	configurable: true,
	set() {
		console.error('in the load');
		for (;;) {}
	}
});
try {
	new ReadableStream();
} catch {
	for (;;) {}
} finally {
	for (;;) {}
}
export default 'unreached';
