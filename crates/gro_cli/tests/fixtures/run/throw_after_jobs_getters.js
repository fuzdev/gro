// the module's error is read once, by the report, beside jobs that throw:
// its `message` getter runs as often as on Node, and the report shows what
// it returned first
let reads = 0;
const error = new Error('x');
Object.defineProperty(error, 'message', {
	get() {
		reads++;
		console.log('message read', reads);
		return `m${reads}`;
	}
});
Promise.resolve().then(() => {
	throw new TypeError('job');
});
throw error;
