// an index accessor a program puts on `Array.prototype` neither takes the
// tick that reports a listener's throw nor hands the queue one of its own:
// the throw is still reported
let captured = false;
Object.defineProperty(Array.prototype, '0', {
	configurable: true,
	set(value) {
		if (value !== null && typeof value === 'object' && Object.getPrototypeOf(value) === null) {
			captured = true;
			return;
		}
		Object.defineProperty(this, '0', {
			value,
			writable: true,
			enumerable: true,
			configurable: true
		});
	},
	get() {
		return captured ? { callback: () => console.log('the program tick ran') } : undefined;
	}
});
const target = new EventTarget();
target.addEventListener('x', () => {
	throw new Error('listener');
});
target.dispatchEvent(new Event('x'));
console.log('captured', captured);
setTimeout(() => console.log('the run continued'), 10);
