// a module's own throw fails the evaluation over a listener's, as on Node
const target = new EventTarget();
target.addEventListener('x', () => {
	throw new Error('listener');
});
target.dispatchEvent(new Event('x'));
throw new Error('top');
