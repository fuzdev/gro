// a listener's throw is reported as uncaught once the code that dispatched has
// run: the listeners after it run, and `dispatchEvent` returns
const target = new EventTarget();
target.addEventListener('x', () => {
	throw new Error('mine');
});
target.addEventListener('x', () => console.log('second listener'));
console.log('dispatched', target.dispatchEvent(new Event('x', { cancelable: true })));
console.log('after dispatch');
