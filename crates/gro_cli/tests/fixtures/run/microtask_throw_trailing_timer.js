// as `microtask_throw_trailing_rejection.js`, with a timer due by the event
// loop's next turn: the callback's throw is reported first, as on Node, so the
// timer never runs
setTimeout(() => console.log('timer ran'), 0);
const start = performance.now();
while (performance.now() - start < 20);
queueMicrotask(() => {
	throw new Error('mt');
});
queueMicrotask(() => {});
