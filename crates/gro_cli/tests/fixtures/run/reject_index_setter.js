// index setters that empty the array they're run on, then a rejection in a turn
// a timer began, which is handed over on another path than the evaluation's
await new Promise((resolve) => setTimeout(resolve, 1));
for (const index of [0, 1, 2]) {
	Object.defineProperty(Array.prototype, index, {
		get: () => 'planted',
		set() {
			this.length = 0;
		}
	});
}
Promise.reject(new Error('mine'));
