// an uncaught error whose `message` never returns, writing to stderr as a read
// of it starts
const error = new Error('never read');
Object.defineProperty(error, 'message', {
	get() {
		console.error('read started');
		for (;;) {}
	}
});
throw error;
