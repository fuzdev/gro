// `WebAssembly.compileStreaming` and `instantiateStreaming`, each line `name=outcome`: what they
// take, what they refuse and in what order, when they read each argument, and the modules they make.
// Node's lines are in `wasm_streaming.txt`.

/**
 * @param {string} name
 * @param {unknown} value
 */
const line = (name, value) => console.log(`${name}=${value}`);

/** @param {any} error */
const describe = (error) =>
	error instanceof Error
		? `${error.constructor.name} ${error.name}: ${error.message}`
		: String(error);

/**
 * What `attempt` settles to: the class of what it resolves with, or its error.
 * @param {string} name
 * @param {() => unknown} attempt
 */
const settles = async (name, attempt) => {
	/** @type {string} */
	let outcome;
	try {
		const promise = attempt();
		try {
			const value = /** @type {any} */ (await promise);
			outcome =
				value instanceof WebAssembly.Module
					? `module ${JSON.stringify(WebAssembly.Module.exports(value))}`
					: `${Object.keys(value)} ${value.module instanceof WebAssembly.Module} ` +
						`${value.instance instanceof WebAssembly.Instance} ${value.instance.exports.f?.()}`;
		} catch (error) {
			outcome = `rejected ${describe(error)}`;
		}
	} catch (error) {
		outcome = `threw ${describe(error)}`;
	}
	line(name, outcome);
};

/** An empty module. */
const empty = new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0]);
/** A module that exports `f`, which returns 42. */
const answer = new Uint8Array([
	0, 97, 115, 109, 1, 0, 0, 0, 1, 5, 1, 96, 0, 1, 127, 3, 2, 1, 0, 7, 5, 1, 1, 102, 0, 0, 10, 6, 1,
	4, 0, 65, 42, 11
]);
/** A module that imports the function `m.f`. */
const importing = new Uint8Array([
	0, 97, 115, 109, 1, 0, 0, 0, 1, 4, 1, 96, 0, 0, 2, 7, 1, 1, 109, 1, 102, 0, 0
]);

/**
 * @param {any} [body]
 * @param {string | null} [type]
 * @param {number} [status]
 */
const respond = (body = answer, type = 'application/wasm', status = 200) =>
	new Response(body, { status, headers: type === null ? {} : { 'content-type': type } });

