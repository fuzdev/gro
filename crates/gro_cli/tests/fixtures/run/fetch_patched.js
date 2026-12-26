// Members a program replaced before the first use of `Headers` or `Response`, which loads their
// script: each works as it does on a realm nothing changed. Prints one JSON object.
/** @type {Array<string>} */
const called = [];
/**
 * Replaces each of `owner`'s own methods and accessors with one that records its call.
 * @param {string} name
 * @param {any} owner
 */
const patch = (name, owner) => {
	for (const key of Reflect.ownKeys(owner)) {
		const own = Object.getOwnPropertyDescriptor(owner, key);
		if (!own?.configurable || key === 'constructor') continue;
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
};
let recording = false;
for (const [name, owner] of /** @type {const} */ ([
	['Array', Array.prototype],
	['ArrayIterator', Object.getPrototypeOf([].values())],
	['String', String.prototype],
	['Map', Map.prototype],
	['WeakMap', WeakMap.prototype],
	['Uint8Array', Object.getPrototypeOf(Uint8Array.prototype)],
	['ArrayBuffer', ArrayBuffer.prototype],
	['URL', URL.prototype],
	['URLSearchParams', URLSearchParams.prototype],
	['TextEncoder', TextEncoder.prototype],
	['TextDecoder', TextDecoder.prototype],
	['Blob', Blob.prototype],
	['ReadableStream', ReadableStream.prototype],
	['TransformStream', TransformStream.prototype],
	['TextDecoderStream', TextDecoderStream.prototype]
])) {
	patch(name, owner);
}
const params = new URLSearchParams({ a: 'b c' });
const bytes = new Uint8Array([97]);
const blob = new Blob(['a'], { type: 'a/b' });
const pairs = { b: '2', A: '1' };
recording = true;
const headers = new Headers(pairs);
headers.append('a', '3');
const a = headers.get('a');
const from_params = new Response(params);
const from_bytes = new Response(bytes, { headers, status: 201 });
const redirect = Response.redirect('https://x.test/a b');
const location = redirect.headers.get('location');
const copy = from_bytes.clone();
const texts = [from_params.text(), from_bytes.text(), copy.text(), Response.json([1]).text()];
const type = new Response(blob).headers.get('content-type');
const stream = /** @type {any} */ (new Response(bytes)).textStream();
recording = false;
// a list of pairs is read by the iterator its arrays have now
const before = called.length;
recording = true;
const from_pairs = new Headers([['a', '4']]);
recording = false;
const iterated = called.splice(before);
const text_stream = (await stream.getReader().read()).value;
// a type read through an accessor that answers differently each time is kept for no other
const type_of = async (/** @type {string} */ type) =>
	(await new Response('a', { headers: { 'content-type': type } }).blob()).type;
const misread = new Response('a', { headers: { 'content-type': 'c/d' } });
let reads = 0;
Object.defineProperty(Array.prototype, 0, {
	configurable: true,
	get: () => (reads++ % 2 === 0 ? 'e/f' : 'g/h'),
	set: () => {}
});
const misreading = misread.blob();
Reflect.deleteProperty(Array.prototype, 0);
await misreading;
const types = [await type_of('e/f'), await type_of('g/h')];
console.log(
	JSON.stringify({
		called,
		iterated,
		a,
		from_pairs: from_pairs.get('a'),
		location,
		type,
		types,
		texts: await Promise.all(texts),
		text_stream
	})
);
