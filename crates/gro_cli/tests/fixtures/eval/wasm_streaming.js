// with --jit, `WebAssembly.compileStreaming` and `instantiateStreaming`
// reject with a `TypeError`, since eval has no `Response` to give them, and
// with a rejected source's own reason
const reason = (promise) =>
	promise.then(
		() => 'resolved',
		(error) => (error instanceof TypeError ? `TypeError: ${error.message}` : error)
	);
export default [
	await reason(WebAssembly.compileStreaming(undefined)),
	await reason(WebAssembly.instantiateStreaming(new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0]))),
	await reason(WebAssembly.compileStreaming(Promise.reject('mine')))
];
