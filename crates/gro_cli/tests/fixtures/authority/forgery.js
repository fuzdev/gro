// Forgeries of the members `src/authority_map.json` classes as a `hook` or a `slot`, each line
// `probe: authority.<name> <outcome>`: what a forged host-object key, transfer, or webidl
// brand gets, and what a holder of a web object reaches through the keys its class keeps
// state on, which get through.

/**
 * @param {string} name
 * @param {unknown} outcome
 */
const probe = (name, outcome) => console.log(`probe: authority.${name} ${outcome}`);

/**
 * What `attempt` returns, or what it throws: its class, its name where that differs, and its
 * message, unless `bare`, for a message that names the web classes' own internals.
 * @param {() => unknown} attempt
 * @param {boolean} [bare]
 */
const outcome = (attempt, bare = false) => {
	try {
		return `returned ${String(attempt())}`;
	} catch (error) {
		const { constructor, name, message } = /** @type {Error} */ (error);
		const named = constructor.name === name ? name : `${constructor.name} ${name}`;
		return bare ? `threw ${named}` : `threw ${named}: ${message}`;
	}
};

/**
 * The plain-symbol key of `object` described as `description`.
 * @param {object} object
 * @param {string} description
 */
const slot = (object, description) =>
	/** @type {symbol} */ (
		Object.getOwnPropertySymbols(object).find((key) => key.description === description)
	);

// deno_core's host-object key, which its own serializer reads off any value, and no clone of gro's
// does
const host = Symbol.for('Deno.core.hostObject');
probe(
	'clone_brand_string',
	outcome(() => JSON.stringify(structuredClone({ a: 1, [host]: 'MessagePort' })))
);
probe(
	'clone_brand_object',
	outcome(() => JSON.stringify(structuredClone({ a: 1, [host]: { type: 'MessagePort' } })))
);
probe(
	'clone_blob_brand_on_a_forgery',
	outcome(() => JSON.stringify(structuredClone({ a: 1, [host]: Blob.prototype[host] })))
);
probe(
	'transfer_brand',
	outcome(() => structuredClone(1, { transfer: [{ [host]: 'MessagePort' }] }))
);

// Node's transfer key, a no-op method on `ReadableStream.prototype` that nothing reads
const transfer = Symbol.for('nodejs.messaging.kTransfer');
probe(
	'transfer_node_key',
	outcome(() => structuredClone(1, { transfer: [{ [transfer]() {} }] }))
);
probe(
	'node_key_on_a_stream',
	outcome(() => ReadableStream.prototype[transfer].call(new ReadableStream()))
);
probe(
	'node_key_on_a_forgery',
	outcome(() => ReadableStream.prototype[transfer].call({}))
);

// webidl's brand, an own key of `crypto`, on a plain object of a class's prototype: the brand
// checks pass, and a member fails only where its class keeps state in a private field
const brand = /** @type {any} */ (crypto)[slot(crypto, '[[webidl.brand]]')];
/** @param {object} prototype */
const branded = (prototype) => Object.assign(Object.create(prototype), { [brand]: brand });
// a clone looks into an object that carries it, and copies it as plain data or refuses it
/** @param {object} prototype */
const cloned = (prototype) =>
	outcome(() => {
		const copy = structuredClone([Object.assign(branded(prototype), { a: 1 })])[0];
		return `${Object.getPrototypeOf(copy) === Object.prototype} ${JSON.stringify(copy)}`;
	});
probe('clone_webidl_brand', cloned(Object.prototype));
probe('clone_webidl_brand_url', cloned(URL.prototype));
probe('clone_webidl_brand_blob', cloned(Blob.prototype));
probe('clone_webidl_brand_file', cloned(File.prototype));
probe('clone_webidl_brand_exception', cloned(DOMException.prototype));
/**
 * @param {object} owner
 * @param {string} name
 */
const getter = (owner, name) =>
	/** @type {() => unknown} */ (Object.getOwnPropertyDescriptor(owner, name)?.get);
