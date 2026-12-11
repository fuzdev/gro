// as `microtask_throw_timer_rejection.js`, queued by the handler of an op's
// promise that settles in a later turn
setTimeout(() => {
	new Blob(['x']).text().then(() => {
		queueMicrotask(() => {
			throw new Error('mt');
		});
		queueMicrotask(() => {});
		Promise.reject(new Error('rejected'));
	});
}, 0);
