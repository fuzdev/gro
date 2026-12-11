// an `import()`'s handler arms a timer, then queues the throw and another job
// after it: the callback's throw is reported before the timer, due by then,
// runs, as on Node
import('./microtask_throw_import_first.js').then(() => {
	setTimeout(() => console.log('timer ran'), 0);
	const start = performance.now();
	while (performance.now() - start < 20);
	queueMicrotask(() => {
		throw new Error('mt');
	});
	queueMicrotask(() => {});
});
