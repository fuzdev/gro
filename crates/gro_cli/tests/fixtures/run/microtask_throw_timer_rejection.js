// a timer's callback queues the throw, another job after it, and a rejection
// no one handled, the one timer due in its turn: the callback's throw is the
// run's error, as on Node
setTimeout(() => {
	queueMicrotask(() => {
		throw new Error('mt');
	});
	queueMicrotask(() => {});
	Promise.reject(new Error('rejected'));
}, 0);
