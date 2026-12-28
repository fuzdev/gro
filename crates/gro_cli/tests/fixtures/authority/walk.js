// Every member a program can reach without calling anything but what's below, each a path
// `src/authority_map.json` classifies. The lazy web globals are loaded first, as any program
// can load them, and a global that stays an accessor is walked by the value it gets; no other
// getter runs. The walk starts at the global object and at the seeds, the objects only a call
// reaches: the hidden intrinsics and prototypes, the web objects behind a getter or a method,
// the options each inspection hook is handed, and one instance of each web class, whose own
// keys alone are walked, since what its slots hold depends on how it was made. Each object is
// named by its cheapest path, a data property costing 1, a seed 50, and an accessor's function
// or a `[[Prototype]]` 100, ties broken by the path's text, so a name doesn't move when a kind
// lacks a global that reaches it another way. A function's own `length` and `name` aren't
// members. The walk also lists each web class among the globals that it has no instance of and
// that isn't listed as one no program can make, so a new class fails until it's seeded.

/** @param {PropertyKey} key */
const wellknown = (key) =>
	Object.getOwnPropertyNames(Symbol).find((name) => /** @type {any} */ (Symbol)[name] === key);

/**
 * The key as a path segment: `.name` for an identifier, else bracketed, a symbol as
 * `Symbol.for("…")` from the registry, `Symbol.<name>` if well known, or `Symbol(<description>)`.
 * @param {PropertyKey} key
 */
const segment = (key) => {
	if (typeof key === 'string') {
		return /^[A-Za-z_$][\w$]*$/.test(key) ? '.' + key : '[' + JSON.stringify(key) + ']';
	}
	const symbol = /** @type {symbol} */ (key);
	const registered = Symbol.keyFor(symbol);
	if (registered !== undefined) return '[Symbol.for(' + JSON.stringify(registered) + ')]';
	const name = wellknown(symbol);
	return '[' + (name === undefined ? String(symbol) : 'Symbol.' + name) + ']';
};

/**
 * The path of `key` on the object named `owner`, the global object's members unprefixed.
 * @param {string} owner
 * @param {PropertyKey} key
 */
const child = (owner, key) => {
	const part = segment(key);
	return owner === '' && part.startsWith('.') ? part.slice(1) : owner + part;
};

/**
 * `make()`, or `undefined` where the kind lacks what it makes or refuses it.
 * @param {() => any} make
 */
const attempt = (make) => {
	try {
		return make();
	} catch {
		return undefined;
	}
};

/** The web classes no program can make an instance of, by their global's name. */
const NOT_CONSTRUCTIBLE = new Set();

/** The ECMAScript classes eval stands in for with classes of its own, which aren't web classes. */
const ECMA_STAND_INS = new Set(['FinalizationRegistry', 'WeakRef']);

