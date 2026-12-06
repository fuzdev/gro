// `WebAssembly.compileStreaming` and `instantiateStreaming` reject with the
// realm's own `TypeError` for any source V8 settles to, since there is no
// `Response`, and with a rejected source's own reason; compiling the bytes
// works, as the message says.
const RealTypeError = TypeError;
const bytes = new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0]);
const reason = (promise) =>
	promise.then(
		() => 'resolved',
		(error) => error
	);
const first = await reason(WebAssembly.compileStreaming(undefined));
console.log(String(first));
console.log('instanceof', first instanceof RealTypeError);
console.log('own prototype', Object.getPrototypeOf(first) === RealTypeError.prototype);
const same = (error) =>
	error instanceof RealTypeError && error.message === first.message && error !== first;
console.log('instantiate', same(await reason(WebAssembly.instantiateStreaming(42))));
console.log('bytes', same(await reason(WebAssembly.compileStreaming(bytes))));
console.log(
	'resolved bytes',
	same(await reason(WebAssembly.instantiateStreaming(Promise.resolve(bytes))))
);
const mine = new RangeError('mine');
console.log(
	'rejected',
	(await reason(WebAssembly.compileStreaming(Promise.reject(mine)))) === mine
);
console.log(
	'rejected instantiate',
	(await reason(WebAssembly.instantiateStreaming(Promise.reject(mine)))) === mine
);
console.log(
	'thenable',
	same(await reason(WebAssembly.compileStreaming({ then: (resolve) => resolve(bytes) })))
);
console.log(
	'rejecting thenable',
	(await reason(WebAssembly.compileStreaming({ then: (_, reject) => reject(mine) }))) === mine
);
const both = await Promise.all([
	reason(WebAssembly.compileStreaming(1)),
	reason(WebAssembly.instantiateStreaming(2))
]);
console.log('concurrent', both.every(same));
console.log('compile', (await WebAssembly.compile(bytes)) instanceof WebAssembly.Module);
console.log(
	'instantiate bytes',
	(await WebAssembly.instantiate(bytes)).instance instanceof WebAssembly.Instance
);
globalThis.TypeError = function TypeError() {};
console.log('global replaced', same(await reason(WebAssembly.compileStreaming(undefined))));
