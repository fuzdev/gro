// `crypto.getRandomValues` and `crypto.randomUUID`, a line per case: what each fills or makes,
// told apart from what is random in it, the shape of each member, and every refusal, by its
// class, name, code, and message. It runs under Node too, and `web_random.txt` is what Node 26
// prints for it (`node web_random.js > web_random.txt`), which gro's tests hold `gro run` to but
// for the lines they name.
/** @type {Array<string>} */
const lines = [];
const check = (/** @type {string} */ name, /** @type {unknown} */ value) =>
	lines.push(`${name}=${value}`);
const describe = (/** @type {any} */ error) =>
	`${error?.constructor?.name} ${error?.name} ${error?.code}: ${error?.message}`;
/** What calling `f` throws, or what it returns, by `show`. */
const outcome = (
	/** @type {() => unknown} */ f,
	/** @type {(value: any) => unknown} */ show = (value) => typeof value
) => {
	try {
		return `returned ${show(f())}`;
	} catch (error) {
		return `threw ${describe(error)}`;
	}
};
const descriptor = (/** @type {object} */ owner, /** @type {PropertyKey} */ key) => {
	const found = Object.getOwnPropertyDescriptor(owner, key);
	if (found === undefined) return 'none';
	return Object.entries(found)
		.map(([name, value]) => `${name}:${typeof value === 'function' ? 'function' : value}`)
		.join(' ');
};
const prototype = Object.getPrototypeOf(crypto);
const get_random_values = /** @type {(...args: Array<any>) => any} */ (crypto.getRandomValues);
const random_uuid = /** @type {(...args: Array<any>) => any} */ (crypto.randomUUID);

// the shape
check('get_random_values_member', descriptor(prototype, 'getRandomValues'));
check('random_uuid_member', descriptor(prototype, 'randomUUID'));
check('functions', [
	get_random_values.name,
	get_random_values.length,
	random_uuid.name,
	random_uuid.length
]);
check('own_keys', Object.getOwnPropertyNames(prototype).sort());

// every integer-type typed array is filled in place and returned; a draw of 64 bytes that all
// come back zero has odds of 2^-512
for (const Kind of [
	Int8Array,
	Uint8Array,
	Uint8ClampedArray,
	Int16Array,
	Uint16Array,
	Int32Array,
	Uint32Array,
	BigInt64Array,
	BigUint64Array
]) {
	const array = new Kind(64 / Kind.BYTES_PER_ELEMENT);
	const returned = crypto.getRandomValues(array);
	const bytes = new Uint8Array(array.buffer);
	check(`fills ${Kind.name}`, [returned === array, bytes.some((byte) => byte !== 0)]);
}

// a view of part of a buffer fills only its own bytes
{
	const buffer = new ArrayBuffer(16);
	crypto.getRandomValues(new Uint8Array(buffer, 4, 8));
	const bytes = new Uint8Array(buffer);
	check('part', [
		bytes.subarray(0, 4).every((byte) => byte === 0),
		bytes.subarray(12).every((byte) => byte === 0),
		bytes.subarray(4, 12).some((byte) => byte !== 0)
	]);
}

// two draws differ
{
	const a = crypto.getRandomValues(new Uint8Array(32));
	const b = crypto.getRandomValues(new Uint8Array(32));
	check(
		'differ',
		a.some((byte, i) => byte !== b[i])
	);
}

// the bounds: 65,536 bytes, by bytes and not elements, and none
check(
	'largest',
	outcome(
		() => crypto.getRandomValues(new Uint8Array(65536)),
		(v) => v.length
	)
);
check(
	'largest_u32',
	outcome(
		() => crypto.getRandomValues(new Uint32Array(16384)),
		(v) => v.length
	)
);
check(
	'empty',
	outcome(
		() => crypto.getRandomValues(new Uint8Array(0)),
		(v) => v.length
	)
);

// a typed array whose `Symbol.toStringTag` lies is filled by its real kind
{
	class Labeled extends Uint8Array {
		get [Symbol.toStringTag]() {
			return 'Float32Array';
		}
	}
	check(
		'subclass',
		outcome(
			() => crypto.getRandomValues(new Labeled(4)),
			(v) => v.length
		)
	);
}

// a detached view holds no bytes and is returned as it is
{
	const buffer = new ArrayBuffer(8);
	const view = new Uint8Array(buffer, 2, 4);
	structuredClone(buffer, { transfer: [buffer] });
	check(
		'detached',
		outcome(
			() => crypto.getRandomValues(view),
			(v) => [v === view, v.length]
		)
	);
}

