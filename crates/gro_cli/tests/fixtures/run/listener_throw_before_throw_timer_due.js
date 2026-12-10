// a timer resumes the module and a second is due in the same turn, so the
// ticks drain between the two callbacks: the listener's throw is reported
// over the module's, where Node reports the module's
await new Promise((resolve) => {
	setTimeout(resolve, 0);
	setTimeout(() => {}, 0);
});
const target = new EventTarget();
target.addEventListener('x', () => {
	throw new Error('listener');
});
target.dispatchEvent(new Event('x'));
throw new Error('top');
