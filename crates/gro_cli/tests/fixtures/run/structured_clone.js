// `structuredClone`'s transfer list, its options, and what it can't clone or transfer, a line
// per case: what it returns or throws, and what's left of the buffers it was handed. It runs
// under Node too, and `structured_clone.txt` is what Node 26 prints for it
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
	const unread = {
		get read() {
			throw new Error('read');
		}
	};
	check(
		'bad_wasm_memory_unread',
		thrown(() => structuredClone(unread, { transfer: [memory.buffer] }))
	);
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

// a property under deno_core's host-object key is a property like any other, which no clone holds
{
	const key = Symbol.for('Deno.core.hostObject');
	const forged = () => ({ a: 1, inner: { b: 2, [key]: () => 1 } });
	check('host_object_key', JSON.stringify(structuredClone(forged())));
	check('host_object_key_not_a_method', JSON.stringify(structuredClone({ a: 1, [key]: 'x' })));
	const inherits = Object.create({ [key]: () => 1 });
	check('host_object_key_inherited', JSON.stringify(structuredClone(inherits)));
	const buffer = filled(8);
	const clone = structuredClone({ buffer, forged: forged() }, { transfer: [buffer] });
	check('host_object_key_with_transfer', `${clone.forged.inner.b} ${buffer.byteLength}`);
}

// what the value's own code throws is thrown as it is, its class and identity kept
{
	class Mine extends TypeError {}
	for (const boom of [new Mine('mine'), new TypeError('plain'), 'a string', undefined]) {
		const value = {
			get a() {
				throw boom;
			}
		};
		/** @type {Array<string>} */
		const kept = [];
		for (const transfer of [undefined, [], [new ArrayBuffer(1)]]) {
			try {
				structuredClone(value, transfer && { transfer });
				kept.push('returned');
			} catch (error) {
				kept.push(String(error === boom));
			}
		}
		check(`getter_throws_${String(boom)}`, kept.join(' '));
	}
}

// a proxy is refused, wherever it is, with none of its traps run
/** @param {string} name */
const check_proxies = (name) => {
	/** @type {Array<string>} */
	const traps = [];
	const handler = new Proxy(
		{},
		{
			get(_, trap) {
				traps.push(String(trap));
			}
		}
	);
	const proxy = new Proxy({}, handler);
	check(
		name,
		[
			thrown(() => structuredClone(proxy)),
			thrown(() => structuredClone({ proxy })),
			JSON.stringify(structuredClone(Object.create(proxy, {}))),
			`traps: [${traps.join(' ')}]`
		].join(' | ')
	);
};
check_proxies('proxies');

// a compiled module clones as one
{
	const module = new WebAssembly.Module(new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0]));
	const buffer = filled(8);
	const clone = structuredClone({ a: module, b: module, buffer }, { transfer: [buffer] });
	check(
		'wasm_module',
		`${clone.a === clone.b} ${clone.a !== module} ${
			new WebAssembly.Instance(clone.a) instanceof WebAssembly.Instance
		} ${buffer.detached}`
	);
	check('wasm_module_value', structuredClone(module) instanceof WebAssembly.Module);
}