/** The objects only a call reaches, by name, and the ones walked by their own keys alone. */
const seeds = async () => {
	const proto = Object.getPrototypeOf;
	/** @type {Record<string, Array<unknown>>} */
	const handed = {};
	for (const [name, key, at] of /** @type {const} */ ([
		['node', 'nodejs.util.inspect.custom', 1],
		['private', 'Deno.privateCustomInspect', 0]
	])) {
		attempt(() =>
			console.error({
				[Symbol.for(key)](/** @type {Array<unknown>} */ ...args) {
					handed[name] = [args[at === 1 ? 2 : 0], args[1]];
					return '';
				}
			})
		);
	}
	/** @type {any} */
	let mark;
	attempt(() => {
		mark = performance.mark('walk');
	});
	/** @type {any} */
	const controllers = {};
	const default_stream = new ReadableStream({
		start(controller) {
			controllers.ReadableStreamDefaultController = controller;
		}
	});
	const byte_stream = new ReadableStream({
		type: 'bytes',
		start(controller) {
			controllers.ReadableByteStreamController = controller;
		},
		pull(controller) {
			controllers.ReadableStreamBYOBRequest = controller.byobRequest;
		}
	});
	const byob_reader = byte_stream.getReader({ mode: 'byob' });
	void byob_reader.read(new Uint8Array(1));
	for (let i = 0; i < 100 && !controllers.ReadableStreamBYOBRequest; i++) await null;
	new WritableStream({
		start(controller) {
			controllers.WritableStreamDefaultController = controller;
		}
	});
	new TransformStream({
		start(controller) {
			controllers.TransformStreamDefaultController = controller;
		}
	});
	// the error a draw past the bound throws, of a web class no global names, so the walk sees
	// its class only through it
	const quota_error = attempt(() => {
		try {
			crypto.getRandomValues(new Uint8Array(65537));
		} catch (error) {
			if (/** @type {any} */ (error)?.name === 'QuotaExceededError') return error;
		}
		return undefined;
	});
	/** @type {Record<string, any>} */
	const walked = {
		'%AsyncFunction%': (async () => {}).constructor,
		'%GeneratorFunction%': function* () {}.constructor,
		'%AsyncGeneratorFunction%': async function* () {}.constructor,
		'%AsyncIteratorPrototype%': proto(proto(async function* () {}.prototype)),
		'%TypedArray%': proto(Uint8Array),
		'%AbstractModuleSource%': attempt(() => proto(WebAssembly.Module)),
		'%ArrayIteratorPrototype%': proto([][Symbol.iterator]()),
		'%MapIteratorPrototype%': proto(new Map()[Symbol.iterator]()),
		'%SetIteratorPrototype%': proto(new Set()[Symbol.iterator]()),
		'%StringIteratorPrototype%': proto(''[Symbol.iterator]()),
		'%RegExpStringIteratorPrototype%': proto('a'.matchAll(/a/g)),
		'%IteratorHelperPrototype%': proto(Iterator.from([]).map((x) => x)),
		'%WrapForValidIteratorPrototype%': proto(Iterator.from({ next: () => ({ done: true }) })),
		'%SegmentsPrototype%': attempt(() => proto(new Intl.Segmenter().segment(''))),
		'%SegmentIteratorPrototype%': attempt(() =>
			proto(new Intl.Segmenter().segment('')[Symbol.iterator]())
		),
		'%GlobalPrototype%': proto(globalThis),
		'%Crypto.prototype%': proto(crypto),
		'%FormDataIteratorPrototype%': attempt(() => proto(new FormData().keys())),
		'%HeadersIteratorPrototype%': attempt(() => proto(new Headers().keys())),
		'%QuotaExceededError.prototype%': quota_error && proto(quota_error),
		'%Performance.prototype%': proto(performance),
		'%ReadableStreamAsyncIteratorPrototype%': attempt(() => proto(new ReadableStream().values())),
		'%SubtleCrypto.prototype%': attempt(() => proto(crypto.subtle)),
		'%PerformanceEntry%': attempt(() => proto(proto(mark).constructor)),
		'%PerformanceMark%': attempt(() => proto(mark).constructor),
		'%PerformanceMeasure%': attempt(() => proto(performance.measure('walk')).constructor),
		'%console.inspect%': handed.node?.[0],
		'%console.private_inspect%': handed.private?.[0]
	};
	/** @type {Record<string, any>} */
	const own_keys_only = {
		'%console.inspect_options%': handed.node?.[1],
		'%console.private_inspect_options%': handed.private?.[1],
		'%new PerformanceMark%': mark,
		'%new QuotaExceededError%': quota_error
	};
	/** @type {Record<string, () => any>} */
	const instances = {
		AbortController: () => new AbortController(),
		AbortSignal: () => new AbortController().signal,
		Blob: () => new Blob([]),
		ByteLengthQueuingStrategy: () => new ByteLengthQueuingStrategy({ highWaterMark: 1 }),
		CompressionStream: () => new CompressionStream('gzip'),
		CountQueuingStrategy: () => new CountQueuingStrategy({ highWaterMark: 1 }),
		CustomEvent: () => new CustomEvent('walk'),
		DOMException: () => new DOMException(),
		DecompressionStream: () => new DecompressionStream('gzip'),
		ErrorEvent: () => new ErrorEvent('walk'),
		Event: () => new Event('walk'),
		EventTarget: () => new EventTarget(),
		File: () => new File([], 'walk'),
		FormData: () => new FormData(),
		Headers: () => new Headers({ a: 'walk' }),
		PromiseRejectionEvent: () => new PromiseRejectionEvent('walk', { promise: Promise.resolve() }),
		ReadableByteStreamController: () => controllers.ReadableByteStreamController,
		ReadableStream: () => default_stream,
		ReadableStreamBYOBReader: () => byob_reader,
		ReadableStreamBYOBRequest: () => controllers.ReadableStreamBYOBRequest,
		ReadableStreamDefaultController: () => controllers.ReadableStreamDefaultController,
		ReadableStreamDefaultReader: () => new ReadableStream().getReader(),
		Request: () => new Request('walk:'),
		Response: () => new Response('walk'),
		TextDecoder: () => new TextDecoder(),
		TextDecoderStream: () => new TextDecoderStream(),
		TextEncoder: () => new TextEncoder(),
		TextEncoderStream: () => new TextEncoderStream(),
		TransformStream: () => new TransformStream(),
		TransformStreamDefaultController: () => controllers.TransformStreamDefaultController,
		URL: () => new URL('walk:'),
		URLPattern: () => new URLPattern({}),
		URLSearchParams: () => new URLSearchParams(),
		WritableStream: () => new WritableStream(),
		WritableStreamDefaultController: () => controllers.WritableStreamDefaultController,
		WritableStreamDefaultWriter: () => new WritableStream().getWriter()
	};
	for (const [name, make] of Object.entries(instances)) {
		own_keys_only['%new ' + name + '%'] = attempt(make);
	}
	/** @type {Array<string>} */
	const unseeded = [];
	for (const key of Reflect.ownKeys(globalThis)) {
		if (typeof key !== 'string') continue;
		const value = Reflect.get(globalThis, key);
		const is_class =
			typeof value === 'function' && Function.prototype.toString.call(value).startsWith('class');
		if (
			is_class &&
			!(key in instances) &&
			!NOT_CONSTRUCTIBLE.has(key) &&
			!ECMA_STAND_INS.has(key)
		) {
			unseeded.push(key);
		}
	}
	return { walked, own_keys_only, unseeded };
};

