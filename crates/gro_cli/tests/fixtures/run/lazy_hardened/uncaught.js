// A program's error of its own class, thrown from a setter on `Object.prototype` the streams' script
// reaches as it loads, and not caught: the run ends with it as thrown.
class MyError extends Error {
	/** @param {string} message */
	constructor(message) {
		super(message);
		this.name = 'MyError';
	}
}
Object.defineProperty(Object.prototype, Symbol.asyncIterator, {
	configurable: true,
	set() {
		throw new MyError('from the setter');
	}
});
new ReadableStream();
