// jobs that throw, queued before the module's own throw: the module's error
// is the one reported, as on Node
for (let i = 0; i < 3; i++) {
	Promise.resolve().then(() => {
		throw new TypeError('job');
	});
}
throw new Error('top');
