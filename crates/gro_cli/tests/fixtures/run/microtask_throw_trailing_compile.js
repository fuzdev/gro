// as `microtask_throw_trailing_rejection.js`, with a `WebAssembly.compile`
// whose settlement is a task of the event loop's turn: its handler never runs
WebAssembly.compile(new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0])).then(() =>
	console.log('compiled')
);
queueMicrotask(() => {
	throw new Error('mt');
});
queueMicrotask(() => {});
