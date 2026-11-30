// `structuredClone`'s transfer list, its options, and what it can't clone or transfer, a line
// per case: what it returns or throws, and what's left of the buffers it was handed. It runs
// under Node too, and `structured_clone.txt` is what Node 24 prints for it
// (`node structured_clone.js > structured_clone.txt`), which gro's test holds the run to but for
// the lines it names.
const lines = [];
const check = (/** @type {string} */ name, /** @type {unknown} */ value) =>
	lines.push(`${name}=${value}`);
/** What calling `f` throws, by its class, name, and message, or `returned`. */
const thrown = (/** @type {() => unknown} */ f) => {
	try {
		f();
		return 'returned';
	} catch (error) {
		const { constructor, name, message } = /** @type {Error} */ (error);
		return `${constructor.name} ${name}: ${message}`;
	}
};
const any = /** @type {any} */ (structuredClone);
const filled = (/** @type {number} */ length) => {
	const buffer = new ArrayBuffer(length);
	new Uint8Array(buffer).fill(7);
	return buffer;
};
const detached = () => {
	const buffer = new ArrayBuffer(2);
	structuredClone(buffer, { transfer: [buffer] });
	return buffer;
};

check('shape', `${structuredClone.name} ${structuredClone.length}`);

// what a transfer moves: the source detached, the clone holding its bytes
{
	const buffer = filled(8);
	const moved = structuredClone(buffer, { transfer: [buffer] });
	check(
		'transfer',
		`${moved.byteLength} ${new Uint8Array(moved)[7]} ${buffer.byteLength} ${buffer.detached}`
	);
	new Uint8Array(moved)[0] = 9;
	check('moved_usable', `${new Uint8Array(moved)[0]} ${moved.detached}`);
}
{
	const buffer = filled(8);
	const view = new Uint16Array(buffer, 2, 2);
	const clone = structuredClone(view, { transfer: [buffer] });
	check(
		'view',
		`${clone.byteOffset} ${clone.length} ${clone.buffer.byteLength} ${clone[0]} ${buffer.byteLength}`
	);
}
{
	const inner = filled(4);
	const nested = structuredClone({ deep: { bytes: new Uint8Array(inner) } }, { transfer: [inner] });
	check('nested', `${nested.deep.bytes[0]} ${nested.deep.bytes.length} ${inner.byteLength}`);
}
{
	const buffer = new ArrayBuffer(4, { maxByteLength: 16 });
	const clone = structuredClone(buffer, { transfer: [buffer] });
	check(
		'resizable',
		`${clone.resizable} ${clone.maxByteLength} ${clone.byteLength} ${buffer.detached}`
	);
}
{
	const buffer = filled(4);
	check('unreferenced', `${structuredClone(1, { transfer: [buffer] })} ${buffer.detached}`);
}
{
	const buffers = Array.from({ length: 1000 }, () => new ArrayBuffer(1));
	const clone = structuredClone(buffers, { transfer: buffers });
	check('many', `${clone.length} ${buffers.every((buffer) => buffer.detached)}`);
}
{
	const buffer = filled(4);
	const listed = { [Symbol.iterator]: () => [buffer][Symbol.iterator]() };
	let reads = 0;
	const options = {
		get transfer() {
			reads++;
			return listed;
		}
	};
	structuredClone(buffer, options);
	check('options_read_once', `${reads} ${buffer.detached}`);
}
{
	const buffer = filled(4);
	const original = Array.prototype[Symbol.iterator];
	let iterations = 0;
	Array.prototype[Symbol.iterator] = function () {
		iterations++;
		return original.call(this);
	};
	try {
		structuredClone(buffer, { transfer: [buffer] });
	} finally {
		Array.prototype[Symbol.iterator] = original;
	}
	check('list_iterated_once', `${iterations} ${buffer.detached}`);
}

// a refused transfer list, the buffer before the bad item left attached
/** @type {Record<string, () => unknown>} */
const bad_items = {
	plain_object: () => ({}),
	view: () => new Uint8Array(1),
	shared: () => new SharedArrayBuffer(1),
	proxy: () => new Proxy(new ArrayBuffer(1), {}),
	stream: () => new ReadableStream(),
	detached,
	not_an_object: () => 1
};
for (const [name, make] of Object.entries(bad_items)) {
	const buffer = filled(8);
	const error = thrown(() => structuredClone(buffer, { transfer: [buffer, make()] }));
	check(`bad_${name}`, `${error} | ${buffer.byteLength} ${buffer.detached}`);
}
{
	const buffer = filled(8);
	const error = thrown(() => structuredClone(buffer, { transfer: [buffer, buffer] }));
	check('bad_duplicate', `${error} | ${buffer.byteLength}`);
}
{
	const gone = detached();
	check(
		'bad_detached_twice',
		thrown(() => structuredClone(1, { transfer: [gone, gone] }))
	);
}
{
	const buffer = filled(8);
	const memory = new WebAssembly.Memory({ initial: 1 });
	const error = thrown(() => structuredClone(buffer, { transfer: [buffer, memory.buffer] }));
	check('bad_wasm_memory', `${error} | ${buffer.byteLength} ${memory.buffer.byteLength}`);
}
{
	const memory = new WebAssembly.Memory({ initial: 1 });
	check(
		'bad_wasm_memory_then_object',
		thrown(() => structuredClone(1, { transfer: [memory.buffer, {}] }))
	);
	check(
		'bad_object_then_detached',
		thrown(() => structuredClone(1, { transfer: [{}, detached()] }))
	);
}

