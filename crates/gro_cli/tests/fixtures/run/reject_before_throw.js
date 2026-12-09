// a rejection of the evaluation's drain is reported before the event loop's
// next turn runs the timer below, due by then, so the module's throw after
// it never runs, as on Node
Promise.resolve().then(() => {
	throw new TypeError('early');
});
const timer = new Promise((resolve) => setTimeout(resolve, 0));
const start = performance.now();
while (performance.now() - start < 20);
await timer;
throw new Error('top');
