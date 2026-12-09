// a module's own throw is reported over a listener's from its evaluation, as
// on Node
const target = new EventTarget();
target.addEventListener('x', () => {
	throw new Error('listener');
});
target.dispatchEvent(new Event('x'));
throw new Error('top');
