// Members a program replaced before the first use of `FormData`, which loads its script: which of
// them making a form calls, and that none runs while a form is written out as a body or a body is
// read as one, or changes what's written or read. Prints one JSON object.
/** @type {Array<string>} */
let called = [];
let recording = false;
const { getOwnPropertyDescriptor, defineProperty } = Object;
const { apply, ownKeys, deleteProperty } = Reflect;
/** Notes a call, by no member that's replaced. @param {string} value */
const record = (value) =>
	defineProperty(called, called.length, {
		__proto__: null,
		value,
		enumerable: true,
		configurable: true,
		writable: true
	});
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
						if (recording) record(`${name}.${String(key)}`);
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
/**
 * `recorded` for an `f` whose promise settles later, its value awaited meanwhile.
 * @template T
 * @param {() => Promise<T>} f
 * @returns {Promise<[T, Array<string>]>}
 */
const recorded_until_settled = async (f) => {
	called = [];
	recording = true;
	const returned = await f();
	recording = false;
	return [returned, called];
};
const file = new File(['bytes'], 'real.txt', { type: 'a/b' });
defineProperty(file, 'name', { value: 'own.txt' });
const blob = new Blob(['x']);
const type_of_a_form = 'multipart/form-data; charset=utf-8; boundary="B"';
const received = new Response(
	[
		'--B\r\nContent-Disposition: form-data; name="password"\r\n\r\nhunter2\r\n',
		'--B\r\nContent-Disposition: form-data; name="file"; filename="f.txt"\r\n',
		'Content-Type: A/b\r\n\r\nbytes\r\n--B--\r\n'
	].join(''),
	{ headers: { 'content-type': type_of_a_form } }
);
const encoded = new Request('https://x.test/', {
	method: 'POST',
	body: 'password=hunter2&a=b+c',
	headers: { 'content-type': 'application/x-www-form-urlencoded' }
});
const refused = new Response('hunter2', { headers: { 'content-type': type_of_a_form } });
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
	'toJSON',
	'body',
	'start',
	'end',
	'file',
	'last_modified',
	'essence',
	'parameters',
	'charset'
);
/** @param {any} owner @param {string} name */
const trap = (owner, name) => {
	for (const key of keys) {
		if (getOwnPropertyDescriptor(owner, key) !== undefined) continue;
		defineProperty(owner, key, {
			__proto__: null,
			configurable: true,
			get() {
				if (recording) record(`get ${name}.${key}`);
				return undefined;
			},
			set(value) {
				if (recording) record(`set ${name}.${key}`);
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
const [received_form, parsed] = await recorded_until_settled(() => received.formData());
const [encoded_form, decoded] = await recorded_until_settled(() => encoded.formData());
const [failure, failed] = await recorded_until_settled(async () => {
	try {
		return typeof (await refused.formData());
	} catch (error) {
		return /** @type {TypeError} */ (error).message;
	}
});
untrap(Object.prototype);
untrap(Array.prototype);
// making a file iterates an empty array, and nothing it yields is kept. Its bytes reach a setter on
// `Array.prototype`, in a buffer that has nothing else of the body's
/** @type {Array<boolean>} */
const handed = [];
defineProperty(Array.prototype, 0, {
	__proto__: null,
	configurable: true,
	set(value) {
		if (value instanceof Uint8Array) {
			defineProperty(handed, handed.length, {
				__proto__: null,
				value: value.buffer.byteLength === value.byteLength,
				enumerable: true
			});
		}
		defineProperty(this, 0, {
			__proto__: null,
			value,
			writable: true,
			enumerable: true,
			configurable: true
		});
	}
});
const file_of_it = /** @type {File} */ (received_form.get('file'));
deleteProperty(Array.prototype, 0);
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
		text: text.replaceAll(boundary, 'B'),
		parsed,
		decoded,
		failed,
		failure,
		handed,
		received: [
			received_form.get('password'),
			file_of_it.name,
			file_of_it.type,
			await file_of_it.text()
		],
		encoded: [encoded_form.get('password'), encoded_form.get('a')]
	})
);
