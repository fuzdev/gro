// the module's error has a `message` getter that throws: the report prints
// the error without its message, and nothing else
const error = new Error('x');
Object.defineProperty(error, 'message', {
	get() {
		throw new Error('getter');
	}
});
Promise.resolve().then(() => {
	throw new TypeError('job');
});
throw error;