for (const method of /** @type {const} */ (['compileStreaming', 'instantiateStreaming'])) {
	const own = Object.getOwnPropertyDescriptor(WebAssembly, method);
	const streaming = /** @type {any} */ (WebAssembly[method]);
	line(`${method}_shape`, [
		own?.writable,
		own?.enumerable,
		own?.configurable,
		streaming.name,
		streaming.length
	]);
	line(`${method}_prototype`, Object.hasOwn(streaming, 'prototype'));

	/**
	 * @param {string} name
	 * @param {() => unknown} attempt
	 */
	const check = (name, attempt) => settles(`${method}_${name}`, attempt);
	await check('constructed', () => new streaming(respond()));

	// what it takes: a response, or what settles to one, whatever its body
	await check('response', () => streaming(respond()));
	await check('promise', () => streaming(Promise.resolve(respond())));
	await check('thenable', () =>
		streaming({ then: (/** @type {any} */ resolve) => resolve(respond()) })
	);
	await check('detached_method', () => (0, streaming)(respond(empty)));
	await check('stream', () =>
		streaming(
			respond(
				new ReadableStream({
					start(controller) {
						for (const byte of answer) controller.enqueue(new Uint8Array([byte]));
						controller.close();
					}
				})
			)
		)
	);
	await check('blob', () => streaming(respond(new Blob([answer]))));
	await check('clone', () => {
		const response = respond();
		response.clone();
		return streaming(response);
	});
	await check('own_stream', () => {
		const response = respond();
		void response.body;
		return streaming(response);
	});
	await check('type_case', () => streaming(respond(empty, 'Application/WASM')));
	await check('type_space', () => streaming(respond(empty, '\t application/wasm ')));
	// a blob's type is the header as it was given, spaces and all
	await check('type_blob_space', () =>
		streaming(new Response(new Blob([empty], { type: ' application/wasm ' })))
	);
	await check('status_299', () => streaming(respond(empty, 'application/wasm', 299)));

	// what it refuses
	await check('no_args', () => streaming());
	await check('number', () => streaming(42));
	await check('bytes', () => streaming(answer));
	await check('response_like', () => streaming(Object.create(Response.prototype)));
	await check('no_type', () => streaming(respond(answer, null)));
	await check('text_body', () => streaming(new Response('a')));
	await check('type_parameter', () => streaming(respond(answer, 'application/wasm;charset=x')));
	await check('type_twice', () => {
		const response = respond();
		response.headers.append('content-type', 'application/wasm');
		return streaming(response);
	});
	await check('status_404', () => streaming(respond(answer, 'application/wasm', 404)));
	await check('type_before_status', () => streaming(respond(answer, 'text/plain', 404)));
	await check('error_response', () => streaming(Response.error()));
	await check('null_body', () => streaming(respond(null)));
	await check('not_wasm', () => streaming(respond('hello')));
	await check('truncated', () => streaming(respond(answer.slice(0, -1))));
	await check('used', async () => {
		const response = respond();
		await response.bytes();
		return streaming(response);
	});
	await check('locked', () => {
		const response = respond();
		response.body?.getReader();
		return streaming(response);
	});
	await check('bad_chunk', () =>
		streaming(
			respond(
				new ReadableStream({
					start(controller) {
						controller.enqueue('text');
						controller.close();
					}
				})
			)
		)
	);
	await check('stream_error', () =>
		streaming(
			respond(
				new ReadableStream({
					pull(controller) {
						controller.error(new RangeError('from the source'));
					}
				})
			)
		)
	);
	await check('rejected', () => streaming(Promise.reject('mine')));
	await check('rejecting_thenable', () =>
		streaming({
			then: (/** @type {any} */ _, /** @type {any} */ reject) => reject(new RangeError('mine'))
		})
	);
	await check('then_throws', () =>
		streaming({
			get then() {
				throw new RangeError('from then');
			}
		})
	);

	// the body it read is used
	const read = respond();
	await streaming(read);
	line(`${method}_body_used`, read.bodyUsed);

	// the bytes are the response's, whatever the program does to the buffer after
	const mine = answer.slice();
	const pending = streaming(respond(mine));
	mine.fill(0);
	await check('bytes_copied', () => pending);
}

// options are read at the call, ahead of the source's settling, each once
for (const method of /** @type {const} */ (['compileStreaming', 'instantiateStreaming'])) {
	/** @type {Array<string>} */
	const order = [];
	const options = {
		get builtins() {
			order.push('builtins');
			return [];
		},
		get importedStringConstants() {
			order.push('importedStringConstants');
			return undefined;
		}
	};
	/** @param {any} source @param {any} given */
	const call = (source, given) =>
		method === 'compileStreaming'
			? WebAssembly.compileStreaming(source, given)
			: /** @type {any} */ (WebAssembly).instantiateStreaming(source, {}, given);
	const pending = call(respond(), options);
	line(`${method}_options_at_call`, order);
	await pending;
	line(`${method}_options_after`, order);
	await settles(`${method}_options_number`, () => call(respond(), 1));
	await settles(`${method}_options_null`, () => call(respond(), null));
	await settles(`${method}_options_throw`, () =>
		call(respond(), {
			get builtins() {
				throw new RangeError('from options');
			}
		})
	);
	const bad = Promise.reject('mine');
	bad.catch(() => {});
	await settles(`${method}_options_throw_before_source`, () =>
		call(bad, {
			get builtins() {
				throw new RangeError('from options');
			}
		})
	);
}

// the options are read as V8 reads a compile's, whatever the list is: its length once, then each
// index it has
/** @type {Array<string>} */
let log = [];
/**
 * `target`, which logs each member asked for and each read.
 * @param {string} name
 * @param {object} target
 */
const logged = (name, target) =>
	/** @type {any} */ (
		new Proxy(target, {
			get(own, key) {
				log.push(`${name}.${String(key)}`);
				return Reflect.get(own, key);
			},
			has(own, key) {
				log.push(`${String(key)} in ${name}`);
				return Reflect.has(own, key);
			}
		})
	);
