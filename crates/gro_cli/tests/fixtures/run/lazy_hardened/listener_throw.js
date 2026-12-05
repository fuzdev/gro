// A listener's throw while the streams' script loads (from a setter on
// `Object.prototype` it reaches) leaves the load to finish: the first use
// returns, and the throw is reported as uncaught once the program's code has
// run.
const target = new EventTarget();
target.addEventListener('report', () => {
	throw new Error('from the listener');
});
Object.defineProperty(Object.prototype, Symbol.asyncIterator, {
	configurable: true,
	set() {
		target.dispatchEvent(new Event('report'));
	}
});
try {
	new ReadableStream();
	console.log('returned');
} catch {
	console.log('caught');
} finally {
	console.log('finally');
}
console.log('after');
