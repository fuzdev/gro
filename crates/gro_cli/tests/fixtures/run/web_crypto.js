// `crypto.subtle.digest`, a line per case: the digests of a corpus, the shape of `crypto`, what
// a buffer reads as when it's detached or resized, and every refusal, by its class, name, code,
// and message, and whether it came as a rejected promise. It runs under Node too, and
// `web_crypto.txt` is what Node 26 prints for it (`node web_crypto.js > web_crypto.txt`), which
// gro's tests hold `gro run` and `gro eval` to but for the lines they name; eval takes the lines
// from the default export.
/** @type {Array<string>} */
const lines = [];
const check = (/** @type {string} */ name, /** @type {unknown} */ value) =>
	lines.push(`${name}=${value}`);
const hex = (/** @type {ArrayBuffer} */ buffer) =>
	Array.from(new Uint8Array(buffer), (byte) => byte.toString(16).padStart(2, '0')).join('');
const fill = (/** @type {number} */ length) => {
	const bytes = new Uint8Array(length);
	for (let i = 0; i < length; i++) bytes[i] = (i * 31 + 7) & 255;
	return bytes;
};
const subtle = crypto.subtle;
const digest = /** @type {(...args: Array<any>) => Promise<ArrayBuffer>} */ (subtle.digest);

/** What `f` settles to: its digest's hex, or its error, rejected or thrown. */
const outcome = async (/** @type {() => Promise<ArrayBuffer>} */ f) => {
	/** @type {Promise<ArrayBuffer>} */
	let promise;
	try {
		promise = f();
	} catch (error) {
		return `thrown ${describe(error)}`;
	}
	if (!(promise instanceof Promise)) return `not a promise: ${typeof promise}`;
	try {
		return `resolved ${hex(await promise)}`;
	} catch (error) {
		return `rejected ${describe(error)}`;
	}
};
const describe = (/** @type {any} */ error) =>
	`${error?.constructor?.name} ${error?.name} ${error?.code}: ${error?.message}`;
/** What calling `f` throws, or `returned`. */
const thrown = (/** @type {() => unknown} */ f) => {
	try {
		f();
		return 'returned';
	} catch (error) {
		return describe(error);
	}
};
const descriptor = (/** @type {object} */ owner, /** @type {PropertyKey} */ key) => {
	const found = Object.getOwnPropertyDescriptor(owner, key);
	if (found === undefined) return 'none';
	return Object.entries(found)
		.map(([name, value]) => `${name}:${typeof value === 'function' ? 'function' : value}`)
		.join(' ');
};

// the corpus: each algorithm over whole buffers, views of part of one, and each kind of view
const big = fill(1024 * 1024 + 3);
/** @type {Record<string, ArrayBuffer | ArrayBufferView>} */
const corpus = {
	empty: new Uint8Array(0),
	one: new Uint8Array([0x61]),
	sixty_four: fill(64),
	array_buffer: fill(200).buffer,
	mib: fill(1024 * 1024),
	view_offset: new Uint8Array(big.buffer, 3, 1024 * 1024 - 5),
	data_view: new DataView(big.buffer, 17, 100),
	u32_view: new Uint32Array(big.buffer, 8, 30)
};
for (const name of ['SHA-1', 'SHA-256', 'SHA-384', 'SHA-512']) {
	for (const [key, data] of Object.entries(corpus)) {
		check(`digest ${name} ${key}`, hex(await subtle.digest(name, data)));
	}
	// a name is matched ASCII case-insensitively, as a string or an object's `name`
	const lower = hex(await subtle.digest(name.toLowerCase(), corpus.one));
	const object = hex(await subtle.digest({ name: `s${name.slice(1).toLowerCase()}` }, corpus.one));
	const upper = hex(await subtle.digest(name, corpus.one));
	check(`case ${name}`, lower === upper && object === upper);
}

