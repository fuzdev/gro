// as `listener_throw_before_microtask_throw.js`, the callback the last job
// of the evaluation's drain
const target = new EventTarget();
target.addEventListener('x', () => {
	throw new Error('ls');
});
target.dispatchEvent(new Event('x'));
queueMicrotask(() => {
	throw new Error('mt');
});
