// A listener's throw whose report nests inside another's stops the run at
// once (deno_web's recursion guard reports it straight to `deno_core`), here
// while the streams' script loads: the script's setter on `Object.prototype`
// dispatches an event whose listener throws, and that report's read of a
// getter on `Object.prototype` dispatches a second. Nothing after it runs,
// neither the `catch` nor the `finally` around the first use.
const target = new EventTarget();
const inner = new EventTarget();
inner.addEventListener('y', () => {
	throw new Error('inner');
});
let armed = false;
Object.defineProperty(Object.prototype, 'composed', {
	configurable: true,
	get() {
		if (armed) {
			armed = false;
			inner.dispatchEvent(new Event('y'));
		}
		return undefined;
	}
});
target.addEventListener('stop', () => {
	throw new Error('outer');
});
let fired = false;
Object.defineProperty(Object.prototype, Symbol.asyncIterator, {
	configurable: true,
	set() {
		if (!fired) {
			fired = true;
			armed = true;
			target.dispatchEvent(new Event('stop'));
		}
	}
});
try {
	new ReadableStream();
	console.log('returned');
} catch (e) {
	console.log('caught', String(e));
} finally {
	console.log('finally');
}
console.log('after');