// the platform's objects: the ones with a clone of their own, the ones that clone as the plain data
// they hold, and the ones refused, on their own and in a value
{
	const blob = new Blob(['ab', new Blob(['c'])], { type: 'a/b' });
	const clone = structuredClone({ a: blob, b: blob });
	check(
		'blob',
		`${clone.a === clone.b} ${clone.a !== blob} ${clone.a.constructor.name} ${clone.a.size} ${
			clone.a.type
		} ${await clone.a.text()} ${await clone.a.slice(1).text()} ${await blob.text()}`
	);
	const file = structuredClone(new File([blob], 'name', { type: 'c/d', lastModified: 5 }));
	check(
		'file',
		`${file.constructor.name} ${file.name} ${file.type} ${file.lastModified} ${await file.text()}`
	);
	const subclassed = structuredClone(new (class extends Blob {})(['ab']));
	check('blob_subclass', `${subclassed.constructor.name} ${await subclassed.text()}`);
}
{
	const exception = new DOMException('no', { name: 'AbortError', cause: 1 });
	const clone = structuredClone({ a: exception, b: exception });
	check(
		'exception',
		`${clone.a === clone.b} ${clone.a instanceof DOMException} ${clone.a} ${clone.a.code} ${
			clone.a.stack === exception.stack
		} ${clone.a.cause}`
	);
	const stack = { frames: [1] };
	Object.defineProperty(exception, 'stack', { value: stack });
	const copied = /** @type {any} */ (structuredClone(exception).stack);
	check('exception_stack', `${JSON.stringify(copied)} ${copied !== stack}`);
	Object.defineProperty(exception, 'message', { value: 'other' });
	check('exception_patched', structuredClone(exception).message);
}
// an object on an exception's `stack` is cloned with the rest of the value
{
	const framed = (/** @type {unknown} */ stack) =>
		/** @type {any} */ (
			Object.defineProperty(new DOMException('no', 'AbortError'), 'stack', { value: stack })
		);
	const stack = { frames: [1] };
	const exception = framed(stack);
	const after = structuredClone({ exception, stack });
	const before = structuredClone({ stack, exception });
	check(
		'exception_stack_shared',
		`${after.exception.stack === after.stack} ${before.exception.stack === before.stack} ${
			after.stack !== stack
		}`
	);
	const [first, second] = structuredClone([exception, framed(stack)]);
	check('exception_stack_of_two', `${first !== second} ${first.stack === second.stack}`);
	/** @type {{exception?: any}} */
	const holder = {};
	holder.exception = framed(holder);
	const cycle = structuredClone(holder.exception);
	check(
		'exception_stack_cycle',
		`${cycle.stack.exception === cycle} ${cycle !== holder.exception}`
	);
	const nested = structuredClone(framed({ inner: exception, stack }));
	check('exception_stack_nested', nested.stack.inner.stack === nested.stack.stack);
	check('exception_stack_number', structuredClone(framed(1)).stack);

	const buffer = filled(8);
	const moved = structuredClone(framed({ buffer }), { transfer: [buffer] }).stack.buffer;
	check(
		'exception_stack_moves',
		`${new Uint8Array(moved)[7]} ${moved.byteLength} ${buffer.detached}`
	);

	const taken = filled(8);
	const taking = {
		get take() {
			return taken.transfer().byteLength;
		}
	};
	const error = thrown(() =>
		structuredClone({ exception: framed(taking), taken }, { transfer: [taken] })
	);
	check('exception_stack_detaches', `${error} | ${taken.detached}`);

	/** @type {Array<string>} */
	const read = [];
	structuredClone({
		exception: framed({
			get stack() {
				read.push('stack');
				return 1;
			}
		}),
		get rest() {
			read.push('rest');
			return 1;
		}
	});
	check('exception_stack_read_last', read.join(' '));

	const boom = {
		get boom() {
			throw new RangeError('from a getter');
		}
	};
	const throwing = Object.defineProperty(new DOMException('no', 'AbortError'), 'stack', {
		get: () => boom.boom
	});
	for (const [name, exception] of Object.entries({
		throws: throwing,
		holds_a_throw: framed(boom),
		is_a_function: framed(() => {})
	})) {
		const buffer = filled(8);
		const error = thrown(() => structuredClone({ exception, buffer }, { transfer: [buffer] }));
		check(`exception_stack_${name}`, `${error} | ${buffer.byteLength}`);
	}
}
// objects of the platform's whose prototype the program replaced
{
	/** @type {(object: object, prototype: object) => string} */
	const swapped = (object, prototype) => {
		Object.setPrototypeOf(object, prototype);
		try {
			const clone = structuredClone(/** @type {any} */ (object));
			return clone === undefined ? 'undefined' : `${clone.constructor.name} ${clone.message}`;
		} catch (error) {
			return `${error}`;
		}
	};
	check('swapped_headers', swapped(new Headers(), new Proxy(Headers.prototype, {})));
	check('swapped_blob_proxied', swapped(new Blob(), new Proxy(Blob.prototype, {})));
	check('swapped_blob', swapped(new Blob(), File.prototype));
	check('swapped_exception', swapped(new DOMException('no', 'AbortError'), Error.prototype));
}
try {
	crypto.getRandomValues(new Uint8Array(65_537));
} catch (error) {
	const clone = structuredClone(/** @type {any} */ (error));
	check('quota_exceeded', `${clone.constructor.name} ${clone.name} ${clone.code} ${clone.quota}`);
}
/** @type {any} */
let default_controller;
new ReadableStream({ start: (controller) => void (default_controller = controller) });
/** @type {any} */
let byte_controller;
/** @type {any} */
let byob_request;
{
	const stream = new ReadableStream({
		type: 'bytes',
		start: (controller) => void (byte_controller = controller),
		pull(controller) {
			byob_request = controller.byobRequest;
			byob_request.respond(1);
		}
	});
	await stream.getReader({ mode: 'byob' }).read(new Uint8Array(1));
}
/** @type {any} */
let writable_controller;
new WritableStream({ start: (controller) => void (writable_controller = controller) });
/** @type {any} */
let transform_controller;
new TransformStream({ start: (controller) => void (transform_controller = controller) });
/** @type {Record<string, () => object>} */
const platform = {
	url: () => new URL('https://example.test/'),
	url_subclass: () => new (class extends URL {})('https://example.test/'),
	search_params: () => new URLSearchParams('a=1'),
	url_pattern: () => new URLPattern({ pathname: '/a' }),
	form_data: () => new FormData(),
	headers: () => new Headers({ a: 'b' }),
	headers_subclass: () => new (class extends Headers {})({ a: 'b' }),
	request: () => new Request('https://example.test/'),
	response: () => new Response('a'),
	readable: () => new ReadableStream(),
	writable: () => new WritableStream(),
	transform: () => new TransformStream(),
	readable_reader: () => new ReadableStream().getReader(),
	readable_byob_reader: () => new ReadableStream({ type: 'bytes' }).getReader({ mode: 'byob' }),
	readable_byob_request: () => byob_request,
	readable_controller: () => default_controller,
	readable_byte_controller: () => byte_controller,
	writable_writer: () => new WritableStream().getWriter(),
	writable_controller: () => writable_controller,
	transform_controller: () => transform_controller,
	byte_length_strategy: () => new ByteLengthQueuingStrategy({ highWaterMark: 1 }),
	count_strategy: () => new CountQueuingStrategy({ highWaterMark: 1 }),
	compression: () => new CompressionStream('gzip'),
	decompression: () => new DecompressionStream('gzip'),
	event: () => new Event('a'),
	error_event: () => new ErrorEvent('a', { message: 'b' }),
	event_target: () => new EventTarget(),
	abort_signal: () => new AbortController().signal,
	text_decoder: () => new TextDecoder(),
	performance: () => performance,
	crypto: () => crypto,
	url_prototype_alone: () => Object.create(URL.prototype),
	headers_prototype_alone: () => Object.create(Headers.prototype),
	form_data_prototype_alone: () => Object.create(FormData.prototype)
};
for (const [name, make] of Object.entries(platform)) {
	const alone = thrown(() => structuredClone(make()));
	const buffer = filled(8);
	const nested = thrown(() => structuredClone({ a: [make()], buffer }, { transfer: [buffer] }));
	check(name, `${alone} | ${nested} | ${buffer.byteLength}`);
}
// and again, now that every class has been used
check_proxies('proxies_later');
{
	const { a } = structuredClone({ a: new Event('a') });
	check('event_clone', `${Object.getPrototypeOf(a) === Object.prototype} ${JSON.stringify(a)}`);
}
// the same clone, of a mark's detail
check(
	'detail_url',
	thrown(() => performance.mark('a', { detail: { a: new URL('https://example.test/') } }))
);
{
	const detail = { bytes: new Uint8Array(filled(4), 1, 2) };
	const clone = performance.mark('a', { detail }).detail;
	check('detail', `${clone !== detail} ${clone.bytes} ${clone.bytes.byteOffset}`);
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

// bytes on their own: a view's span over a copy of the whole buffer
{
	const buffer = filled(8);
	const clone = structuredClone(new Uint8Array(buffer, 2, 3));
	new Uint8Array(buffer)[2] = 1;
	check('bytes', `${clone} ${clone.byteOffset} ${clone.buffer.byteLength} ${buffer.detached}`);
	const shared = structuredClone(new Uint8Array(new SharedArrayBuffer(4), 1));
	check('bytes_shared', `${shared.buffer instanceof SharedArrayBuffer} ${shared.length}`);
	const growing = structuredClone(new Uint8Array(new ArrayBuffer(4, { maxByteLength: 8 }), 1));
	growing.buffer.resize(6);
	check('bytes_resizable', growing.length);
	check('bytes_empty', structuredClone(new Uint8Array(0)).length);
	const subclassed = structuredClone(new (class extends Uint8Array {})(2));
	check('bytes_subclass', subclassed.constructor.name);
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
	no_value: () => any()
};
for (const [name, f] of Object.entries(refused)) check(name, thrown(f));
try {
	any({}, 'x');
} catch (error) {
	check('options_string_code', /** @type {any} */ (error).code);
}

console.log(lines.join('\n'));
