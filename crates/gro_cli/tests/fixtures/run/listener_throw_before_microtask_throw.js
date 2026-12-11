// a listener's throw in the evaluation, then a `queueMicrotask` callback's
// throw with another job after it: the callback's throw is the run's error,
// reported in the evaluation's drain before the listener's, as on Node
const target = new EventTarget();
target.addEventListener('x', () => {
	throw new Error('ls');
});
target.dispatchEvent(new Event('x'));
queueMicrotask(() => {
	throw new Error('mt');
});
queueMicrotask(() => {});
