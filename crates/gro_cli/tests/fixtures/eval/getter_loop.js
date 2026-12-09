// an uncaught error whose `message` never returns
const error = new Error('never read');
Object.defineProperty(error, 'message', {
	get() {
		for (;;) {}
	}
});
throw error;
