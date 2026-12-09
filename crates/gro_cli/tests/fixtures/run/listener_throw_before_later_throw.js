// in a turn after the first, a listener's throw, then the module's throw: the
// module's error is the one reported, as on Node
await new Promise((resolve) => setTimeout(resolve, 0));
const target = new EventTarget();
target.addEventListener('x', () => {
	throw new Error('listener');
});
target.dispatchEvent(new Event('x'));
throw new Error('top');
