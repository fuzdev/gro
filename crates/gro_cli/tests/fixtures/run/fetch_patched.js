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
	['RegExp', RegExp.prototype],
	['Map', Map.prototype],
	['Set', Set.prototype],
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
const headed = { headers: { 'content-type': 'X/Y;c="d\\"";E=f;c=g, */*' } };
const typed = new Response('a', headed).blob();
const stream = /** @type {any} */ (new Response(bytes)).textStream();
recording = false;
// a list of pairs is read by the iterator its arrays have now
const before = called.length;
recording = true;
const from_pairs = new Headers([['a', '4']]);
recording = false;
const iterated = called.splice(before);
const text_stream = (await stream.getReader().read()).value;
// a type is put in no array on its way to the blob, where an accessor at an index could answer
// for it
const headers_of_two = new Headers([
	['content-type', 'c/d;charset=e'],
	['content-type', 'c/d;f=g']
]);
const of_two = new Response('a', { headers: headers_of_two });
/**
 * What `f` returns while an accessor is at each of `count` indices.
 * @template T
 * @param {number} count
 * @param {() => T} f
 * @returns {T}
 */
const trapped = (count, f) => {
	for (let i = 0; i < count; i++) {
		Object.defineProperty(Array.prototype, i, {
			configurable: true,
			get: () => 'h/i',
			set: () => {}
		});
	}
	const returned = f();
	for (let i = 0; i < count; i++) Reflect.deleteProperty(Array.prototype, i);
	return returned;
};
const typed_by_two = trapped(4, () => of_two.blob());
const types = [(await typed).type, (await typed_by_two).type];
// what a header iterates as, read while an accessor kept its name out, is made again once it
// changes
const missed = new Headers({ a: '1', b: '2' });
trapped(1, () => missed.keys().next());
missed.set('a', '3');
const made_again = [...missed].join(';');
console.log(
	JSON.stringify({
		called,
		iterated,
		a,
		from_pairs: from_pairs.get('a'),
		location,
		type,
		types,
		made_again,
		texts: await Promise.all(texts),
		text_stream
	})
);