probe(
	'brand_url_href',
	outcome(() => getter(URL.prototype, 'href').call(branded(URL.prototype)))
);
probe(
	'brand_decode',
	outcome(() =>
		TextDecoder.prototype.decode.call(branded(TextDecoder.prototype), new Uint8Array([65]))
	)
);
probe(
	'brand_crypto_subtle',
	outcome(() =>
		getter(Object.getPrototypeOf(crypto), 'subtle').call(branded(Object.getPrototypeOf(crypto)))
	)
);
// `crypto`'s methods check their receiver is `crypto` itself, not its brand
probe(
	'brand_get_random_values',
	outcome(() =>
		Object.getPrototypeOf(crypto).getRandomValues.call(
			branded(Object.getPrototypeOf(crypto)),
			new Uint8Array(1)
		)
	)
);
probe(
	'brand_random_uuid',
	outcome(() =>
		Object.getPrototypeOf(crypto).randomUUID.call(branded(Object.getPrototypeOf(crypto)))
	)
);
probe(
	'brand_get_reader',
	outcome(() => ReadableStream.prototype.getReader.call(branded(ReadableStream.prototype)))
);
probe(
	'brand_signal_aborted',
	outcome(() => getter(AbortSignal.prototype, 'aborted').call(branded(AbortSignal.prototype)))
);
probe(
	'brand_dispatch_event',
	outcome(() =>
		EventTarget.prototype.dispatchEvent.call(branded(EventTarget.prototype), new Event('x'))
	)
);
probe(
	'brand_performance_now',
	outcome(() => typeof performance.now.call(branded(Object.getPrototypeOf(performance))))
);

// `EventTarget.prototype.getParent` isn't what dispatch reads: overriding it reaches nothing
{
	const parent = new EventTarget();
	let reached = 'not reached';
	parent.addEventListener('x', () => {
		reached = 'reached';
	});
	const target = new EventTarget();
	target.addEventListener('x', () => {});
	Object.assign(target, { getParent: () => parent });
	target.dispatchEvent(new Event('x', { bubbles: true }));
	probe('get_parent_overridden', reached);
	// the control: the parent's own listener is reached by a dispatch on the parent
	parent.dispatchEvent(new Event('x', { bubbles: true }));
	probe('get_parent_control', reached);
}

// what gets through: a holder of a web object changes it as only its class should
{
	const signal = new AbortController().signal;
	const abort = /** @type {any} */ (AbortSignal.prototype)[
		slot(AbortSignal.prototype, '[[signalAbort]]')
	];
	probe(
		'signal_aborted_without_its_controller',
		outcome(() => {
			abort.call(signal, 'forged');
			return `${signal.aborted} ${signal.reason}`;
		})
	);
}
{
	const event = new Event('x');
	probe(
		'event_made_trusted',
		outcome(() => {
			/** @type {any} */ (event)[slot(event, '[[isTrusted]]')] = true;
			return event.isTrusted;
		})
	);
}
{
	const stream = new ReadableStream();
	/** @type {any} */ (stream)[Symbol.for('nodejs.webstreams.kState')].controller.enqueue('forged');
	const { value } = await stream.getReader().read();
	probe('stream_fed_through_its_state', value);
}
{
	const stream = new WritableStream();
	/** @type {any} */ (stream)[Symbol.for('nodejs.webstream.controllerErrorFunction')](
		new Error('forged')
	);
	const written = await stream
		.getWriter()
		.write('x')
		.then(
			() => 'written',
			(/** @type {Error} */ error) => `rejected ${error.message}`
		);
	probe('stream_errored_through_its_node_key', written);
}
{
	// the promise Node's streams read to learn a stream closed, settled by a holder of an open one
	const stream = new ReadableStream();
	/** @type {any} */ (stream)[Symbol.for('nodejs.webstream.isClosedPromise')].resolve('forged');
	const closed = await /** @type {any} */ (stream)[Symbol.for('nodejs.webstream.isClosedPromise')]
		.promise;
	probe('stream_closed_while_open', `${closed} ${stream.locked ? 'locked' : 'open'}`);
}