// the shape
check('types', [typeof crypto, typeof subtle, typeof subtle.digest]);
check('digest_function', [subtle.digest.name, subtle.digest.length]);
check('tags', [Object.prototype.toString.call(crypto), Object.prototype.toString.call(subtle)]);
check('crypto_tag', descriptor(Object.getPrototypeOf(crypto), Symbol.toStringTag));
check('subtle_tag', descriptor(Object.getPrototypeOf(subtle), Symbol.toStringTag));
check('global', descriptor(globalThis, 'crypto'));
check('subtle_getter', descriptor(Object.getPrototypeOf(crypto), 'subtle'));
check('digest_member', descriptor(Object.getPrototypeOf(subtle), 'digest'));
check('one_subtle', crypto.subtle === subtle);
check('constructors', [crypto.constructor.name, subtle.constructor.name]);
check('constructor_globals', [
	typeof (/** @type {any} */ (globalThis).Crypto),
	typeof (/** @type {any} */ (globalThis).SubtleCrypto)
]);
const any_crypto = /** @type {any} */ (crypto);
check(
	'new_crypto',
	thrown(() => new any_crypto.constructor())
);
check(
	'new_subtle',
	thrown(() => new any_crypto.subtle.constructor())
);
const subtle_get = /** @type {() => unknown} */ (
	Object.getOwnPropertyDescriptor(Object.getPrototypeOf(crypto), 'subtle')?.get
);
check(
	'subtle_this',
	thrown(() => subtle_get.call({}))
);
check('subtle_own_this', subtle_get.call(crypto) === subtle);

// the result: a new, fixed-length ArrayBuffer each call
{
	const [a, b] = await Promise.all([
		subtle.digest('SHA-256', corpus.one),
		subtle.digest('SHA-256', corpus.one)
	]);
	check('result', [
		Object.getPrototypeOf(a) === ArrayBuffer.prototype,
		a.resizable,
		a.byteLength,
		a !== b
	]);
}

// the bytes are read when the call runs
{
	const bytes = fill(64);
	const pending = subtle.digest('SHA-256', bytes);
	bytes.fill(0);
	check('read_at_call', hex(await pending) === hex(await subtle.digest('SHA-256', fill(64))));
}

// a buffer that holds no bytes, or fewer than it did
{
	const buffer = fill(8).buffer;
	const view = new Uint8Array(buffer, 2, 4);
	structuredClone(buffer, { transfer: [buffer] });
	check('detached', await outcome(() => subtle.digest('SHA-256', buffer)));
	check('detached_view', await outcome(() => subtle.digest('SHA-256', view)));
	const resizable = new ArrayBuffer(8, { maxByteLength: 16 });
	const fixed = new Uint8Array(resizable, 4, 4);
	const tracking = new Uint8Array(resizable, 2);
	resizable.resize(2);
	check('out_of_bounds', await outcome(() => subtle.digest('SHA-256', fixed)));
	check('tracking_out_of_bounds', await outcome(() => subtle.digest('SHA-256', tracking)));
	resizable.resize(12);
	check('tracking_grown', await outcome(() => subtle.digest('SHA-256', tracking)));
	check('tracking_grown_is', hex(await subtle.digest('SHA-256', new Uint8Array(10))));
}

// every refusal, in the order the checks run: the receiver, the count, the algorithm's
// conversion, the data, then the algorithm's name
const bytes = new Uint8Array(0);
let name_reads = 0;
/** @type {Array<[string, () => Promise<ArrayBuffer>]>} */
const refusals = [
	['no_arguments', () => digest.call(subtle)],
	['one_argument', () => digest.call(subtle, 'SHA-256')],
	['this_object', () => digest.call({}, 'SHA-256', bytes)],
	['this_undefined', () => digest.call(undefined, 'SHA-256', bytes)],
	['this_before_count', () => digest.call({})],
	['count_before_symbol', () => digest.call(subtle, Symbol('s'))],
	['symbol', () => digest.call(subtle, Symbol('s'), bytes)],
	['symbol_before_data', () => digest.call(subtle, Symbol('s'), 'text')],
	['symbol_name', () => digest.call(subtle, { name: Symbol('s') }, bytes)],
	['data_before_symbol_name', () => digest.call(subtle, { name: Symbol('s') }, 5)],
	['no_name', () => digest.call(subtle, {}, bytes)],
	['data_before_no_name', () => digest.call(subtle, {}, 'text')],
	['array', () => digest.call(subtle, ['SHA-256'], bytes)],
	['unknown', () => digest.call(subtle, 'MD5', bytes)],
	['data_before_unknown', () => digest.call(subtle, 'MD5', 'text')],
	['null', () => digest.call(subtle, null, bytes)],
	['undefined', () => digest.call(subtle, undefined, bytes)],
	['function', () => digest.call(subtle, () => {}, bytes)],
	['number_name', () => digest.call(subtle, { name: 256 }, bytes)],
	['long_s', () => digest.call(subtle, '\u017fha-256', bytes)],
	['trailing_space', () => digest.call(subtle, 'SHA-256 ', bytes)],
	['no_dash', () => digest.call(subtle, 'sha256', bytes)],
	[
		'name_throws',
		() =>
			digest.call(
				subtle,
				{
					get name() {
						throw new RangeError('from the getter');
					}
				},
				bytes
			)
	],
	['name_to_string', () => digest.call(subtle, { name: { toString: () => 'sha-1' } }, bytes)],
	[
		'name_read_once',
		() =>
			digest.call(
				subtle,
				{
					get name() {
						name_reads++;
						return 'SHA-256';
					}
				},
				bytes
			)
	],
	['string_data', () => digest.call(subtle, 'SHA-256', 'text')],
	['number_data', () => digest.call(subtle, 'SHA-256', 5)],
	['null_data', () => digest.call(subtle, 'SHA-256', null)],
	['array_data', () => digest.call(subtle, 'SHA-256', [1, 2])],
	['shared_buffer', () => digest.call(subtle, 'SHA-256', new SharedArrayBuffer(4))],
	['shared_view', () => digest.call(subtle, 'SHA-256', new Uint8Array(new SharedArrayBuffer(4)))]
];
for (const [name, f] of refusals) check(name, await outcome(f));
check('name_reads', name_reads);

