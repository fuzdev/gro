// Members a program replaced before the first use of `Request`, which loads its script: a request
// made of each kind of body, made of another, cloned, and read calls none of them. Prints one JSON
// object.
/** @type {Array<string>} */
const called = [];
let recording = false;
for (const [name, owner] of /** @type {const} */ ([
	['Array', Array.prototype],
	['ArrayIterator', Object.getPrototypeOf([].values())],
	['String', String.prototype],
	['Map', Map.prototype],
	['Set', Set.prototype],
	['WeakMap', WeakMap.prototype],
	['Promise', Promise.prototype],
	['Uint8Array', Object.getPrototypeOf(Uint8Array.prototype)],
	['ArrayBuffer', ArrayBuffer.prototype],
	['URL', URL.prototype],
	['URLSearchParams', URLSearchParams.prototype],
	['TextDecoder', TextDecoder.prototype],
	['Blob', Blob.prototype],
	['AbortSignal', AbortSignal.prototype],
	['static AbortSignal', AbortSignal],
	['EventTarget', EventTarget.prototype],
	['ReadableStream', ReadableStream.prototype],
	['ReadableStreamDefaultReader', ReadableStreamDefaultReader.prototype],
	['WritableStream', WritableStream.prototype],
	['TransformStream', TransformStream.prototype],
	['TextDecoderStream', TextDecoderStream.prototype]
])) {
	for (const key of Reflect.ownKeys(owner)) {
		const own = Object.getOwnPropertyDescriptor(owner, key);
		if (!own?.configurable || key === 'constructor' || key === 'prototype') continue;
		const replace = (/** @type {any} */ original) =>
			typeof original === 'function'
				? function (/** @type {Array<unknown>} */ ...args) {
						// by index, since `push` is one of them
						if (recording) called[called.length] = `${name}.${String(key)}`;
						return Reflect.apply(original, this, args);
					}
				: original;
		Object.defineProperty(
			owner,
			key,
			own.get === undefined
				? { ...own, value: replace(own.value) }
				: { ...own, get: replace(own.get), set: replace(own.set) }
		);
	}
}
const url = 'https://x.test/a@b';
const params = new URLSearchParams({ a: 'b c' });
const bytes = new Uint8Array([97]);
const blob = new Blob(['a'], { type: 'a/b' });
const controller = new AbortController();
const { signal } = controller;
const source = () =>
	new ReadableStream({
		start(controller) {
			controller.enqueue(new Uint8Array([97]));
			controller.close();
		}
	});
const [one, two] = [source(), source()];
const iterable = {
	[Symbol.asyncIterator]() {
		let done = true;
		return { next: () => ({ done: (done = !done), value: bytes }) };
	}
};
const init = { method: 'post', headers: { b: '2', A: '1' }, signal };
recording = true;
const from_params = new Request(url, { ...init, body: params });
const from_bytes = new Request(url, { ...init, body: bytes });
const from_blob = new Request(from_params, { body: blob, redirect: 'manual' });
const from_stream = new Request(url, /** @type {any} */ ({ ...init, body: one, duplex: 'half' }));
const from_iterable = new Request(
	url,
	/** @type {any} */ ({ ...init, body: iterable, duplex: 'half' })
);
const taken_iterable = new Request(from_iterable);
const taken = new Request(from_bytes);
const through = new Request(from_stream);
const copy = from_params.clone();
const { method } = copy;
const same_signal = copy.signal === from_params.signal;
const a = copy.headers.get('a');
const type = from_blob.headers.get('content-type');
const texts = [from_params.text(), taken.text(), copy.text(), from_blob.text(), through.text()];
texts[5] = taken_iterable.text();
const stream = /** @type {any} */ (
	new Request(url, /** @type {any} */ ({ ...init, body: two, duplex: 'half' }))
).textStream();
recording = false;
const text_stream = (await stream.getReader().read()).value;
controller.abort('why');
console.log(
	JSON.stringify({
		called,
		method,
		same_signal,
		a,
		type,
		texts: await Promise.all(texts),
		text_stream,
		reasons: [from_params, taken, copy, from_blob, through].map((r) => r.signal.reason)
	})
);