// a value that fails to clone leaves the transferred buffers attached
{
	const buffer = filled(8);
	const error = thrown(() => structuredClone({ buffer, f() {} }, { transfer: [buffer] }));
	check('bad_value_function', `${error} | ${buffer.byteLength} ${new Uint8Array(buffer)[7]}`);
}
{
	const first = filled(8);
	const second = filled(8);
	const error = thrown(() =>
		structuredClone({ first, second, symbol: Symbol('s') }, { transfer: [first, second] })
	);
	check('bad_value_symbol', `${error} | ${first.byteLength} ${second.byteLength}`);
}
{
	const buffer = filled(8);
	const value = {
		get boom() {
			throw new RangeError('from a getter');
		}
	};
	const error = thrown(() => structuredClone({ buffer, value }, { transfer: [buffer] }));
	check('bad_value_getter', `${error} | ${buffer.byteLength}`);
}

// a listed buffer the value's own code moves elsewhere while it serializes
{
	const buffer = filled(8);
	/** @type {ArrayBuffer | undefined} */
	let moved;
	const value = {
		get moving() {
			moved = buffer.transfer();
			return 1;
		},
		buffer
	};
	const error = thrown(() => structuredClone(value, { transfer: [buffer] }));
	check('detached_while_serializing', `${error} | ${moved?.byteLength} ${buffer.detached}`);
}
{
	const buffer = filled(8);
	/** @type {ArrayBuffer | undefined} */
	let moved;
	const value = {
		get moving() {
			moved = structuredClone(buffer, { transfer: [buffer] });
			return 1;
		},
		buffer
	};
	const error = thrown(() => structuredClone(value, { transfer: [buffer] }));
	check('detached_by_a_nested_clone', `${error} | ${moved?.byteLength} ${buffer.detached}`);
}
// and one the value doesn't hold, beside one it does
{
	const kept = filled(8);
	const buffer = filled(8);
	/** @type {ArrayBuffer | undefined} */
	let moved;
	const value = {
		kept,
		get moving() {
			moved = buffer.transfer();
			return 1;
		}
	};
	const error = thrown(() => structuredClone(value, { transfer: [kept, buffer] }));
	check(
		'detached_while_serializing_not_in_value',
		`${error} | ${moved?.byteLength} ${buffer.detached} ${kept.byteLength} ${kept.detached}`
	);
}
{
	const kept = filled(8);
	const buffer = filled(8);
	/** @type {ArrayBuffer | undefined} */
	let moved;
	const value = {
		kept,
		get moving() {
			moved = structuredClone(buffer, { transfer: [buffer] });
			return 1;
		}
	};
	const error = thrown(() => structuredClone(value, { transfer: [kept, buffer] }));
	check(
		'detached_by_a_nested_clone_not_in_value',
		`${error} | ${moved?.byteLength} ${buffer.detached} ${kept.byteLength} ${kept.detached}`
	);
}

// a value's own method under deno_core's host-object brand is a method like any other
{
	const brand = Symbol.for('Deno.core.hostObject');
	const forged = () => ({ inner: { [brand]: () => 1 } });
	check(
		'forged_host_object',
		thrown(() => structuredClone(forged()))
	);
	const buffer = filled(8);
	const error = thrown(() => structuredClone({ buffer, forged: forged() }, { transfer: [buffer] }));
	check('forged_host_object_with_transfer', `${error} | ${buffer.byteLength}`);
}

// a `SharedArrayBuffer` in the value clones as one sharing its memory
{
	const shared = new SharedArrayBuffer(4);
	const clone = structuredClone({ a: shared, b: shared });
	new Uint8Array(clone.a)[0] = 3;
	check(
		'shared',
		`${clone.a === clone.b} ${clone.a instanceof SharedArrayBuffer} ${new Uint8Array(shared)[0]}`
	);
}
{
	const shared = new SharedArrayBuffer(4);
	const buffer = filled(4);
	const clone = structuredClone({ shared, buffer }, { transfer: [buffer] });
	new Uint8Array(clone.shared)[1] = 5;
	check('shared_with_transfer', `${new Uint8Array(shared)[1]} ${buffer.detached}`);
}
{
	const shared = new SharedArrayBuffer(4);
	check(
		'shared_then_function',
		thrown(() => structuredClone({ shared, f() {} }))
	);
}

// a value passed on its own, with no transfer
{
	const buffer = new ArrayBuffer(4, { maxByteLength: 16 });
	const clone = structuredClone(buffer);
	check('resizable_value', `${clone.resizable} ${clone.maxByteLength} ${buffer.detached}`);
	check(
		'detached_value',
		thrown(() => structuredClone(detached()))
	);
	const gone = new ArrayBuffer(2);
	const view = new Uint8Array(gone);
	structuredClone(gone, { transfer: [gone] });
	check(
		'detached_view_value',
		thrown(() => structuredClone(view))
	);
}

// options and values refused
/** @type {Record<string, () => unknown>} */
const refused = {
	options_string: () => any({}, 'x'),
	options_null: () => any({}, null),
	transfer_null: () => any({}, { transfer: null }),
	transfer_number: () => any({}, { transfer: 1 }),
	function: () => structuredClone(() => {}),
	symbol: () => structuredClone(Symbol('s')),
	symbol_with_options: () => structuredClone(Symbol('s'), {}),
	url: () => structuredClone(new URL('https://example.test/')),
	no_value: () => any()
};
for (const [name, f] of Object.entries(refused)) check(name, thrown(f));

console.log(lines.join('\n'));