let growing = 0;
for (const [name, list] of /** @type {Array<[string, unknown]>} */ ([
	['array', ['js-string', 'text-encoder']],
	['sparse', { length: 3, 1: 'js-string' }],
	['length_object', { length: { valueOf: () => (log.push('valueOf'), 2) }, 0: 'js-string' }],
	['length_string', { length: '1', 0: 'js-string' }],
	['length_negative', { length: -1 }],
	['length_fraction', { length: 1.5, 0: 'js-string', 1: 'js-string' }],
	['length_symbol', { length: Symbol('s') }],
	['length_bigint', { length: 1n, 0: 'js-string' }],
	[
		'length_growing',
		{
			get length() {
				return Math.min(++growing, 5);
			}
		}
	],
	['function', () => {}],
	['not_strings', [1, 'js-string', null]],
	['string', 'js-string']
])) {
	log = [];
	growing = 0;
	const builtins = typeof list === 'string' ? list : logged('list', /** @type {object} */ (list));
	const pending = /** @type {any} */ (WebAssembly).compileStreaming(
		respond(empty),
		logged('options', { builtins, importedStringConstants: 's' })
	);
	const at_call = log.join(' ');
	await settles(`names_${name}`, () => pending);
	line(`names_${name}_reads`, at_call);
}

// a module of the string constants the options name takes no import for them
const strings = new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0, 2, 8, 1, 1, 115, 1, 97, 3, 111, 0]);
const constants = { importedStringConstants: 's' };
await settles('compile_strings', () =>
	/** @type {any} */ (WebAssembly).compileStreaming(respond(strings), constants)
);
await settles('instantiate_strings', () =>
	/** @type {any} */ (WebAssembly).instantiateStreaming(respond(strings), undefined, constants)
);

// the builtins an options object names are the ones it named at the call
const names = ['wasm:js-string', 'length'].map((name) => [
	name.length,
	...new TextEncoder().encode(name)
]);
const measuring = new Uint8Array([
	0,
	97,
	115,
	109,
	1,
	0,
	0,
	0,
	1,
	6,
	1,
	96,
	1,
	111,
	1,
	127,
	2,
	25,
	1,
	...names.flat(),
	0,
	0
]);
const builtins = ['js-string'];
const measured = /** @type {any} */ (WebAssembly).compileStreaming(respond(measuring), {
	builtins
});
builtins.length = 0;
line('builtins_at_call', WebAssembly.Module.imports(await measured).length);
line(
	'builtins_none',
	WebAssembly.Module.imports(await WebAssembly.compileStreaming(respond(measuring))).length
);

// imports: checked at the call, read once the module is compiled
const instantiate = /** @type {any} */ (WebAssembly.instantiateStreaming);
await settles('imports_number', () => instantiate(respond(), 1));
await settles('imports_null', () => instantiate(respond(), null));
await settles('imports_number_before_source', () => instantiate(42, 1));
await settles('imports_missing', () => instantiate(respond(importing)));
await settles('imports_empty', () => instantiate(respond(importing), {}));
await settles('imports_given', () => instantiate(respond(importing), { m: { f() {} } }));
/** @type {Array<string>} */
const reads = [];
const lazy = {
	get m() {
		reads.push('m');
		return { f() {} };
	}
};
const waiting = instantiate(respond(importing), lazy);
line('imports_at_call', reads.length);
await waiting;
line('imports_after', reads);
await settles('imports_unread_when_refused', () => instantiate(respond(importing, 'a/b'), lazy));
line('imports_unread', reads);

// a program's `then` on every object sees no bytes of the module, and changes none
/** @type {Array<unknown>} */
const seen = [];
Object.defineProperty(Object.prototype, 'then', {
	configurable: true,
	get() {
		if (ArrayBuffer.isView(this) || this instanceof ArrayBuffer) seen.push(this);
		return undefined;
	}
});
await WebAssembly.compileStreaming(respond());
delete (/** @type {any} */ (Object.prototype).then);
line('then_sees', seen.length);

// the realm's own error, after the program replaces the global
const RealTypeError = TypeError;
/** @type {any} */ (globalThis).TypeError = function TypeError() {};
const error = await WebAssembly.compileStreaming(/** @type {any} */ (1)).catch(
	(/** @type {unknown} */ caught) => caught
);
line('own_error', error instanceof RealTypeError);
