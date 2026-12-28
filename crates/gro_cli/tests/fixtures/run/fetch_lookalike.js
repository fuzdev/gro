// What a `Response` makes of a body that only inherits from a stream, a blob, or a
// `URLSearchParams`, or is another of the streams' objects: its `Content-Type` and its text, or the
// error of either. Then of the real ones, a subclass's among them, and of a proxy of a blob and of a
// `URLSearchParams`. Node reads a child of a stream or of a blob as the real one, and throws for a
// child of a `URLSearchParams`, so this isn't held to it. Then the same of a `Request`.
/** @param {string} name @param {() => any} make */
const show = async (name, make) => {
	let shown;
	try {
		const response = new Response(make());
		shown = `${response.headers.get('content-type')} ${await response.text()}`;
	} catch (error) {
		shown = String(error);
	}
	console.log(`${name}=${shown}`);
};
const stream = (Class = ReadableStream) =>
	new Class({
		start(/** @type {ReadableStreamDefaultController} */ controller) {
			controller.enqueue(new Uint8Array([97]));
			controller.close();
		}
	});
const blob = (Class = Blob) => new Class(['b'], { type: 'x/y' });
const file = (Class = File) => new Class(['f'], 'name', { type: 'x/z' });
const params = (Class = URLSearchParams) => new Class('p=1');

// before the streams' script has loaded, and after
await show('blob_first', blob);
await show('bare', () => Object.create({}));
await show('stream_child', () => Object.create(stream()));
await show('open_stream_child', () => Object.create(new ReadableStream()));
await show('stream_grandchild', () => Object.create(Object.create(stream())));
await show('stream_prototype_set', () => Object.setPrototypeOf({ own: 1 }, stream()));
await show('blob_child', () => Object.create(blob()));
await show('file_child', () => Object.create(file()));
await show('params_child', () => Object.create(params()));

await show('blob_as_a_stream', () => Object.setPrototypeOf(blob(), ReadableStream.prototype));
await show('writable_stream', () => new WritableStream());
await show('transform_stream', () => new TransformStream());
await show('stream_reader', () => stream().getReader());
await show('byob_request', () => {
	/** @type {any} */
	let controller;
	const bytes = new ReadableStream({ type: 'bytes', start: (made) => void (controller = made) });
	void bytes.getReader({ mode: 'byob' }).read(new Uint8Array(1));
	return controller.byobRequest;
});

await show('stream', stream);
await show('stream_subclass', () => stream(class extends ReadableStream {}));
await show('stream_branch', () => stream().tee()[1]);
await show('stream_from', () => ReadableStream.from([new Uint8Array([99])]));
await show('stream_of_a_response', () => new Response('r').body);
await show('stream_of_a_transform', () => stream().pipeThrough(new TransformStream()));
await show('blob', blob);
await show('blob_subclass', () => blob(class extends Blob {}));
await show('blob_slice', () => blob().slice(0, 1, 's/t'));
await show('blob_clone', () => structuredClone(blob()));
await show('file', file);
await show('params', params);
await show('params_subclass', () => params(class extends URLSearchParams {}));
await show('params_of_a_url', () => new URL('https://x.test/?u=1').searchParams);
await show('blob_proxy', () => new Proxy(blob(), {}));
await show('params_proxy', () => new Proxy(params(), {}));
// a `Request` refuses what only inherits from a stream, and takes the rest as a `Response` does
/** @param {string} name @param {() => any} make */
const show_request = (name, make) =>
	show(`request_${name}`, () => {
		const init = { method: 'POST', body: make(), duplex: 'half' };
		return new Request('https://x.test/', init).body;
	});
await show_request('stream_child', () => Object.create(stream()));
await show_request('open_stream_child', () => Object.create(new ReadableStream()));
await show_request('stream_grandchild', () => Object.create(Object.create(stream())));
await show_request('stream_prototype_set', () => Object.setPrototypeOf({ own: 1 }, stream()));
await show_request('blob_as_a_stream', () =>
	Object.setPrototypeOf(blob(), ReadableStream.prototype)
);
await show_request('bytes_as_a_stream', () =>
	Object.setPrototypeOf(new Uint8Array([98]), ReadableStream.prototype)
);
await show_request('blob_child', () => Object.create(blob()));
await show_request('params_child', () => Object.create(params()));
await show_request('transform_stream', () => new TransformStream());
await show_request('stream', stream);
await show_request('stream_subclass', () => stream(class extends ReadableStream {}));
await show_request('blob', blob);
await show_request('params', params);
