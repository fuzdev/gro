// A body whose blob holds one part so many times that no buffer could hold them all: each read's
// error, then a read that works. Its reads aren't for Node, which may take the memory.
const part = new Blob([new Uint8Array(64 << 20)]);
const blob = new Blob(new Array(32_768).fill(part));
/** @param {string} name @param {() => Promise<unknown>} read */
const attempt = (name, read) =>
	read().then(
		(value) => console.log(`${name}=${value}`),
		(error) => console.log(`${name}=${error}`)
	);
for (const method of /** @type {const} */ (['text', 'bytes', 'blob', 'json', 'arrayBuffer'])) {
	await attempt(method, () => new Response(blob)[method]());
}
await attempt('body', async () => new Response(blob).body?.getReader().read());
await attempt('compileStreaming', () =>
	WebAssembly.compileStreaming(
		new Response(blob, { headers: { 'content-type': 'application/wasm' } })
	)
);
await attempt('after', () => new Response(new Blob(['a', 'bc'])).text());
