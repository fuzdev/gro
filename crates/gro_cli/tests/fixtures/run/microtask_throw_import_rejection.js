// as `microtask_throw_timer_rejection.js`, queued by an `import()`'s handler
import('./microtask_throw_import_first.js').then(() => {
	queueMicrotask(() => {
		throw new Error('mt');
	});
	queueMicrotask(() => {});
	Promise.reject(new Error('rejected'));
});
