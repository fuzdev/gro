// A listener's throw, reported while the streams' script loads (from a setter on
// `Object.prototype` it reaches), stops the run: nothing after it runs, the catch and the finally
// around the first use included, and the run fails with an uncaught error.
const target = new EventTarget();
target.addEventListener('stop', () => {
	throw new Error('from the listener');
});
Object.defineProperty(Object.prototype, Symbol.asyncIterator, {
	configurable: true,
	set() {
		target.dispatchEvent(new Event('stop'));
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