// `randomUUID`: a version 4 UUID in lowercase hex, its arguments ignored, two never equal
{
	const uuid = crypto.randomUUID();
	check('uuid', [
		typeof uuid,
		/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/.test(uuid)
	]);
	check('uuid_differ', crypto.randomUUID() !== crypto.randomUUID());
	check(
		'uuid_arguments',
		outcome(
			() => random_uuid.call(crypto, 1, 'x'),
			(v) => v.length
		)
	);
	// the version and variant bits over many draws: only `4`, and only `8` to `b`
	const versions = new Set();
	const variants = new Set();
	for (let i = 0; i < 256; i++) {
		const drawn = crypto.randomUUID();
		versions.add(drawn[14]);
		variants.add(drawn[19]);
	}
	check('uuid_bits', [[...versions].sort().join(''), [...variants].sort().join('')]);
}

// every refusal, in the order the checks run: the receiver, the count, the view, its buffer,
// its type, then its length
/** @type {Array<[string, () => unknown]>} */
const refusals = [
	['this_object', () => get_random_values.call({}, new Uint8Array(1))],
	['this_undefined', () => get_random_values.call(undefined, new Uint8Array(1))],
	['this_prototype', () => get_random_values.call(prototype, new Uint8Array(1))],
	['this_before_count', () => crypto.getRandomValues.call({})],
	['no_arguments', () => get_random_values.call(crypto)],
	['undefined', () => crypto.getRandomValues(/** @type {any} */ (undefined))],
	['number', () => crypto.getRandomValues(/** @type {any} */ (1))],
	['array', () => crypto.getRandomValues(/** @type {any} */ ([1, 2]))],
	['array_buffer', () => crypto.getRandomValues(/** @type {any} */ (new ArrayBuffer(4)))],
	['shared_view', () => crypto.getRandomValues(new Uint8Array(new SharedArrayBuffer(4)))],
	[
		'growable_shared',
		() => crypto.getRandomValues(new Uint8Array(new SharedArrayBuffer(8, { maxByteLength: 16 })))
	],
	[
		'resizable',
		() => crypto.getRandomValues(new Uint8Array(new ArrayBuffer(8, { maxByteLength: 16 })))
	],
	[
		'resizable_data_view',
		() =>
			crypto.getRandomValues(
				/** @type {any} */ (new DataView(new ArrayBuffer(8, { maxByteLength: 16 })))
			)
	],
	[
		'resizable_out_of_bounds',
		() => {
			const buffer = new ArrayBuffer(8, { maxByteLength: 16 });
			const view = new Uint8Array(buffer, 4, 4);
			buffer.resize(2);
			return crypto.getRandomValues(view);
		}
	],
	[
		'resizable_detached',
		() => {
			const buffer = new ArrayBuffer(8, { maxByteLength: 16 });
			const view = new Uint8Array(buffer);
			structuredClone(buffer, { transfer: [buffer] });
			return crypto.getRandomValues(view);
		}
	],
	[
		'resizable_before_length',
		() => crypto.getRandomValues(new Uint8Array(new ArrayBuffer(70000, { maxByteLength: 70001 })))
	],
	['float16', () => crypto.getRandomValues(/** @type {any} */ (new Float16Array(4)))],
	['float32', () => crypto.getRandomValues(/** @type {any} */ (new Float32Array(4)))],
	['float64', () => crypto.getRandomValues(/** @type {any} */ (new Float64Array(4)))],
	[
		'data_view',
		() => crypto.getRandomValues(/** @type {any} */ (new DataView(new ArrayBuffer(4))))
	],
	['too_long', () => crypto.getRandomValues(new Uint8Array(65537))],
	['too_long_u32', () => crypto.getRandomValues(new Uint32Array(16385))],
	[
		'type_before_length',
		() => crypto.getRandomValues(/** @type {any} */ (new Float32Array(20000)))
	],
	['uuid_this_object', () => random_uuid.call({})],
	['uuid_this_undefined', () => random_uuid.call(undefined)],
	['new_get_random_values', () => new /** @type {any} */ (crypto.getRandomValues)()],
	['new_random_uuid', () => new /** @type {any} */ (crypto.randomUUID)()]
];
for (const [name, f] of refusals) check(name, outcome(f));
// the length refusal's own fields
try {
	crypto.getRandomValues(new Uint8Array(65537));
} catch (error) {
	const e = /** @type {any} */ (error);
	check('quota_error', [e instanceof DOMException, e.code, String(e.quota), String(e.requested)]);
}

const text = lines.join('\n');
console.log(text);
export default lines;