/** @param {unknown} value */
const is_object = (value) =>
	(typeof value === 'object' && value !== null) || typeof value === 'function';

/**
 * Every member's path, sorted, a path reached twice listed twice, and each web class among the
 * globals with no instance seeded that isn't listed as one no program can make.
 */
export const walk = async () => {
	for (const key of Reflect.ownKeys(globalThis)) {
		if (Reflect.getOwnPropertyDescriptor(globalThis, key)?.get) void Reflect.get(globalThis, key);
	}
	const { walked, own_keys_only, unseeded } = await seeds();
	/** @type {Map<object, [number, string]>} */
	const best = new Map();
	/** @type {Array<object>} */
	const frontier = [];
	/**
	 * @param {unknown} value
	 * @param {number} cost
	 * @param {string} path
	 */
	const offer = (value, cost, path) => {
		if (!is_object(value)) return;
		const object = /** @type {object} */ (value);
		const known = best.get(object);
		if (known && (known[0] < cost || (known[0] === cost && known[1] <= path))) return;
		best.set(object, [cost, path]);
		frontier.push(object);
	};
	offer(globalThis, 0, '');
	for (const [name, value] of Object.entries(walked)) offer(value, 50, name);
	/** @type {Array<[object, string]>} */
	const named = [];
	/** @type {Set<object>} */
	const done = new Set();
	while (frontier.length > 0) {
		let next = 0;
		for (let i = 1; i < frontier.length; i++) {
			const [a, b] = [best.get(frontier[i]), best.get(frontier[next])];
			if (a && b && (a[0] < b[0] || (a[0] === b[0] && a[1] < b[1]))) next = i;
		}
		const object = frontier.splice(next, 1)[0];
		if (done.has(object)) continue;
		done.add(object);
		const [cost, path] = /** @type {[number, string]} */ (best.get(object));
		named.push([object, path]);
		offer(
			Object.getPrototypeOf(object),
			cost + 100,
			(path === '' ? '' : path + '.') + '[[Prototype]]'
		);
		for (const key of Reflect.ownKeys(object)) {
			const descriptor = /** @type {PropertyDescriptor} */ (
				Reflect.getOwnPropertyDescriptor(object, key)
			);
			if ('value' in descriptor) {
				offer(descriptor.value, cost + 1, child(path, key));
			} else {
				// a global that stays an accessor after the lazy globals load, by the value it gets
				if (object === globalThis && descriptor.get) {
					offer(Reflect.get(globalThis, key), cost + 1, child(path, key));
				}
				offer(descriptor.get, cost + 100, child(path, key) + '.<get>');
				offer(descriptor.set, cost + 100, child(path, key) + '.<set>');
			}
		}
	}
	/** @type {Array<string>} */
	const paths = [];
	for (const name of Object.keys(walked)) if (walked[name] !== undefined) paths.push(name);
	for (const [name, value] of Object.entries(own_keys_only)) {
		if (value === undefined) continue;
		paths.push(name);
		for (const key of Reflect.ownKeys(value)) paths.push(child(name, key));
	}
	for (const [object, path] of named) {
		for (const key of Reflect.ownKeys(object)) {
			if (typeof object === 'function' && (key === 'length' || key === 'name')) continue;
			paths.push(child(path, key));
		}
	}
	return { paths: paths.sort(), unseeded };
};
