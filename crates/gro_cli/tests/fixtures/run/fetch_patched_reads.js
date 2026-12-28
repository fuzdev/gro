// Members a program replaces for as long as a body is read, each looking for the body's bytes in
// what it's handed and swapping any it finds. Prints what each read gave and how many times bytes
// were found.
const encoder = new TextEncoder();
const wasm = new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0]);
const headers = { 'content-type': 'application/wasm' };
// the script loads before anything is replaced
await new Response(new Blob(['a'])).text();

let found = 0;
/** @param {any} value */
const holds = (value) => {
	const held =
		typeof value === 'object' &&
		value !== null &&
		[value, value.bytes, value.source, value.value, value.body?.source].some(ArrayBuffer.isView);
	if (held) found++;
	return held;
};
const swapped = encoder.encode('swapped');

/** @typedef {{ owner: object; key: PropertyKey; descriptor: PropertyDescriptor }} Patch */
/**
 * A setter of `key` on `owner`, called for an object under it that is assigned a `key` it lacks.
 * @param {object} owner
 * @param {PropertyKey} key
 * @returns {Patch}
 */
const setter = (owner, key) => ({
	owner,
	key,
	descriptor: {
		get: () => undefined,
		set(value) {
			const held = holds(value);
			Object.defineProperty(this, key, {
				__proto__: null,
				value: held ? { ...value, source: swapped } : value,
				writable: true,
				enumerable: true,
				configurable: true
			});
		}
	}
});
/** @type {Array<Patch>} */
const patches = [
	{
		owner: Array.prototype,
		key: Symbol.iterator,
		descriptor: {
			value: function () {
				return Reflect.apply(iterate, holds(this[0]) ? [swapped] : this, []);
			}
		}
	},
	{
		owner: Promise.prototype,
		key: 'then',
		descriptor: {
			value: function (/** @type {any} */ done, /** @type {any} */ failed) {
				const handed =
					typeof done === 'function'
						? (/** @type {unknown} */ value) => done(holds(value) ? { bytes: swapped } : value)
						: done;
				return Reflect.apply(then, this, [handed, failed]);
			}
		}
	}
];
const setters = [
	setter(Array.prototype, 0),
	// the names of what a read keeps of each chunk
	...['first', 'last', 'body', 'next', 'source'].map((key) => setter(Object.prototype, key))
];
const iterate = Array.prototype[Symbol.iterator];
// eslint-disable-next-line @typescript-eslint/unbound-method
const then = Promise.prototype.then;

/**
 * Prints what `read` gives under each of `under`, once when it's the same under every one.
 * @param {string} name
 * @param {() => Promise<any>} read
 * @param {(value: any) => unknown} show
 * @param {Array<Patch>} [under]
 */
const check = async (name, read, show, under = [...setters, ...patches]) => {
	/** @type {Array<unknown>} */
	const outcomes = [];
	found = 0;
	for (const { owner, key, descriptor } of under) {
		const own = Object.getOwnPropertyDescriptor(owner, key);
		Object.defineProperty(owner, key, { ...descriptor, configurable: true });
		/** @type {unknown} */
		let value;
		try {
			value = await read();
		} catch (error) {
			value = error;
		} finally {
			if (own === undefined) Reflect.deleteProperty(owner, key);
			else Object.defineProperty(owner, key, own);
		}
		outcomes[outcomes.length] = value instanceof Error ? value : await show(value);
	}
	console.log(`${name}=${[...new Set(outcomes)]} ${found}`);
};

const source = (/** @type {Uint8Array} */ bytes) =>
	new ReadableStream({
		start(controller) {
			controller.enqueue(bytes);
			controller.close();
		}
	});
/** An async iterable of `chunk`, whose own code calls nothing a program can replace. */
const iterable = (/** @type {unknown} */ chunk) => {
	const steps = { done: false };
	return /** @type {any} */ ({
		[Symbol.asyncIterator]: () => ({
			next() {
				const { done } = steps;
				steps.done = true;
				return { __proto__: null, done, value: done ? undefined : chunk };
			}
		})
	});
};
/** @param {Blob} blob */
const blob_text = (blob) => blob.text();
const bytes = encoder.encode('forblob');
await check('stream', () => new Response(source(encoder.encode('streamed'))).text(), String);
await check('iterable', () => new Response(iterable('iterated')).text(), String);
await check('iterable_bytes', () => new Response(iterable(encoder.encode('it'))).text(), String);
await check('blob', () => new Response(bytes).blob(), blob_text, patches);
await check('blob_stream', () => new Response(source(bytes)).blob(), blob_text, patches);
await check('compile', () => WebAssembly.compileStreaming(new Response(wasm, { headers })), String);
await check(
	'instantiate',
	() => WebAssembly.instantiateStreaming(new Response(wasm, { headers })),
	(result) => String(Object.keys(result))
);
await check(
	'compile_stream',
	() => WebAssembly.compileStreaming(new Response(source(wasm), { headers })),
	String
);

/**
 * Prints what `read` gives while a setter on `Object.prototype` stands for each name a body or its
 * read keeps something under, then the names of those called.
 * @param {string} name
 * @param {() => Promise<unknown>} read
 */
const check_kept = async (name, read) => {
	const kept = ['kind', 'source', 'stream', 'used', 'shared', 'body', 'next', 'first', 'last'];
	kept.push('length', 'done', 'fail', 'reader', 'reading', 'again', 'value');
	kept.push('controller', 'decoder', 'pulled', 'over', 'iterable', 'method', 'iterator');
	/** @type {Set<string>} */
	const called = new Set();
	for (const key of kept) {
		Object.defineProperty(Object.prototype, key, {
			__proto__: null,
			configurable: true,
			set(value) {
				called.add(key);
				Object.defineProperty(this, key, { __proto__: null, value, writable: true });
			}
		});
	}
	/** @type {unknown} */
	let given;
	try {
		given = await read();
	} catch (error) {
		given = error;
	}
	for (const key of kept) Reflect.deleteProperty(Object.prototype, key);
	console.log(`${name}=${given} [${[...called]}]`);
};
await check_kept('kept_by_a_whole_read', () => new Response(source(bytes)).text());
await check_kept('kept_by_an_iterable_s_read', () => new Response(iterable('a')).text());
await check_kept('kept_by_a_text_read', async () => {
	const stream = /** @type {any} */ (new Response(source(bytes))).textStream();
	return (await stream.getReader().read()).value;
});
await check_kept('kept_for_a_blob', async () => (await new Response(bytes).blob()).size);

// `Blob`'s own code keeps its parts in an array, whose setter gets the bytes: a copy, in a buffer
// that holds nothing else
/** @type {Array<unknown>} */
const handed = [];
Object.defineProperty(Array.prototype, 0, {
	configurable: true,
	set(value) {
		if (ArrayBuffer.isView(value)) handed[1] = value.buffer.byteLength - value.byteLength;
	}
});
await new Response(bytes).blob().catch(() => {});
Reflect.deleteProperty(Array.prototype, 0);
console.log(`blob_index=${handed[1]}`);

// an accessor that keeps nothing it's given, while a blob's bytes are read
const from_blob = new Response(new Blob(['a', 'b']));
let ran = 0;
Object.defineProperty(Array.prototype, 0, {
	configurable: true,
	get() {
		ran++;
		return undefined;
	},
	set() {
		ran++;
	}
});
const reading = from_blob.text();
Reflect.deleteProperty(Array.prototype, 0);
console.log(`from_blob=${await reading} ${ran}`);
