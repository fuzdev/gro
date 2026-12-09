// in a turn after the first, jobs that throw, then the module's throw: the
// module's error is the one reported, as on Node. eval has no timers: with
// --jit a compile is a job V8 runs in the background, settling in a later turn
await WebAssembly.compile(new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0]));
for (let i = 0; i < 3; i++) {
	Promise.resolve().then(() => {
		throw new TypeError('job');
	});
}
throw new Error('top');
