// the same after an `await` that settles in the drain the jobs reject in
for (let i = 0; i < 3; i++) {
	Promise.resolve().then(() => {
		throw new TypeError('job');
	});
}
await null;
throw new Error('top');