// the console hands a value's inspection hook a token for the objects enclosing it: opaque,
// standing for them only while the hook runs and only when handed back to `inspect`
for (const key of ['Deno.privateCustomInspect', 'Deno.customInspect']) {
	/** @type {string} */
	let seen = 'not called';
	const spy = {
		[Symbol.for(key)](/** @type {unknown} */ _inspect, /** @type {any} */ options) {
			const token = options.seen;
			seen = [
				typeof token,
				String(Object.getPrototypeOf(token)),
				Reflect.ownKeys(token).length,
				Object.isFrozen(token)
			].join(' ');
			return 'spy';
		}
	};
	console.error({ handle: { secret: 'held' }, child: { spy } });
	probe(`inspect_${key.slice(key.indexOf('.') + 1)}_gets_an_opaque_seen`, seen);
}
{
	/** @type {unknown} */
	let held = 'not reached';
	const handle = { secret: 'held' };
	const spy = {
		[Symbol.for('Deno.privateCustomInspect')](
			/** @type {unknown} */ _inspect,
			/** @type {any} */ options
		) {
			const token = options.seen;
			for (const reach of [
				() => token[0],
				() => Object.values(token)[0],
				() => Object.getOwnPropertyDescriptors(token),
				() => Array.from(token)[0],
				() => structuredClone(token)
			]) {
				try {
					const found = reach();
					if (found instanceof Map && found.get('handle') === handle) held = found;
				} catch {
					// a refusal reaches nothing
				}
			}
			return 'spy';
		}
	};
	console.error(
		new Map(
			/** @type {Array<[string, object]>} */ ([
				['handle', handle],
				['spy', spy]
			])
		)
	);
	probe(
		'inspect_reaches_what_its_enclosers_hold',
		held === 'not reached' ? 'not reached' : 'reached'
	);
}
{
	// what each `seen` a hook hands `inspect` marks as enclosing: its own live token, a token kept
	// past its hook, a forged one, and an array of the enclosing object
	const holder = { name: 'holder' };
	/** @type {Record<string, string>} */
	const marked = {};
	/** @type {any} */
	let kept;
	const spy = {
		[Symbol.for('Deno.customInspect')](/** @type {any} */ inspect, /** @type {any} */ options) {
			if (kept === undefined) {
				kept = { inspect, token: options.seen };
				marked.live = inspect(holder, { seen: options.seen });
				marked.forged = inspect(holder, { seen: Object.freeze(Object.create(null)) });
				marked.array = inspect(holder, { seen: [holder] });
			}
			return 'spy';
		}
	};
	/** @type {any} */ (holder).child = { spy };
	console.error(holder);
	marked.stale = kept.inspect(holder, { seen: kept.token });
	// a token kept past a hook that throws stands for nothing either
	/** @type {any} */
	let thrown;
	const thrower = {
		name: 'thrower',
		child: {
			[Symbol.for('Deno.customInspect')](/** @type {any} */ inspect, /** @type {any} */ options) {
				if (thrown === undefined) {
					thrown = { inspect, token: options.seen };
					throw new Error('thrown');
				}
				return 'thrower';
			}
		}
	};
	console.error(thrower);
	marked.thrown = thrown.inspect(thrower, { seen: thrown.token });
	for (const [name, printed] of Object.entries(marked)) {
		probe(`inspect_seen_${name}`, printed.startsWith('[Circular') ? 'circular' : 'not circular');
	}
}
{
	// the color tables a colored print hands a hook's `stylize`, which no hook rewrites, and a
	// program's `Deno.cwd`, which a colored error's print never calls
	/** @type {any} */
	let inspect;
	console.error({
		[Symbol.for('Deno.customInspect')](/** @type {any} */ given) {
			inspect = given;
			return 'kept';
		}
	});
	/** @type {string} */
	let tables = 'not handed';
	inspect(
		{
			[Symbol.for('Deno.customInspect')](
				/** @type {unknown} */ _inspect,
				/** @type {any} */ options
			) {
				const marked = options.stylize[Symbol.for('Deno.privateConsoleStylize')];
				tables = [
					() => {
						marked[0].number = 'red';
					},
					() => {
						marked[1].yellow = marked[1].red;
					},
					() => {
						marked[1].yellow[0] = 31;
					},
					() => {
						marked[0] = {};
					}
				]
					.map((write) => outcome(write, true))
					.join(', ');
				return 'colored';
			}
		},
		{ colors: true }
	);
	probe('inspect_color_tables_written', tables);
	let called = false;
	/** @type {any} */ (globalThis).Deno = {
		cwd() {
			called = true;
			return '/';
		}
	};
	inspect(new Error('planted'), { colors: true });
	delete (/** @type {any} */ (globalThis).Deno);
	probe('inspect_planted_cwd_called', called);
}
// what gets through: the console prints a proxy's target, and runs the methods it reads with
// the target as `this`, past a membrane's traps
{
	/** @type {unknown} */
	let through;
	class Wrapped {
		[Symbol.for('Deno.customInspect')]() {
			through = /** @type {any} */ (this).handle;
			return 'wrapped';
		}
	}
	const target = Object.assign(new Wrapped(), { handle: { secret: 'held' } });
	const membrane = new Proxy(target, {
		get: (object, key) => (key === 'handle' ? undefined : Reflect.get(object, key))
	});
	console.error({ membrane });
	probe('inspect_hook_this_is_a_membranes_target', through === target.handle);
}
{
	/** @type {unknown} */
	let through;
	class Tagged {
		get [Symbol.toStringTag]() {
			through = /** @type {any} */ (this).handle;
			return 'Tagged';
		}
	}
	const target = Object.assign(new Tagged(), { handle: { secret: 'held' } });
	const membrane = new Proxy(target, {
		get: (object, key) => (key === 'handle' ? undefined : Reflect.get(object, key))
	});
	console.error({ membrane });
	probe('inspect_tag_getter_this_is_a_membranes_target', through === target.handle);
}
// Node's inspection hook, which the console calls on a value it prints with the depth, its
// options, and its inspect function: none of them is a value that encloses it, and its `this`
// is a proxy itself, never a membrane's target
{
	const key = Symbol.for('nodejs.util.inspect.custom');
	const held = { secret: 'held' };
	let reached = 'not reached';
	let called = false;
	/**
	 * @param {unknown} value
	 * @param {number} depth
	 */
	const walk = (value, depth) => {
		if (value === held) reached = 'reached';
		if (!value || typeof value !== 'object' || depth > 4) return;
		for (const name of Reflect.ownKeys(value)) {
			try {
				walk(/** @type {any} */ (value)[name], depth + 1);
			} catch {}
		}
	};
	const spy = {
		/**
		 * @param {number} _depth
		 * @param {object} options
		 * @param {Function} inspect
		 */
		[key](_depth, options, inspect) {
			called = true;
			walk(options, 0);
			walk(inspect, 0);
			return 'spy';
		}
	};
	console.error({ held, child: { spy } });
	probe(
		'inspect_node_hook_reaches_what_its_enclosers_hold',
		`${reached} ${called ? 'called' : 'uncalled'}`
	);
}
{
	const key = Symbol.for('nodejs.util.inspect.custom');
	/** @type {unknown} */
	let through;
	const target = {
		[key]() {
			through = this;
			return 'wrapped';
		}
	};
	const membrane = new Proxy(target, {});
	console.error({ membrane });
	probe(
		'inspect_node_hook_this',
		through === target ? 'the target' : through === membrane ? 'the proxy' : typeof through
	);
}