// the receiver is the one instance, not an object that inherits from it or a proxy of it
check('this_inherits', await outcome(() => digest.call(Object.create(subtle), 'SHA-256', bytes)));
check('this_proxy', await outcome(() => digest.call(new Proxy(subtle, {}), 'SHA-256', bytes)));
check(
	'subtle_this_inherits',
	thrown(() => subtle_get.call(Object.create(crypto)))
);
check(
	'subtle_this_proxy',
	thrown(() => subtle_get.call(new Proxy(crypto, {})))
);

// a DataView a resize left out of bounds is refused by its length's getter, after the name
{
	const resizable = new ArrayBuffer(16, { maxByteLength: 16 });
	const view = new DataView(resizable, 8, 8);
	resizable.resize(4);
	check('data_view_out_of_bounds', await outcome(() => subtle.digest('SHA-256', view)));
	check('unknown_before_data_view', await outcome(() => subtle.digest('MD5', view)));
	const tracking = new DataView(resizable);
	check('data_view_tracking', await outcome(() => subtle.digest('SHA-256', tracking)));
	const buffer = fill(8).buffer;
	const detached = new DataView(buffer, 2, 4);
	structuredClone(buffer, { transfer: [buffer] });
	check('data_view_detached', await outcome(() => subtle.digest('SHA-256', detached)));
}

// the name is matched by the realm's own `charCodeAt`, not the program's, on each side: a
// patch that reads `MD5-0` as `SHA-1`, then one that reads `SHA-1` as `MD5-0`
{
	const char_code_at = String.prototype.charCodeAt;
	/** @param {string} from @param {string} to */
	const reading = (from, to) =>
		/** @this {string} @param {number} index */
		function (index) {
			return char_code_at.call(String(this) === from ? to : this, index);
		};
	String.prototype.charCodeAt = reading('MD5-0', 'SHA-1');
	const name_side = await outcome(() => subtle.digest('MD5-0', bytes));
	String.prototype.charCodeAt = reading('SHA-1', 'MD5-0');
	const known_side = await outcome(() => subtle.digest('MD5-0', bytes));
	String.prototype.charCodeAt = char_code_at;
	check('patched_char_code_at', `${name_side} | ${known_side}`);
}

// the errors are the realm's own `TypeError`, not the program's
{
	const global = /** @type {any} */ (globalThis);
	const type_error = global.TypeError;
	global.TypeError = class Patched extends Error {};
	const patched = [
		await outcome(() => digest.call(subtle)),
		await outcome(() => digest.call({}, 'SHA-256', bytes)),
		await outcome(() => digest.call(subtle, {}, bytes)),
		await outcome(() => digest.call(subtle, Symbol(), bytes)),
		await outcome(() => digest.call(subtle, { name: Symbol() }, bytes)),
		thrown(() => subtle_get.call({}))
	];
	global.TypeError = type_error;
	check('patched_type_error', patched.join(' | '));
}

console.log(lines.join('\n'));
export default lines;
