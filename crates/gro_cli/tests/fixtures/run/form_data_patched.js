// Members a program replaced before the first use of `FormData`, which loads its script: which of
// them making a form calls, and that none runs while a form is written out as a body, or changes
// what's written. Prints one JSON object.
/** @type {Array<string>} */
let called = [];
let recording = false;
const { getOwnPropertyDescriptor, defineProperty } = Object;
const { apply, ownKeys, deleteProperty } = Reflect;
/**
 * Replaces each of `owner`'s own methods and accessors with one that records its call.
 * @param {string} name
 * @param {any} owner
 */
const patch = (name, owner) => {
	for (const key of ownKeys(owner)) {
		const own = getOwnPropertyDescriptor(owner, key);
		if (!own?.configurable || key === 'constructor') continue;
		const replace = (/** @type {any} */ original) =>
			typeof original === 'function'
				? function (/** @type {Array<unknown>} */ ...args) {
						// by index, since `push` is one of them
						if (recording) called[called.length] = `${name}.${String(key)}`;
						return apply(original, this, args);
					}
				: original;
		defineProperty(
			owner,
			key,
			own.get === undefined
				? { ...own, value: replace(own.value) }
				: { ...own, get: replace(own.get), set: replace(own.set) }
		);
	}
};
/**
 * What `f` returns, and what it called that was replaced.
 * @template T
 * @param {() => T} f
 * @returns {[T, Array<string>]}
 */
const recorded = (f) => {
	called = [];
	recording = true;
	const returned = f();
	recording = false;
	return [returned, called];
};
const file = new File(['bytes'], 'real.txt', { type: 'a/b' });
defineProperty(file, 'name', { value: 'own.txt' });
const blob = new Blob(['x']);
for (const [name, owner] of /** @type {const} */ ([
	['Array', Array.prototype],
	['ArrayIterator', Object.getPrototypeOf([].values())],
	['String', String.prototype],
	['RegExp', RegExp.prototype],
	['Map', Map.prototype],
	['Set', Set.prototype],
	['WeakMap', WeakMap.prototype],
	['Date', Date],
	['Date', Date.prototype],
	['Math', Math],
	['Crypto', Object.getPrototypeOf(crypto)],
	['Uint8Array', Object.getPrototypeOf(Uint8Array.prototype)],
	['ArrayBuffer', ArrayBuffer.prototype],
	['TextEncoder', TextEncoder.prototype],
	['TextDecoder', TextDecoder.prototype],
	['Blob', Blob.prototype],
	['File', File.prototype],
	['Promise', Promise.prototype]
])) {
	patch(name, owner);
}

const [form, made] = recorded(() => {
	const form = new FormData();
	form.append('password', 'hunter2');
	form.append('file', file);
	form.set('late', 'a\nb"');
	form.set('late', 'a\nb');
	form.delete('none');
	form.get('late');
	form.has('late');
	form.keys().next();
	return form;
});
const [, named] = recorded(() => form.append('named', blob, 'n"'));
patch('FormData', FormData.prototype);

// and accessors under every index and name a list or a record could keep something under
const keys = [
	'type',
	'source',
	'name',
	'value',
	'kind',
	'stream',
	'used',
	'shared',
	'length',
	'get'
];
keys.push(
	'0',
	'1',
	'2',
	'3',
	'4',
	'5',
	'6',
	'7',
	'8',
	'boundary',
	'parts',
	'size',
	'then',
	'toJSON'
);
/** @param {any} owner @param {string} name */
const trap = (owner, name) => {
	for (const key of keys) {
		if (getOwnPropertyDescriptor(owner, key) !== undefined) continue;
		defineProperty(owner, key, {
			__proto__: null,
			configurable: true,
			get() {
				if (recording) called[called.length] = `get ${name}.${key}`;
				return undefined;
			},
			set(value) {
				if (recording) called[called.length] = `set ${name}.${key}`;
				defineProperty(this, key, { __proto__: null, value, writable: true, configurable: true });
			}
		});
	}
};
/** @param {any} owner */
const untrap = (owner) => {
	for (const key of keys) {
		// `length` is an array's own
		if (key !== 'length' || owner !== Array.prototype) deleteProperty(owner, key);
	}
};
const post = { __proto__: null, method: 'POST', body: form };
trap(Object.prototype, 'Object');
trap(Array.prototype, 'Array');
const [response, written] = recorded(() => new Response(/** @type {any} */ (form)));
const [request, sent] = recorded(() => new Request('https://x.test/', /** @type {any} */ (post)));
const [reading, read] = recorded(() => response.text());
untrap(Object.prototype);
untrap(Array.prototype);
const type = String(response.headers.get('content-type'));
const boundary = type.slice(type.indexOf('=') + 1);
const text = await reading;
console.log(
	JSON.stringify({
		made,
		named,
		written,
		sent,
		read,
		boundary: /^-{4}[0-9a-f]{32}$/.test(boundary),
		differs: request.headers.get('content-type') !== type,
		text: text.replaceAll(boundary, 'B')
	})
);
