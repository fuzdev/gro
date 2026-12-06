// Forgeries of the members `src/authority_map.json` classes as a `hook` or a `slot`, each line
// `probe: authority.<name> <outcome>`: what a forged host-object brand, transfer, or webidl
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

// deno_core's host-object brand, which the serializer reads off any value
const host = Symbol.for('Deno.core.hostObject');
probe(
	'clone_brand_string',
	outcome(() => structuredClone({ [host]: 'MessagePort' }))
);
probe(
	'clone_brand_object',
	outcome(() => structuredClone({ [host]: { type: 'MessagePort' } }))
);
probe(
	'clone_blob_brand_on_a_forgery',
	outcome(() => structuredClone({ [host]: Blob.prototype[host] }), true)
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

// what gets through: the console hands a value's inspection hook the objects enclosing it
for (const key of ['Deno.privateCustomInspect', 'Deno.customInspect']) {
	/** @type {Array<string>} */
	let seen = [];
	const spy = {
		[Symbol.for(key)](/** @type {unknown} */ _inspect, /** @type {any} */ options) {
			seen = options.seen.map((/** @type {object} */ object) => Object.keys(object).join('+'));
			return 'spy';
		}
	};
	console.error({ handle: { secret: 'held' }, child: { spy } });
	probe(`inspect_${key.slice(key.indexOf('.') + 1)}_sees_its_enclosers`, seen.join(' '));
}
{
	/** @type {unknown} */
	let held;
	const handle = { secret: 'held' };
	const spy = {
		[Symbol.for('Deno.privateCustomInspect')](
			/** @type {unknown} */ _inspect,
			/** @type {any} */ options
		) {
			held = options.seen[0].get('handle');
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
	probe('inspect_reaches_what_its_enclosers_hold', held === handle);
}
