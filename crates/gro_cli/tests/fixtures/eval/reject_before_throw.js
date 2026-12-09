// a rejection of the evaluation's drain is reported before the event loop's
// next turn settles the compile below, so the module's throw after it never
// runs, as on Node. eval has no timers: with --jit a compile is a job V8
// runs in the background, which the busy loop gives time to finish
Promise.resolve().then(() => {
	throw new TypeError('early');
});
const compiled = WebAssembly.compile(new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0]));
for (let i = 0; i < 1e7; i++);
await compiled;
throw new Error('top');
