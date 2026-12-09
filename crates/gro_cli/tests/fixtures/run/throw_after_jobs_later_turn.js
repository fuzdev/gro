// in a turn after the first, jobs that throw, then the module's throw: the
// module's error is the one reported, as on Node
await new Promise((resolve) => setTimeout(resolve, 0));
for (let i = 0; i < 3; i++) {
	Promise.resolve().then(() => {
		throw new TypeError('job');
	});
}
throw new Error('top');
