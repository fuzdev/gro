// another job follows the callback's throw in its drain, so no stop is left
// once the drain returns: still, the callback's throw is the run's error over
// a rejection no one handled from the same drain, as on Node
queueMicrotask(() => {
	throw new Error('mt');
});
queueMicrotask(() => {});
Promise.reject(new Error('rejected'));
