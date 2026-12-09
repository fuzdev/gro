// an uncaught error whose `message` spins far longer than the timeout each
// time it's read, then returns, writing to stderr as each read starts and ends
let reads = 0;
const error = new Error('spun');
Object.defineProperty(error, 'message', {
	get() {
		const read = ++reads;
		console.error(`read ${read} started`);
		let sum = 0;
		for (let i = 0; i < 1e9; i++) sum += i;
		console.error(`read ${read} ended`);
		return `spun ${sum > 0}`;
	}
});
throw error;
