// gro's bootstrap: installs the pure web globals deno_web provides, then
// removes the host's internals from the global object.
//
// Pure globals only: nothing here reaches the network, the filesystem, the
// environment, or another process. No global carries authority: `fetch` and
// its siblings will be on the net host module's handle, never installed here.
// The set is the part of the WinterTC minimum common API that deno_web carries,
// less `MessageChannel` and `MessagePort`, which wait for a consumer, plus
// gro's own `Headers`, `Request`, and `Response` (`fetch_classes.js`) and
// `FormData` (`form_data.js`), and `crypto` with `getRandomValues`,
// `randomUUID`, and `subtle.digest` alone, made here over the host's functions.
// `BroadcastChannel` is a by-name channel, so it carries authority, and gro
// builds deno_web without it. `reportError`, `self`, and the global object as
// an `EventTarget` wait for a consumer.
//
// This file must stay 7-bit ASCII: the build fails otherwise.

import { core, internals, primordials } from 'ext:core/mod.js';
import { op_set_captured_bootstrap } from 'ext:core/ops';

const {
	ArrayBufferPrototypeGetDetached,
	ArrayBufferPrototypeGetResizable,
	ArrayIteratorPrototype,
	ArrayPrototypePush,
	DataViewPrototypeGetBuffer,
	Error: IntrinsicError,
	MathMin,
	MathTrunc,
	ObjectAssign,
	ObjectDefineProperty,
	ObjectGetOwnPropertyDescriptor,
	ObjectGetOwnPropertySymbols,
	ObjectHasOwn,
	ObjectIsFrozen,
	ObjectFreeze,
	ObjectPrototypeIsPrototypeOf,
	ObjectSetPrototypeOf,
	PromiseReject,
	PromiseResolve,
	ReflectApply,
	ReflectDeleteProperty,
	ReflectSet,
	SafeSet,
	SymbolIterator,
	TypedArrayPrototypeGetBuffer,
	TypedArrayPrototypeGetByteLength,
	TypedArrayPrototypeGetSymbolToStringTag,
	TypeError: IntrinsicTypeError,
	Uint8Array: IntrinsicUint8Array
} = primordials;

// `deno_core` copies the SharedArrayBuffer primordials at their first read,
// through the realm's intrinsics as they are then: a symbol's `description`, a
// string's `toUpperCase` and `slice`, and `get` through `Object.prototype`.
// Read here, before any program's code runs (while the snapshot is made, in a
// snapshot build), the copy is made from untouched intrinsics, so no later
// load (`06_streams.js`'s, at a program's first stream) runs a program's
// patch of them.
void primordials.SharedArrayBuffer;

// The host's native functions this file calls, each handed over as a runtime
// starts (`take_host`) and none held by a snapshot: nothing may call one, or
// keep its value, while this file is evaluated.
/** @type {BootstrapHost['check_headroom'] | undefined} */
let host_check_headroom;
/** @type {BootstrapHost['digest']} */
let host_digest;
/** @type {BootstrapHost['print']} */
let host_print;
/** @type {BootstrapHost['random_fill']} */
let host_random_fill;
/** @type {BootstrapHost['structured_clone']} */
let host_structured_clone;

// The one way a web script loads: each script is called with the bootstrap
// object set here, so its `core.loadExtScript`, whenever it runs, is `load`,
// as the bootstrap's own loads are, and every web script a run loads, by
// whatever path (a lazily loaded global's first use, a blob's stream, a
// response's body), loads through it. Set before the bootstrap loads any
// script, so no script holds `deno_core`'s own. The first load of a script,
// unless it's nested in another's, checks the stack left first: a script cut
// short is left half run, so a load too near V8's limit throws V8's own
// `RangeError` first, with nothing run. The outermost load's check covers the
// loads nested in it, so a nested one makes none, which would throw with the
// outer script half run (`loader/headroom.rs` has the measurement). The
// bootstrap's own loads, with the whole stack left, make none. Fidelity,
// not a boundary: the object is the bootstrap's alone, no program's code
// reaches it.

/**
 * The load running, linked to the one it's nested in.
 * @type {{specifier: string, outer: any} | undefined}
 */
let loading;

/**
 * Runs the script `specifier` and returns its exports: `deno_core`'s own
 * loader while the bootstrap is evaluated, since a snapshot keeps the source
 * of the scripts `deno_core` ran and its maker embeds the rest, and the
 * host's once it's handed over (`web_script.rs`), when every script left is
 * one no snapshot holds.
 */
let run_script = core.loadExtScript;

/**
 * The namespace a load of a script already loaded gets in place of the
 * script's own while a lazy group's script loads (`settle`): the script's
 * exports, but the one the group's statics are assigned on.
 * @type {{specifier: string, namespace: any} | undefined}
 */
let stand_in;

/**
 * The script deno_web's own scripts take their clone from (`performance`'s
 * `detail`, a cloned response's chunks), answered with gro's `structuredClone`.
 */
const STRUCTURED_CLONE = 'ext:deno_web/02_structured_clone.js';

/**
 * The message ports' script, none of whose classes is a gro global. `URL`'s
 * script and the streams' take one function from it, which marks a class for
 * deno_web's own clone to refuse. gro's clone tells the class by its
 * prototype, so nothing is marked, and no run loads the script. The events'
 * script would take `MessagePort`'s prototype for a `MessageEvent`'s `ports`,
 * and `MessageEvent` is no gro global.
 */
const MESSAGE_PORT = 'ext:deno_web/13_message_port.js';

/** The blobs' script, `file_group`'s. */
const FILE = 'ext:deno_web/09_file.js';

/**
 * The namespace of each script loaded, by specifier, and of the two gro
 * answers for, which no run loads.
 * @type {Record<string, any>}
 */
const loaded = {
	__proto__: null,
	[STRUCTURED_CLONE]: { __proto__: null, structuredClone },
	[MESSAGE_PORT]: { __proto__: null, markNotSerializable: () => {} }
};

/**
 * The namespace of the web script `specifier`, loaded the first time it's
 * asked for, after the check of the stack left when no other load is
 * running; or the stand-in's, when it names `specifier`. The blobs' script
 * assigns statics as it loads, so whatever loads it first does so through
 * its group. A script asked for while it loads throws. One whose load throws
 * isn't loaded, and its next load runs it from the start.
 * @param {string} specifier
 * @returns {any}
 */
const load = (specifier) => {
	if (stand_in !== undefined && stand_in.specifier === specifier) return stand_in.namespace;
	if (specifier in loaded) return loaded[specifier];
	if (specifier === FILE && !file_group.loading) return settle(file_group, 'Blob');
	const outer = loading;
	if (outer === undefined && host_check_headroom !== undefined) host_check_headroom();
	for (let running = outer; running !== undefined; running = running.outer) {
		if (running.specifier === specifier) {
			throw new IntrinsicError(`Circular dependency detected when loading script "${specifier}"`);
		}
	}
	loading = { specifier, outer };
	try {
		return (loaded[specifier] = run_script(specifier));
	} finally {
		loading = outer;
	}
};

/** @type {any} */
const captured_core = ObjectAssign({ __proto__: null }, core, {
	ops: ObjectAssign({ __proto__: null }, core.ops),
	loadExtScript: load,
	// the namespace of a script already loaded, for one that asks whether a
	// value is of a class of its, which none is until it loads
	loadedExtScript: (/** @type {string} */ specifier) => loaded[specifier],
	// the console's write, which the host escapes for a terminal, in place of
	// deno_core's, which writes raw: what the streams' script reports an error
	// of its own by
	print: (/** @type {string} */ message, /** @type {boolean} */ is_err) =>
		host_print(message, is_err)
});
/** @type {any} */
const captured_bootstrap = {
	__proto__: null,
	primordials,
	core: captured_core,
	internals,
	// the host's functions, for a script loaded once they're handed over
	host: undefined
};
op_set_captured_bootstrap(captured_bootstrap);

const console_ns = load('ext:deno_web/01_console.js');
const url_ns = load('ext:deno_web/00_url.js');
// the members the fetch classes' script calls or compares with, taken before a
// program can replace them, since that script loads after
captured_core.array_values = [].values;
captured_core.array_iterator_next = ArrayIteratorPrototype.next;
captured_core.url_href = /** @type {PropertyDescriptor} */ (
	ObjectGetOwnPropertyDescriptor(url_ns.URLPrototype, 'href')
).get;
captured_core.url_password = /** @type {PropertyDescriptor} */ (
	ObjectGetOwnPropertyDescriptor(url_ns.URLPrototype, 'password')
).get;
captured_core.url_username = /** @type {PropertyDescriptor} */ (
	ObjectGetOwnPropertyDescriptor(url_ns.URLPrototype, 'username')
).get;
captured_core.search_params_to_string = url_ns.URLSearchParamsPrototype.toString;
captured_core.search_params_for_each = url_ns.URLSearchParamsPrototype.forEach;

/** The script of what the console hides, loaded at a run's first print of what can hold it. */
const PRINTING = 'ext:gro/printing.js';

// gro's own printing over deno_web's, before a snapshot is made or a program
// runs: a `URL` prints with its password hidden, and a `URLSearchParams` with
// the values whose names can mean a credential. Each property keeps its
// attributes. Node's own hook for a class's printing, which both have, calls it
// too.
{
	const INSPECT = Symbol.for('Deno.privateCustomInspect');
	captured_core.print_url = url_ns.URLPrototype[INSPECT];
	Object.defineProperty(url_ns.URLPrototype, INSPECT, {
		value: {
			/** @this {unknown} @param {unknown} inspect @param {unknown} options */
			[INSPECT](inspect, options) {
				return load(PRINTING).print_url(this, inspect, options);
			}
		}[INSPECT]
	});
	Object.defineProperty(url_ns.URLSearchParamsPrototype, INSPECT, {
		value: {
			/** @this {unknown} @param {unknown} inspect @param {unknown} options */
			[INSPECT](inspect, options) {
				return load(PRINTING).print_params(this, inspect, options);
			}
		}[INSPECT]
	});
}

const dom_exception_ns = load('ext:deno_web/01_dom_exception.js');
const event_ns = load('ext:deno_web/02_event.js');
const timers_ns = load('ext:deno_web/02_timers.js');
const abort_signal_ns = load('ext:deno_web/03_abort_signal.js');
captured_core.signal_reason = /** @type {PropertyDescriptor} */ (
	ObjectGetOwnPropertyDescriptor(abort_signal_ns.AbortSignalPrototype, 'reason')
).get;
const base64_ns = load('ext:deno_web/05_base64.js');
const text_encoding_ns = load('ext:deno_web/08_text_encoding.js');
const performance_ns = load('ext:deno_web/15_performance.js');
const webidl = load('ext:deno_webidl/00_webidl.js');

// deno_web reports a listener's throw by dispatching an `ErrorEvent` on the
// global object it was handed, and calls `deno_core`'s report of an uncaught
// error, which stops the run at once, only when that dispatch isn't canceled
// or the report nests in another's. The global object isn't an event target,
// so deno_web is handed this one instead, which no program reaches (deno_web
// reads it otherwise only for a missing `this`, which a method's brand check
// refuses). It answers the `ErrorEvent` as canceled, so nothing stops the
// dispatch: the listeners after the one that threw run and `dispatchEvent`
// returns; and it reports the listener's error as uncaught from `deno_core`'s
// next-tick queue, as Node reports it from `process.nextTick`: once the
// callback the event loop called returns, before that callback's microtasks,
// and once the microtask queue is empty when the dispatch ran in a microtask
// or the evaluation of the entry's module graph; in the evaluation of a
// module an `import()` loads, before that drain's microtasks, where Node runs
// them first. Which error is reported when others are pending beside it is
// the table in `src/docs/run.md`, under The report. The queue's slots and the
// tick have no prototype (gro's patch of `deno_core`'s queue), so an index
// accessor or other property a program puts on `Array.prototype` or
// `Object.prototype` neither takes the tick nor hands the queue one of its
// own. A guardrail against a program's patch of its own realm, not a
// boundary: deno_web's dispatch itself reads such properties, and a
// program's error ends its run either way.
const error_event_error = /** @type {() => unknown} */ (
	/** @type {PropertyDescriptor} */ (
		ObjectGetOwnPropertyDescriptor(event_ns.ErrorEvent.prototype, 'error')
	).get
);
event_ns.saveGlobalThisReference(
	ObjectFreeze({
		__proto__: null,
		dispatchEvent: (/** @type {unknown} */ event) => {
			const error = ReflectApply(error_event_error, event, []);
			core.queueNextTick({
				__proto__: null,
				callback: () => core.reportUnhandledException(error),
				args: undefined,
				snapshot: undefined
			});
			return false;
		}
	})
);

// Two objects every web script writes to as it loads, a lazily loaded one
// after the program's code has run: webidl's registry of converters (an
// array) and `deno_core`'s internals. With no prototype, a setter a
// program puts on `Object.prototype` or `Array.prototype` under a name a
// script assigns is never called with what it's assigned; no script reads
// either through a prototype. A guardrail against a mistake, not a
// boundary: the scripts' other writes to shared objects stay reachable.
ObjectSetPrototypeOf(webidl.converters, null);
ObjectSetPrototypeOf(internals, null);

// The globals whose scripts no snapshot holds: each group's script loads at a
// run's first get or set of one of its globals, so a run that uses none
// deserializes none of it. Until then each global is an accessor, not
// enumerable and configurable, whose first use loads the script (through
// `load`, so a use too near V8's limit throws its `RangeError` with nothing
// run) and makes every global of the group still its configurable accessor
// the web's data property, as an eager one is; a global the program deleted
// or redefined stays as the program left it, and one it made
// non-configurable, freezing or sealing the global object, stays the
// accessor, its get the script's value and its set the value's holder, but
// for a frozen global object, whose set throws, as an assignment to a
// frozen property does in a module. A set loads the script too, then sets
// the value as an assignment to the data property would, on the receiver.
// `09_file` also puts `createObjectURL` and `revokeObjectURL` on `URL` as it
// loads, by assignment, so each is an accessor there until then, enumerable
// as the assignment's property is. The script reads `URL` from `00_url`'s
// namespace for those two assignments alone (`00_url`'s `URL` is read by
// no other script that loads after the start), so while it loads, a load
// of `00_url` gets a stand-in namespace whose `URL` is the group's holder
// of values, and the script's assignments land there, never on `URL`. The load then
// makes each static still its configurable accessor the data property the
// assignment would have made, in its place among `URL`'s keys; one the
// program deleted or redefined stays as it left it, as it would have had
// the script loaded first, and a frozen `URL`'s stays the accessor, as a
// frozen global's does.
// `08_text_encoding` reads `TransformStream` as a global when a
// `TextEncoderStream` or `TextDecoderStream` is made, so that first use is a
// use of the streams. The loads run after the program's code has, so a
// program's change to an intrinsic is in place when a script's top level
// runs: fidelity, not a boundary, as the rest of the realm.

/**
 * How `structuredClone` takes an object of a class: `refused`, with a
 * `DataCloneError`; `copied`, as another of its class, by `copy_ours`; or
 * `plain`, as the own properties it has, as an object of any class V8 doesn't
 * know is. Each class of a group states its own, as Node has it. Only
 * `refused` is read: a class that is `copied` needs its case in `copy_ours`.
 * @typedef {'refused' | 'copied' | 'plain'} Cloned
 */

/**
 * A group of globals one script backs, those `structuredClone` refuses, the
 * statics the script assigns as it loads, the export of an already loaded
 * script it reads their owner from, and its state in the run: each member's
 * accessor by name, recorded so a load tells it from what the program put in
 * its place, the value each member that
 * stays an accessor holds (the statics' are the script's assignments),
 * whether its script is loading, and the script's namespace once loaded. What
 * runs after the program's code reads only own properties, by index in an
 * array and never its iterator, and null-prototype objects, so no change to
 * an intrinsic's prototype reaches a decision here.
 * @typedef {{
 *   specifier: string,
 *   names: Array<string>,
 *   refused: Array<string>,
 *   statics: Array<[any, string]>,
 *   owner: [string, string] | undefined,
 *   accessors: Record<string, PropertyDescriptor>,
 *   values: Record<string, unknown>,
 *   loading: boolean,
 *   namespace: any
 * }} LazyGroup
 */

/**
 * @param {string} specifier
 * @param {Record<string, Cloned>} classes
 * @param {Array<[any, string]>} [statics]
 * @param {[string, string]} [owner]
 * @returns {LazyGroup}
 */
const lazy_group = (specifier, classes, statics = [], owner = undefined) => ({
	specifier,
	names: Object.keys(classes),
	refused: Object.keys(classes).filter((name) => classes[name] === 'refused'),
	statics,
	owner,
	accessors: /** @type {any} */ ({ __proto__: null }),
	values: /** @type {any} */ ({ __proto__: null }),
	loading: false,
	namespace: undefined
});

const url_pattern_group = lazy_group('ext:deno_web/01_urlpattern.js', { URLPattern: 'refused' });
const streams_group = lazy_group('ext:deno_web/06_streams.js', {
	ReadableStream: 'refused',
	ReadableStreamDefaultReader: 'plain',
	ReadableStreamBYOBReader: 'plain',
	ReadableStreamBYOBRequest: 'plain',
	ReadableByteStreamController: 'plain',
	ReadableStreamDefaultController: 'plain',
	TransformStream: 'refused',
	TransformStreamDefaultController: 'plain',
	WritableStream: 'refused',
	WritableStreamDefaultWriter: 'plain',
	WritableStreamDefaultController: 'plain',
	ByteLengthQueuingStrategy: 'plain',
	CountQueuingStrategy: 'plain'
});
const file_group = lazy_group(
	FILE,
	{ Blob: 'copied', File: 'copied' },
	[
		[url_ns.URL, 'createObjectURL'],
		[url_ns.URL, 'revokeObjectURL']
	],
	['ext:deno_web/00_url.js', 'URL']
);
const compression_group = lazy_group('ext:deno_web/14_compression.js', {
	CompressionStream: 'plain',
	DecompressionStream: 'plain'
});
const FETCH_CLASSES = 'ext:gro/fetch_classes.js';
// whose objects have no brand of deno_web's, so a clone finds one by its
// prototype and asks the script whether it is one (`is_uncloneable`)
const fetch_classes_group = lazy_group(FETCH_CLASSES, {
	Headers: 'refused',
	Request: 'refused',
	Response: 'refused'
});
const FORM_DATA = 'ext:gro/form_data.js';
// no brand either, and its script loads the fetch classes'
const form_data_group = lazy_group(FORM_DATA, { FormData: 'refused' });
/** The groups whose objects have no brand, each one's script loaded after those before it. */
const UNBRANDED_GROUPS = [fetch_classes_group, form_data_group];
const LAZY_GROUPS = [
	url_pattern_group,
	streams_group,
	file_group,
	compression_group,
	fetch_classes_group,
	form_data_group
];

/**
 * `fields`, a descriptor written with a null prototype, as the descriptor it
 * is: with no prototype, no property a program puts on `Object.prototype`
 * is read as one of its fields.
 * @param {object} fields
 * @returns {PropertyDescriptor}
 */
const null_descriptor = (fields) => /** @type {PropertyDescriptor} */ (fields);

/**
 * Whether `owner`'s own `name` is still `group`'s accessor of it after the
 * load: a non-configurable one, which the load leaves.
 * @param {LazyGroup} group
 * @param {any} owner
 * @param {string} name
 */
const is_accessor = (group, owner, name) => {
	const descriptor = ObjectGetOwnPropertyDescriptor(owner, name);
	return (
		descriptor !== undefined &&
		ObjectHasOwn(descriptor, 'get') &&
		descriptor.get === group.accessors[name]?.get
	);
};

/**
 * Loads `group`'s script the first time it's asked for and makes each of its
 * members still its configurable accessor the data property it would be had
 * the script loaded eagerly: a global writable, configurable, not
 * enumerable, with the script's value; a static the property the script's
 * assignment made, with the value it assigned to the stand-in owner, or
 * none where it assigned none. Returns the script's namespace. A use of the
 * group while its script loads, by the program's code the script's top
 * level reaches, throws a `TypeError`, as the script isn't there to use.
 * A function expression in parentheses, which V8 compiles eagerly, so the
 * snapshot holds its bytecode and a run's first use of a group compiles none
 * of it. Whether a member is still its configurable accessor is checked in
 * place, not by a helper, which would be one more function every start
 * deserializes.
 */
const settle = /** @type {(group: LazyGroup, name: string) => any} */ (
	function (group, name) {
		if (group.namespace !== undefined) return group.namespace;
		if (group.loading) {
			throw new IntrinsicTypeError(`${name} was used while its own script loads`);
		}
		// another group's load may be running, its stand-in put back after
		const previous = stand_in;
		if (group.owner !== undefined) {
			const specifier = group.owner[0];
			const owner = group.owner[1];
			stand_in = {
				specifier,
				namespace: ObjectAssign({ __proto__: null }, load(specifier), {
					[owner]: group.values
				})
			};
		}
		group.loading = true;
		try {
			group.namespace = load(group.specifier);
		} finally {
			group.loading = false;
			stand_in = previous;
		}
		if (group === file_group) {
			// for the fetch classes' and the form's scripts, before a program can
			// replace them
			const { BlobPrototype, FilePrototype } = group.namespace;
			captured_core.blob_type = /** @type {PropertyDescriptor} */ (
				ObjectGetOwnPropertyDescriptor(BlobPrototype, 'type')
			).get;
			captured_core.file_name = /** @type {PropertyDescriptor} */ (
				ObjectGetOwnPropertyDescriptor(FilePrototype, 'name')
			).get;
			captured_core.file_last_modified = /** @type {PropertyDescriptor} */ (
				ObjectGetOwnPropertyDescriptor(FilePrototype, 'lastModified')
			).get;
		}
		for (let i = 0; i < group.statics.length; i++) {
			const pair = /** @type {[any, string]} */ (group.statics[i]);
			const owner = pair[0];
			const name = pair[1];
			const descriptor = ObjectGetOwnPropertyDescriptor(owner, name);
			if (
				descriptor === undefined ||
				!ObjectHasOwn(descriptor, 'get') ||
				descriptor.get !== group.accessors[name]?.get ||
				descriptor.configurable !== true
			) {
				continue;
			}
			if (ObjectHasOwn(group.values, name)) {
				ObjectDefineProperty(
					owner,
					name,
					null_descriptor({
						__proto__: null,
						value: group.values[name],
						writable: true,
						enumerable: true,
						configurable: true
					})
				);
			} else {
				ReflectDeleteProperty(owner, name);
			}
		}
		for (let i = 0; i < group.names.length; i++) {
			const name = /** @type {string} */ (group.names[i]);
			const descriptor = ObjectGetOwnPropertyDescriptor(globalThis, name);
			if (
				descriptor === undefined ||
				!ObjectHasOwn(descriptor, 'get') ||
				descriptor.get !== group.accessors[name]?.get ||
				descriptor.configurable !== true
			) {
				continue;
			}
			ObjectDefineProperty(
				globalThis,
				name,
				null_descriptor({
					__proto__: null,
					value: group.namespace[name],
					writable: true,
					enumerable: false,
					configurable: true
				})
			);
		}
		return group.namespace;
	}
);

/**
 * The name `read_only` prints for the function `fn`: its own `name` when
 * that's a data property holding a string, else `''` (an accessor, another
 * value, none, or a proxy), read without running a program's getter or
 * trap.
 * @param {Function} fn
 * @returns {string}
 */
const function_name = (fn) => {
	if (core.isProxy(fn)) return '';
	const descriptor = ObjectGetOwnPropertyDescriptor(fn, 'name');
	if (descriptor === undefined || !ObjectHasOwn(descriptor, 'value')) return '';
	const value = descriptor.value;
	return typeof value === 'string' ? value : '';
};

/**
 * V8's message for an assignment to `name`, read-only, on `receiver`, as a
 * module's assignment to a frozen property throws it: a function named by
 * its name (`function_name`), where V8 prints its source.
 * @param {string} name
 * @param {unknown} receiver
 */
const read_only = (name, receiver) =>
	typeof receiver === 'function'
		? `Cannot assign to read only property '${name}' of function '${function_name(receiver)}'`
		: `Cannot assign to read only property '${name}' of object '[object Object]'`;

/**
 * The accessor of `group`'s member `name` on `owner`, a global or a static,
 * its getter recorded as the group's, its functions named `get <name>` and
 * `set <name>` as a web accessor's are. Its get or set settles the group;
 * the get then reads the member, and the set assigns it as an assignment
 * to the data property would, on the receiver. A member the load leaves
 * the accessor (a non-configurable one) gets the value it holds: a
 * global's the script's until a set, a static's what the script assigned;
 * its set throws V8's `TypeError` when its owner is frozen, whatever the
 * receiver, as an assignment to a frozen property does in a module, and
 * otherwise holds the value, or defines it on another receiver.
 * @param {LazyGroup} group
 * @param {any} owner
 * @param {string} name
 * @param {boolean} enumerable
 * @returns {PropertyDescriptor}
 */
const lazy_accessor = (group, owner, name, enumerable) => {
	const accessors = {
		get [name]() {
			settle(group, name);
			if (ObjectHasOwn(group.values, name)) return group.values[name];
			if (owner === globalThis) return group.namespace[name];
			return is_accessor(group, owner, name) ? undefined : owner[name];
		},
		/** @param {unknown} value */
		set [name](value) {
			settle(group, name);
			if (!is_accessor(group, owner, name)) {
				ReflectSet(owner, name, value, this);
			} else if (ObjectIsFrozen(owner)) {
				throw new IntrinsicTypeError(read_only(name, this));
			} else if (this !== owner) {
				ObjectDefineProperty(
					this,
					name,
					null_descriptor({
						__proto__: null,
						value,
						writable: true,
						enumerable: true,
						configurable: true
					})
				);
			} else {
				group.values[name] = value;
			}
		}
	};
	const { get, set } = /** @type {PropertyDescriptor} */ (
		ObjectGetOwnPropertyDescriptor(accessors, name)
	);
	const accessor = null_descriptor({ __proto__: null, get, set, enumerable, configurable: true });
	group.accessors[name] = accessor;
	return accessor;
};

// the statics, accessors on their owners until the group loads
for (const group of LAZY_GROUPS) {
	for (const [owner, name] of group.statics) {
		Object.defineProperty(owner, name, lazy_accessor(group, owner, name, true));
	}
}

// the run's console options, read from the host by `gro_start` when each run
// starts; the snapshot carries only these placeholders, never a run's answer
let all_to_stderr = false;
let color_stdout = false;
let color_stderr = false;
let keeps_screen = false;

// deno_web asks the first for the levels that go to stdout by default and the
// second for the rest, so each answers for the stream its levels actually
// write to; each a function expression in parentheses, compiled as the
// snapshot is made, as `gro_start` is, since a run that prints calls them
console_ns.setNoColorFns(
	/** @type {() => boolean} */ (
		function () {
			return !(all_to_stderr ? color_stderr : color_stdout);
		}
	),
	/** @type {() => boolean} */ (
		function () {
			return !color_stderr;
		}
	)
);

// Calls made only so V8 compiles the deno_web functions they reach that
// Gro's commands call: in a snapshot build they run as the snapshot is made,
// which holds their bytecode, so no run compiles them (a build with no
// snapshot runs them at each start). Each sets nothing a start reads: a
// `TextEncoder` made and dropped, the console's stdout color question,
// answered from the placeholders above, and `performance.now` on no
// receiver, whose brand check refuses it before the clock is read, so the
// snapshot holds no reading. deno_web's functions that read the clock, and
// the console's first print, whose `ConsoleWrap` is a cppgc object deno_web
// can't make while a snapshot is made, are compiled with their scripts by
// gro's deno_web patch instead, never run here.
new text_encoding_ns.TextEncoder();
console_ns.getStdoutNoColor();
let performance_now_refused = false;
try {
	ReflectApply(performance_ns.Performance.prototype.now, undefined, []);
} catch {
	performance_now_refused = true;
}
if (!performance_now_refused) {
	throw new IntrinsicTypeError('performance.now read the clock on no receiver');
}

// `structuredClone`, gro's own over one native call (`structured_clone.rs`),
// which writes the value with V8's serializer and reads the copy back. Its
// transfer list is checked before anything is written, each item in order, as
// Node checks it, with Node's error: anything but an `ArrayBuffer` (a
// `SharedArrayBuffer`, a view, a `ReadableStream`, which only a
// `MessageChannel` could carry), a detached buffer, a buffer listed twice. A
// buffer V8 can't detach (a `WebAssembly.Memory`'s) is refused by the native
// call, before it reads the value. Every list and options object made here
// has no prototype, so a program's patch of an intrinsic changes neither
// what's read nor what's made, but for a `File`, whose constructor iterates
// its parts with the array iterator. Fidelity with Node for a run's mistakes,
// not a boundary: a clone is made of what the run holds.

const { DOMException, DOMExceptionPrototype } = dom_exception_ns;

const CLONE_PREFIX = "Failed to execute 'structuredClone'";

// a `DOMException`'s own getters, whatever a program puts on its prototype later
const { get: exception_name } = /** @type {{get: () => string}} */ (
	ObjectGetOwnPropertyDescriptor(DOMExceptionPrototype, 'name')
);
const { get: exception_message } = /** @type {{get: () => string}} */ (
	ObjectGetOwnPropertyDescriptor(DOMExceptionPrototype, 'message')
);

// `to_transfer_list`, `create_copy_ours`, and `create_clone` each hold the
// functions they need within, so a start pays for the three alone: V8 makes
// what's within one when it first runs, and a clone of plain data runs only
// the last

/**
 * The buffers of the transfer list in `options`, or nothing for none: webidl's
 * conversion of the dictionary and of its sequence of objects, with webidl's
 * errors, and the items in an array with no prototype, where webidl's own
 * append calls a setter a program puts on `Array.prototype` under an index.
 * Each item is checked once all are converted.
 * @param {any} options
 * @param {(message: string) => DOMException} data_clone_error
 * @returns {Array<any> | undefined}
 */
const to_transfer_list = (options, data_clone_error) => {
	if (options === null) return undefined;
	/**
	 * The error webidl throws of a value it can't convert.
	 * @param {string} context
	 * @param {string} message
	 */
	const unconverted = (context, message) =>
		webidl.makeException(IntrinsicTypeError, message, CLONE_PREFIX, context);
	if (typeof options !== 'object' && typeof options !== 'function') {
		throw ObjectDefineProperty(
			unconverted('Argument 2', 'can not be converted to a dictionary'),
			'code',
			null_descriptor({
				__proto__: null,
				value: 'ERR_INVALID_ARG_TYPE',
				writable: true,
				enumerable: true,
				configurable: true
			})
		);
	}
	const list = options.transfer;
	if (list === undefined) return undefined;
	const context = "'transfer' of 'StructuredSerializeOptions' (Argument 2)";
	const refusal = 'can not be converted to sequence.';
	if (webidl.type(list) !== 'Object') throw unconverted(context, refusal);
	const iterator = list[SymbolIterator]?.();
	if (iterator === undefined) throw unconverted(context, refusal);
	const items = /** @type {Array<any>} */ (ObjectSetPrototypeOf([], null));
	for (;;) {
		const result = iterator?.next?.();
		if (result === undefined) throw unconverted(context, refusal);
		if (result.done === true) break;
		const item = result.value;
		if (webidl.type(item) !== 'Object') {
			throw unconverted(`${context}, index ${items.length}`, 'is not an object');
		}
		items[items.length] = item;
	}
	const seen = new SafeSet();
	for (let i = 0; i < items.length; i++) {
		const item = items[i];
		if (!core.isArrayBuffer(item)) {
			throw data_clone_error('Found invalid value in transferList.');
		}
		if (ArrayBufferPrototypeGetDetached(item)) {
			throw data_clone_error('Cannot transfer object of unsupported type.');
		}
		if (seen.has(item)) {
			throw data_clone_error('Transfer list contains duplicate ArrayBuffer');
		}
		seen.add(item);
	}
	return items;
};

/**
 * Makes `copy_ours`'s body, at the first object it's asked about.
 * @param {(message: string) => DOMException} data_clone_error
 * @returns {(object: any) => object | undefined | [copy: object, stack: unknown]}
 */
const create_copy_ours = (data_clone_error) => {
	const UNCLONEABLE_OBJECT = 'Cannot clone object of unsupported type.';

	/**
	 * Whether `object`, one with deno_web's brand, is of a class with no clone:
	 * `URL` or `URLSearchParams`, or one a lazy group refuses, whose script the
	 * run has loaded, since until then no object of its is made.
	 * @param {object} object
	 */
	const is_refused = (object) => {
		if (
			ObjectPrototypeIsPrototypeOf(url_ns.URLPrototype, object) ||
			ObjectPrototypeIsPrototypeOf(url_ns.URLSearchParamsPrototype, object)
		) {
			return true;
		}
		for (let i = 0; i < LAZY_GROUPS.length; i++) {
			const group = /** @type {LazyGroup} */ (LAZY_GROUPS[i]);
			const namespace = loaded[group.specifier];
			if (namespace === undefined) continue;
			if (group === fetch_classes_group || group === form_data_group) {
				if (namespace.is_uncloneable(object)) return true;
				continue;
			}
			for (let j = 0; j < group.refused.length; j++) {
				const { prototype } = namespace[/** @type {string} */ (group.refused[j])];
				if (ObjectPrototypeIsPrototypeOf(prototype, object)) return true;
			}
		}
		return false;
	};

	/** A list of no parts for a new blob, no array, whose iterator a program can replace. */
	const NO_PARTS = ObjectFreeze({
		__proto__: null,
		[SymbolIterator]: () => ({ __proto__: null, next: () => ({ __proto__: null, done: true }) })
	});
	/** Every member: webidl reads whether one left out is required through `Object.prototype`. */
	const FILE_OPTIONS = ObjectFreeze({
		__proto__: null,
		type: '',
		endings: 'transparent',
		lastModified: 0
	});

	/**
	 * `copy`, a new blob of no parts, made a copy of `blob`: each field deno_web
	 * keeps on one, under a symbol of its own, is `blob`'s, the list of its parts
	 * among them, which nothing changes once a blob is made.
	 * @param {any} blob
	 * @param {object} copy
	 */
	const copy_blob = (blob, copy) => {
		const fields = ObjectGetOwnPropertySymbols(copy);
		for (let i = 0; i < fields.length; i++) {
			const field = /** @type {symbol} */ (fields[i]);
			// an object of a program's own making, with a blob's prototype and brand
			if (!ObjectHasOwn(blob, field)) throw data_clone_error(UNCLONEABLE_OBJECT);
			ObjectDefineProperty(copy, field, null_descriptor({ __proto__: null, value: blob[field] }));
		}
		return copy;
	};

	return (object) => {
		if (ObjectPrototypeIsPrototypeOf(DOMExceptionPrototype, object)) {
			const message = ReflectApply(exception_message, object, []);
			// an object of a program's own making, with the prototype and brand
			if (message === undefined) throw data_clone_error(UNCLONEABLE_OBJECT);
			const copy = new DOMException(message, ReflectApply(exception_name, object, []));
			const { stack } = object;
			if (stack === undefined) return copy;
			// the native call's to clone, with the rest of the value
			if (typeof stack !== 'string') return [copy, stack];
			ObjectDefineProperty(
				copy,
				'stack',
				null_descriptor({
					__proto__: null,
					value: stack,
					writable: true,
					enumerable: false,
					configurable: true
				})
			);
			return copy;
		}
		if (FILE in loaded) {
			const { Blob, BlobPrototype, File, FilePrototype } = loaded[FILE];
			if (ObjectPrototypeIsPrototypeOf(FilePrototype, object)) {
				return copy_blob(object, new File(NO_PARTS, '', FILE_OPTIONS));
			}
			if (ObjectPrototypeIsPrototypeOf(BlobPrototype, object)) {
				return copy_blob(object, new Blob(NO_PARTS));
			}
		}
		if (is_refused(object)) throw data_clone_error(UNCLONEABLE_OBJECT);
		return undefined;
	};
};

/**
 * Makes what `structuredClone` calls with what isn't its own clone, at the
 * first such call.
 * @returns {(value: unknown, options?: unknown) => unknown}
 */
const create_clone = () => {
	/** @param {string} message */
	const data_clone_error = (message) => new DOMException(message, 'DataCloneError');

	/** @type {ReturnType<typeof create_copy_ours> | undefined} */
	let copy;

	/**
	 * The clone of `object`, one with the web classes' brand as its own key or a
	 * prototype of gro's own classes: a new `Blob`, `File`, or `DOMException`,
	 * the last in an array with its stack when that isn't a string; nothing for
	 * an object that clones as the plain data it holds, as a `TextDecoder` does;
	 * and a throw for one of a class that has no clone. A class whose script
	 * this run hasn't loaded has no object.
	 * @param {any} object
	 * @returns {object | undefined | [copy: object, stack: unknown]}
	 */
	const copy_ours = (object) => (copy ??= create_copy_ours(data_clone_error))(object);

	/**
	 * The prototypes of the classes whose objects have no brand, in an array with
	 * no prototype, once a clone finds a script of theirs loaded.
	 * @type {Array<object> | undefined}
	 */
	let unbranded;
	/** How many of `UNBRANDED_GROUPS` it has the prototypes of. */
	let unbranded_groups = 0;

	return (value, options) => {
		const transfer =
			options === undefined ? undefined : to_transfer_list(options, data_clone_error);
		while (unbranded_groups < UNBRANDED_GROUPS.length) {
			const { specifier, refused } = /** @type {LazyGroup} */ (UNBRANDED_GROUPS[unbranded_groups]);
			if (!(specifier in loaded)) break;
			unbranded ??= /** @type {Array<object>} */ (ObjectSetPrototypeOf([], null));
			for (let i = 0; i < refused.length; i++) {
				unbranded[unbranded.length] =
					loaded[specifier][/** @type {string} */ (refused[i])].prototype;
			}
			unbranded_groups++;
		}
		return host_structured_clone(
			value,
			transfer,
			webidl.brand,
			unbranded,
			copy_ours,
			data_clone_error
		);
	};
};

/** @type {ReturnType<typeof create_clone> | undefined} */
let clone;

/**
 * @param {unknown} value
 * @param {unknown} [options]
 */
function structuredClone(value, options) {
	if (options === undefined) {
		// a primitive is its own clone, but for a symbol, which has none
		if (arguments.length === 0) webidl.requiredArguments(0, 1, CLONE_PREFIX);
		if (value === null) return value;
		const type = typeof value;
		if (type !== 'object' && type !== 'function' && type !== 'symbol') return value;
	}
	return (clone ??= create_clone())(value, options);
}

// `crypto`, with `getRandomValues`, `randomUUID`, and Web Crypto's
// `subtle.digest` alone. The digest is a pure function of the bytes it's
// handed, so eval keeps it. Randomness reaches nothing outside the run, so it
// carries no authority and no grant gates it, as none gates `Math.random`;
// it's on the determinism axis instead, and eval's `deny` refuses both of its
// members. Node's shape and words, but for the refusals of what isn't a
// buffer or view and of a view on a `SharedArrayBuffer`, which are webidl's,
// and the global, a data property like `performance` where Node's
// is an accessor; `Crypto` and `SubtleCrypto` aren't globals, but each
// object's `constructor` is its class. `crypto.subtle` is made at a run's
// first read of it, by `make_subtle`: the snapshot holds that one function
// rather than the class, its helpers, and their closures, which every start
// would pay to deserialize, and a run that reads it pays once to make them.
class Crypto {
	constructor() {
		webidl.illegalConstructor();
	}

	get subtle() {
		if (this !== the_crypto) throw invalid_this('Crypto');
		return (subtle ??= make_subtle());
	}

	/**
	 * Fills an integer-type typed array from the operating system's random
	 * source, in place, and returns it. Node's checks in Node's order: the
	 * receiver, the argument count, the view (webidl's words), its buffer,
	 * which mustn't be resizable, its type, then its length, at most 65,536
	 * bytes. A detached view on a fixed-length buffer holds no bytes and is
	 * returned as it is.
	 * @template {ArrayBufferView} T
	 * @param {T} array
	 * @returns {T}
	 */
	getRandomValues(array) {
		if (this !== the_crypto) throw invalid_this('Crypto');
		if (arguments.length < 1) {
			throw with_code(
				new IntrinsicTypeError(`${RANDOM_PREFIX}: 1 argument required, but only 0 present.`),
				'ERR_MISSING_ARGS'
			);
		}
		const view = webidl.converters.ArrayBufferView(array, RANDOM_PREFIX, '1st argument');
		const kind = TypedArrayPrototypeGetSymbolToStringTag(view);
		const buffer =
			kind === undefined
				? DataViewPrototypeGetBuffer(/** @type {DataView} */ (view))
				: TypedArrayPrototypeGetBuffer(view);
		if (ArrayBufferPrototypeGetResizable(buffer)) {
			throw with_code(
				new IntrinsicTypeError(
					`${RANDOM_PREFIX}: 1st argument is backed by a resizable ArrayBuffer, which is not allowed.`
				),
				'ERR_INVALID_ARG_TYPE'
			);
		}
		if (!is_integer_kind(kind)) {
			throw new dom_exception_ns.DOMException(
				'The data argument must be an integer-type TypedArray',
				'TypeMismatchError'
			);
		}
		if (TypedArrayPrototypeGetByteLength(view) > 65536) {
			throw new dom_exception_ns.QuotaExceededError('The requested length exceeds 65,536 bytes');
		}
		host_random_fill(view);
		return array;
	}

	/**
	 * A version 4 UUID from the operating system's random source, in
	 * lowercase hex, as RFC 9562 lays it out.
	 * @returns {string}
	 */
	randomUUID() {
		if (this !== the_crypto) throw invalid_this('Crypto');
		const bytes = new IntrinsicUint8Array(16);
		host_random_fill(bytes);
		// the version, 4, and the variant, `10`
		bytes[6] = (/** @type {number} */ (bytes[6]) & 0x0f) | 0x40;
		bytes[8] = (/** @type {number} */ (bytes[8]) & 0x3f) | 0x80;
		let text = '';
		for (let i = 0; i < 16; i++) {
			if (i === 4 || i === 6 || i === 8 || i === 10) text += '-';
			const byte = /** @type {number} */ (bytes[i]);
			text +=
				/** @type {string} */ (HEX_DIGITS[byte >> 4]) +
				/** @type {string} */ (HEX_DIGITS[byte & 0x0f]);
		}
		return text;
	}
}

const RANDOM_PREFIX = "Failed to execute 'getRandomValues' on 'Crypto'";

/** The lowercase hex digits, each at its value: a string's own index, which no code can patch. */
const HEX_DIGITS = '0123456789abcdef';

/**
 * Whether `kind`, a view's typed array kind (`undefined` for a `DataView`),
 * is one of integers, which `getRandomValues` fills: not a `DataView` or a
 * float array.
 * @param {string | undefined} kind
 */
const is_integer_kind = (kind) => {
	switch (kind) {
		case 'Int8Array':
		case 'Uint8Array':
		case 'Uint8ClampedArray':
		case 'Int16Array':
		case 'Uint16Array':
		case 'Int32Array':
		case 'Uint32Array':
		case 'BigInt64Array':
		case 'BigUint64Array':
			return true;
		default:
			return false;
	}
};

/**
 * `error` with Node's `code` for it.
 * @param {Error} error
 * @param {string} code
 */
const with_code = (error, code) => {
	/** @type {any} */ (error).code = code;
	return error;
};
webidl.configureInterface(Crypto);
const the_crypto = webidl.createBranded(Crypto);

/**
 * Node's error for a receiver that isn't the one instance of `name`.
 * @param {string} name
 */
const invalid_this = (name) => {
	const error = new IntrinsicTypeError(`Value of "this" must be of type ${name}`);
	/** @type {any} */ (error).code = 'ERR_INVALID_THIS';
	return error;
};

/** @type {object | undefined} */
let subtle;

/**
 * `crypto.subtle`, made once a run. Its `digest` runs Node's checks in
 * Node's order: the receiver, the argument count, the algorithm's
 * conversion (a symbol refused), the buffer, then the algorithm's name, read
 * once from an object and matched ASCII case-insensitively, and every
 * failure rejects the returned promise rather than throwing. The host hashes
 * the bytes in the call, so a later change to the buffer changes nothing,
 * and reads a detached buffer, or a typed array a resize left out of its
 * buffer's bounds, as no bytes, as Node does; a `DataView` out of bounds
 * is refused by its length's getter, as Node's is. The
 * list's order is the host's (`web_crypto.rs`, whose test holds the two
 * equal).
 */
const make_subtle = () => {
	const { DataViewPrototypeGetByteLength, StringPrototypeCharCodeAt } = primordials;
	const DIGESTS = ['SHA-1', 'SHA-256', 'SHA-384', 'SHA-512'];
	const DIGEST_PREFIX = "Failed to execute 'digest' on 'SubtleCrypto'";

	/**
	 * The index in `DIGESTS` of the name `name` matches ASCII
	 * case-insensitively, or -1.
	 * @param {string} name
	 */
	const digest_index = (name) => {
		for (let i = 0; i < DIGESTS.length; i++) {
			const known = /** @type {string} */ (DIGESTS[i]);
			if (name.length !== known.length) continue;
			let same = true;
			for (let j = 0; j < name.length && same; j++) {
				let c = StringPrototypeCharCodeAt(name, j);
				if (c >= 0x61 && c <= 0x7a) c -= 0x20;
				same = c === StringPrototypeCharCodeAt(known, j);
			}
			if (same) return i;
		}
		return -1;
	};

	/**
	 * The name of the algorithm `algorithm`, an object, gives: its `name`,
	 * read once.
	 * @param {any} algorithm
	 */
	const algorithm_name = (algorithm) => {
		const name = algorithm.name;
		if (name === undefined) {
			throw with_code(
				new IntrinsicTypeError(
					"Failed to normalize algorithm: passed algorithm cannot be converted to 'Algorithm' " +
						"because 'name' is required in 'Algorithm'."
				),
				'ERR_MISSING_OPTION'
			);
		}
		if (typeof name === 'symbol') {
			throw with_code(
				new IntrinsicTypeError(
					'Failed to normalize algorithm: name in passed algorithm is a Symbol and cannot be ' +
						'converted to a string.'
				),
				'ERR_INVALID_ARG_TYPE'
			);
		}
		return /** @type {string} */ (webidl.converters.DOMString(name));
	};

	class SubtleCrypto {
		constructor() {
			webidl.illegalConstructor();
		}

		/**
		 * @param {unknown} algorithm
		 * @param {unknown} data
		 * @returns {Promise<ArrayBuffer>}
		 */
		digest(algorithm, data) {
			try {
				if (this !== instance) throw invalid_this('SubtleCrypto');
				if (arguments.length < 2) {
					throw with_code(
						new IntrinsicTypeError(
							`${DIGEST_PREFIX}: 2 arguments required, but only ${arguments.length} present.`
						),
						'ERR_MISSING_ARGS'
					);
				}
				if (typeof algorithm === 'symbol') {
					throw with_code(
						new IntrinsicTypeError(
							`${DIGEST_PREFIX}: 1st argument is a Symbol and cannot be converted to a string.`
						),
						'ERR_INVALID_ARG_TYPE'
					);
				}
				const bytes = webidl.converters.BufferSource(data, DIGEST_PREFIX, '2nd argument');
				const name =
					webidl.type(algorithm) === 'Object'
						? algorithm_name(algorithm)
						: /** @type {string} */ (webidl.converters.DOMString(algorithm));
				const index = digest_index(name);
				if (index === -1) {
					throw new dom_exception_ns.DOMException(
						'Unrecognized algorithm name',
						'NotSupportedError'
					);
				}
				// Node reads a DataView's length through its getter, which throws
				// for one a resize left out of its buffer's bounds
				if (core.isDataView(bytes)) {
					const view = /** @type {DataView} */ (bytes);
					if (!ArrayBufferPrototypeGetDetached(DataViewPrototypeGetBuffer(view))) {
						DataViewPrototypeGetByteLength(view);
					}
				}
				return PromiseResolve(host_digest(index, bytes));
			} catch (error) {
				return PromiseReject(error);
			}
		}
	}
	webidl.configureInterface(SubtleCrypto);
	const instance = webidl.createBranded(SubtleCrypto);
	return instance;
};

/** @type {Record<string, unknown>} */
const globals = {
	// the printer, compiled as the snapshot is made, as `gro_start` is
	console: new console_ns.Console(
		/** @type {(message: string, level: number) => unknown} */ (
			function (message, level) {
				// `warn`, `error`, and `trace` (levels 2 and up) go to stderr, and the
				// host sends every level there when the run says so; a reader that has
				// left loses the message, and any other failure throws
				return host_print(message, level > 1);
			}
		)
	),

	URL: url_ns.URL,
	URLSearchParams: url_ns.URLSearchParams,
	URLPattern: url_pattern_group,

	DOMException: dom_exception_ns.DOMException,
	Event: event_ns.Event,
	EventTarget: event_ns.EventTarget,
	CustomEvent: event_ns.CustomEvent,
	ErrorEvent: event_ns.ErrorEvent,
	PromiseRejectionEvent: event_ns.PromiseRejectionEvent,

	structuredClone,

	setTimeout: timers_ns.setTimeout,
	clearTimeout: timers_ns.clearTimeout,
	setInterval: timers_ns.setInterval,
	clearInterval: timers_ns.clearInterval,

	AbortController: abort_signal_ns.AbortController,
	AbortSignal: abort_signal_ns.AbortSignal,

	atob: base64_ns.atob,
	btoa: base64_ns.btoa,

	ReadableStream: streams_group,
	ReadableStreamDefaultReader: streams_group,
	ReadableStreamBYOBReader: streams_group,
	ReadableStreamBYOBRequest: streams_group,
	ReadableByteStreamController: streams_group,
	ReadableStreamDefaultController: streams_group,
	TransformStream: streams_group,
	TransformStreamDefaultController: streams_group,
	WritableStream: streams_group,
	WritableStreamDefaultWriter: streams_group,
	WritableStreamDefaultController: streams_group,
	ByteLengthQueuingStrategy: streams_group,
	CountQueuingStrategy: streams_group,

	TextEncoder: text_encoding_ns.TextEncoder,
	TextDecoder: text_encoding_ns.TextDecoder,
	TextEncoderStream: text_encoding_ns.TextEncoderStream,
	TextDecoderStream: text_encoding_ns.TextDecoderStream,

	Blob: file_group,
	File: file_group,

	CompressionStream: compression_group,
	DecompressionStream: compression_group,

	FormData: form_data_group,
	Headers: fetch_classes_group,
	Request: fetch_classes_group,
	Response: fetch_classes_group,

	performance: performance_ns.performance,

	crypto: the_crypto,

	// deno_core's own, redefined here so it has the shape of the rest whether
	// the runtime starts from a snapshot or not (the snapshot build leaves it
	// enumerable)
	queueMicrotask: /** @type {any} */ (globalThis).queueMicrotask
};

// `console.table` makes its rows of what a value iterates, never of the value's
// own printing, so a `Headers`, a `FormData`, or a `URLSearchParams` gives it
// rows with the values the console hides hidden. None is one of the first two
// until its script has loaded. What only inherits from one's prototype, as a
// `Proxy` around one of the first two does, has rows of its own keys, as in Node,
// and is never iterated: its iterator could give what's hidden.
{
	const printer = /** @type {any} */ (globals.console);
	const print_table = printer.table;
	const { ObjectKeys } = primordials;

	/** What `console.table` reads for the rows of `data`'s own keys. */
	const own_rows = (/** @type {any} */ data) => {
		const rows = /** @type {any} */ ({ __proto__: null });
		const keys = ObjectKeys(data);
		for (let i = 0; i < keys.length; i++) {
			const key = /** @type {string} */ (keys[i]);
			rows[key] = data[key];
		}
		return rows;
	};

	/**
	 * What `console.table` reads in place of `data` when it's a `Headers`, a
	 * `FormData`, or a `URLSearchParams`, or inherits from one's prototype, and
	 * `undefined` when it doesn't.
	 */
	const rows_of = (/** @type {any} */ data) => {
		if (ObjectPrototypeIsPrototypeOf(url_ns.URLSearchParamsPrototype, data)) {
			return data[webidl.brand] === webidl.brand
				? load(PRINTING).params_table(data)
				: own_rows(data);
		}
		const fetch_classes = loaded[FETCH_CLASSES];
		if (fetch_classes === undefined) return undefined;
		const rows = fetch_classes.table_data(data) ?? loaded[FORM_DATA]?.table_data(data);
		if (rows !== undefined) return rows;
		const is_heir =
			ObjectPrototypeIsPrototypeOf(fetch_classes.Headers.prototype, data) ||
			(loaded[FORM_DATA] !== undefined &&
				ObjectPrototypeIsPrototypeOf(loaded[FORM_DATA].FormData.prototype, data));
		return is_heir ? own_rows(data) : undefined;
	};

	const table = (/** @type {any} */ data = undefined, properties = undefined) => {
		print_table(rows_of(data) ?? data, properties);
	};
	printer.table = table;

	// nothing at all where the console's output is escaped for a terminal, the
	// group's indentation kept, as Node's does where stdout is no terminal
	const clear_screen = printer.clear;
	const clear = () => {
		if (!keeps_screen) clear_screen();
	};
	printer.clear = clear;
}

// the web's shape for interface objects and operations: writable,
// configurable, not enumerable; a lazy group's global its accessor until
// its first use, in the same place among the global's keys
for (const [name, value] of Object.entries(globals)) {
	const group = LAZY_GROUPS.find((group) => group === value);
	Object.defineProperty(
		globalThis,
		name,
		group === undefined
			? { value, writable: true, enumerable: false, configurable: true }
			: lazy_accessor(group, globalThis, name, false)
	);
}

// The DOMException names an op's error can carry: deno_core builds an op's
// error from the class name the op gives, and a `DOMException<name>` class with
// no builder reaches JS as a plain `Error` named `DOMException<name>`, not a
// `DOMException`. The list is every such class deno_web's ops raise (`atob`'s
// `InvalidCharacterError` among them) and deno_core's own (`OperationError`,
// from structured serialization); each builds the `DOMException` of that
// name, as Deno's runtime registers them.
for (const name of [
	'IndexSizeError',
	'InvalidCharacterError',
	'InvalidStateError',
	'OperationError',
	'SyntaxError'
]) {
	core.registerErrorBuilder(
		`DOMException${name}`,
		(/** @type {string} */ message) => new dom_exception_ns.DOMException(message, name)
	);
}

// V8's own `WebAssembly.compile` and `instantiate`, this run's: V8 makes the
// object anew at each start, and none in a jitless one.
/** @type {(bytes: Uint8Array, options: unknown) => Promise<unknown>} */
let wasm_compile;
/** @type {(bytes: Uint8Array, imports: unknown, options: unknown) => Promise<unknown>} */
let wasm_instantiate;

/**
 * A compile's options as they are when the call is made, before its source
 * settles: the two members V8 reads, each asked for and read once, in its
 * order. Anything but an object is no options, as V8 has it.
 * @param {any} options
 */
const wasm_options = (options) => {
	if (options === null || (typeof options !== 'object' && typeof options !== 'function')) {
		return undefined;
	}
	let { builtins } = options;
	if ((typeof builtins === 'object' && builtins !== null) || typeof builtins === 'function') {
		const given = builtins;
		const length = MathTrunc(MathMin(+given.length, 0xffffffff));
		builtins = [];
		for (let i = 0; i < length; i++) {
			if (!(i in given)) continue;
			const name = given[i];
			// V8 passes over anything but a string
			if (typeof name === 'string') ArrayPrototypePush(builtins, name);
		}
	}
	return {
		__proto__: null,
		builtins,
		importedStringConstants:
			'importedStringConstants' in options ? options.importedStringConstants : undefined
	};
};

// gro's `WebAssembly.compileStreaming` and `instantiateStreaming`, which V8
// installs none of without an embedder's handler: each reads the whole
// response, then compiles it. Methods, so neither is a constructor.
const wasm_streaming = {
	/**
	 * @param {unknown} source
	 * @param {unknown} [options]
	 */
	async compileStreaming(source, options = undefined) {
		const read_options = wasm_options(options);
		const response = await source;
		return await load(FETCH_CLASSES).read_wasm(response, (/** @type {Uint8Array} */ bytes) =>
			wasm_compile(bytes, read_options)
		);
	},
	/**
	 * @param {unknown} source
	 * @param {unknown} [imports]
	 * @param {unknown} [options]
	 */
	async instantiateStreaming(source, imports = undefined, options = undefined) {
		if (
			imports !== undefined &&
			(imports === null || (typeof imports !== 'object' && typeof imports !== 'function'))
		) {
			throw new IntrinsicTypeError(
				'WebAssembly.instantiateStreaming(): Argument 1 must be an object'
			);
		}
		const read_options = wasm_options(options);
		const response = await source;
		return await load(FETCH_CLASSES).read_wasm(response, (/** @type {Uint8Array} */ bytes) =>
			wasm_instantiate(bytes, imports, read_options)
		);
	}
};

/** Whether the start installs `determinism: deny`, as the host says. */
let denied = true;

// takes what the host hands over, which it has put on `__bootstrap`, in each
// runtime once its state is in place and before anything else runs there, and
// returns `load`, by which the host reaches the fetch classes' script when it
// has a `Response` to make. In parentheses as `gro_start` is, below.
/** @type {any} */ (globalThis).__bootstrap.take_host = /** @type {() => typeof load} */ (
	function () {
		/** @type {BootstrapHost} */
		const host = /** @type {any} */ (globalThis).__bootstrap.host;
		({
			check_headroom: host_check_headroom,
			digest: host_digest,
			print: host_print,
			random_fill: host_random_fill,
			structured_clone: host_structured_clone,
			all_to_stderr,
			color_stdout,
			color_stderr,
			keeps_screen,
			deny: denied
		} = host);
		const { load_script } = host;
		run_script = (specifier) => load_script(specifier, captured_bootstrap);
		captured_bootstrap.host = host;
		return load;
	}
);

// the steps that must happen in each run, never in a snapshot: the
// runtime calls this once it has started, from a snapshot or not. deno_core
// reads `Deno.core` while it starts from a snapshot, so the internals stay
// until then. A function expression in parentheses, which V8 compiles
// eagerly, so the snapshot holds its bytecode and no run compiles it.
/** @type {any} */ (globalThis).__bootstrap.gro_start = /** @type {() => void} */ (
	function () {
		performance_ns.setTimeOrigin();
		const wasm = /** @type {any} */ (globalThis).WebAssembly;
		if (wasm !== undefined) {
			wasm_compile = wasm.compile;
			wasm_instantiate = wasm.instantiate;
			wasm.compileStreaming = wasm_streaming.compileStreaming;
			wasm.instantiateStreaming = wasm_streaming.instantiateStreaming;
		}
		if (denied) deny();
		// deno_core's internals, and the host's functions beside them: `Deno.core`
		// reaches every op, and gro has no `Deno` namespace. Hygiene, not a boundary: no grant check relies on this.
		delete (/** @type {any} */ (globalThis).__bootstrap);
		delete (/** @type {any} */ (globalThis).Deno);
	}
);

// What `deny` says a refused operation would make depend on, after its name.
const WHY = {
	clock:
		'reads the clock, so the value would differ from run to run; write the date or time ' +
		"as a literal with its offset, such as new Date('2026-01-01T00:00:00Z')",
	random:
		'is random, so the value would differ from run to run; write the value as a literal, ' +
		"or derive it from the module's own data",
	machine: 'is a fact of this process or machine, so the value would differ from host to host',
	timer: 'schedules work on the clock, and eval has no timers; chain promise jobs instead'
};

/**
 * The error a refused operation throws: its name and the reason.
 * @param {string} shown
 * @param {keyof typeof WHY} why
 */
const refusal = (shown, why) => new Error(`${shown} is refused in eval (${why}): it ${WHY[why]}`);

/**
 * A function named `name` that throws the refusal whenever it's called.
 * @param {string} name
 * @param {string} shown
 * @param {keyof typeof WHY} why
 */
const refuser = (name, shown, why) =>
	/** @type {Record<string, () => never>} */ ({
		[name]() {
			throw refusal(shown, why);
		}
	})[name];

/**
 * Replaces `owner[name]` in place, keeping the descriptor's writability,
 * enumerability, and configurability: a data property's value, or an
 * accessor's getter, by what `replace` makes of the original. An owner
 * without the property is left alone.
 * @param {any} owner
 * @param {string} name
 * @param {(original: any) => any} replace
 */
const replace_member = (owner, name, replace) => {
	const descriptor = Object.getOwnPropertyDescriptor(owner, name);
	if (descriptor === undefined) return;
	if ('value' in descriptor) {
		descriptor.value = replace(descriptor.value);
	} else {
		descriptor.get = replace(descriptor.get);
	}
	Object.defineProperty(owner, name, descriptor);
};

/**
 * `determinism: deny`, eval's only mode: every operation that reads the
 * clock, randomness, or a fact of the machine, or schedules a timer,
 * throws a refusal naming it and the reason; the garbage collector is made
 * unobservable; and the timers, `Blob`, `File`, `FormData`, `Headers`,
 * `Request`, and `Response` are absent. Runs once per run, before any user or
 * driver code, after the time origin is set. The originals are replaced where
 * they live, so no global or member user code can name leads to one: they
 * survive in this function's closures and in the web classes' own module
 * scopes, which no code in the run can read.
 *
 * `Blob` and `File` are absent rather than refused member by member: a
 * `File` keeps the time it was made in a symbol-keyed field (which
 * `Object.getOwnPropertySymbols` and `structuredClone` reach past the
 * `lastModified` getter), and each blob part keeps a random id, so neither
 * class can be made deterministic from outside. `URL.createObjectURL` and
 * `URL.revokeObjectURL` exist only for blobs and go with them.
 *
 * Owners the runtime lacks are skipped by construction: `navigator`, the
 * storage globals, `Worker`, and `PerformanceMark` aren't installed, so they
 * need no entry. `crypto.subtle` needs none either: it holds only `digest`,
 * a function of its input alone, which eval keeps.
 */
const deny = () => {
	const global = /** @type {any} */ (globalThis);
	const performance_prototype = Object.getPrototypeOf(performance_ns.performance);

	// functions that throw whenever they're called
	/** @type {Array<[any, string, string, keyof typeof WHY]>} */
	const closed_functions = [
		[Math, 'random', 'Math.random()', 'random'],
		[Crypto.prototype, 'getRandomValues', 'crypto.getRandomValues()', 'random'],
		[Crypto.prototype, 'randomUUID', 'crypto.randomUUID()', 'random'],
		[performance_prototype, 'now', 'performance.now()', 'clock'],
		[performance_prototype, 'mark', 'performance.mark()', 'clock'],
		[performance_prototype, 'measure', 'performance.measure()', 'clock'],
		[performance_prototype, 'toJSON', 'performance.toJSON()', 'clock'],
		[abort_signal_ns.AbortSignal, 'timeout', 'AbortSignal.timeout()', 'timer']
	];
	for (const name of Object.getOwnPropertyNames(global.Temporal.Now)) {
		closed_functions.push([
			global.Temporal.Now,
			name,
			`Temporal.Now.${name}()`,
			name === 'timeZoneId' ? 'machine' : 'clock'
		]);
	}
	for (const [owner, name, shown, why] of closed_functions) {
		replace_member(owner, name, () => refuser(name, shown, why));
	}

	// getters that throw whenever they're read
	/** @type {Array<[any, string, string, keyof typeof WHY]>} */
	const closed_getters = [[performance_prototype, 'timeOrigin', 'performance.timeOrigin', 'clock']];
	for (const [owner, name, shown, why] of closed_getters) {
		replace_member(owner, name, () => refuser(`get ${name}`, shown, why));
	}

	// `Date`: no reading of the clock (`Date()`, `new Date()`, `Date.now()`);
	// `Date.UTC`, `Date.parse`, and `new Date(value)` are kept. The guard
	// stands where `Date` stood: it shares its prototype, whose `constructor`
	// names the guard.
	{
		const RealDate = Date;
		/**
		 * @this {unknown}
		 * @param {Array<any>} args
		 */
		const GuardedDate = function Date(...args) {
			if (new.target === undefined) throw refusal('Date()', 'clock');
			if (args.length === 0) throw refusal('new Date()', 'clock');
			return Reflect.construct(RealDate, args, new.target);
		};
		Object.defineProperties(GuardedDate, {
			length: { value: RealDate.length },
			prototype: { value: RealDate.prototype, writable: false }
		});
		replace_member(RealDate.prototype, 'constructor', () => GuardedDate);
		for (const name of ['UTC', 'parse']) {
			const descriptor = /** @type {PropertyDescriptor} */ (
				Object.getOwnPropertyDescriptor(RealDate, name)
			);
			Object.defineProperty(GuardedDate, name, descriptor);
		}
		const now = /** @type {PropertyDescriptor} */ (
			Object.getOwnPropertyDescriptor(RealDate, 'now')
		);
		now.value = refuser('now', 'Date.now()', 'clock');
		Object.defineProperty(GuardedDate, 'now', now);
		replace_member(global, 'Date', () => GuardedDate);
	}

	// the stand-ins for `Intl.DateTimeFormat`'s formatters, which format the
	// present when given no date, are made here, inside `deny`, so only eval
	// pays for them: each refuses that call and passes any other to the
	// original. Each is a method, as the original is, so it has no
	// `prototype` and can't be constructed, and its name and length are the
	// original's, from its key and its parameters: `''` for the function the
	// `format` getter returns (the original's `format` bound to its
	// formatter), `get format` for the getter, and `formatToParts`.
	{
		/** @param {(...args: Array<any>) => string} real */
		const dated_format = (real) =>
			({
				/**
				 * @this {any}
				 * @param {unknown} date
				 * @param {Array<unknown>} rest
				 */
				''(date, ...rest) {
					if (date === undefined) {
						throw refusal('Intl.DateTimeFormat format() with no date', 'clock');
					}
					return Reflect.apply(real, this, [date, ...rest]);
				}
			})[''];
		replace_member(
			Intl.DateTimeFormat.prototype,
			'format',
			(/** @type {() => (...args: Array<any>) => string} */ get) =>
				Object.getOwnPropertyDescriptor(
					{
						/** @this {any} */
						get format() {
							return dated_format(get.call(this));
						}
					},
					'format'
				)?.get
		);
		replace_member(
			Intl.DateTimeFormat.prototype,
			'formatToParts',
			(/** @type {(...args: Array<any>) => Array<unknown>} */ real) =>
				({
					/**
					 * @this {any}
					 * @param {unknown} date
					 * @param {Array<unknown>} rest
					 */
					formatToParts(date, ...rest) {
						if (date === undefined) {
							throw refusal('Intl.DateTimeFormat formatToParts() with no date', 'clock');
						}
						return Reflect.apply(real, this, [date, ...rest]);
					}
				}).formatToParts
		);
	}

	// `Atomics.waitAsync` with a finite timeout settles on the clock; with
	// none, or one already elapsed (zero or less), it settles by its value
	// alone. The timeout is read once, as the original would read it.
	{
		const real = Atomics.waitAsync;
		replace_member(
			Atomics,
			'waitAsync',
			() =>
				/** @type {Record<string, (...args: Array<any>) => any>} */ ({
					waitAsync(/** @type {Array<any>} */ ...args) {
						if (args.length > 3) {
							const timeout = Number(args[3]);
							if (Number.isFinite(timeout) && timeout > 0) {
								throw refusal('Atomics.waitAsync() with a timeout', 'timer');
							}
							args[3] = timeout;
						}
						return Reflect.apply(real, Atomics, args);
					}
				}).waitAsync
		);
	}

	// the garbage collector, made unobservable rather than refused: a
	// `WeakRef` that holds its target, so `deref()` always returns it, and a
	// registry whose callback never runs
	{
		/** @param {unknown} target */
		const collectable = (target) => {
			const type = typeof target;
			if (target === null || (type !== 'object' && type !== 'function' && type !== 'symbol')) {
				throw new TypeError('invalid value used as a weak reference target');
			}
			return target;
		};
		class WeakRef {
			/** @type {unknown} */
			#target;
			/** @param {unknown} target */
			constructor(target) {
				this.#target = collectable(target);
			}
			deref() {
				return this.#target;
			}
		}
		class FinalizationRegistry {
			#tokens = new Set();
			/** @param {unknown} cleanup */
			constructor(cleanup) {
				if (typeof cleanup !== 'function') {
					throw new TypeError('FinalizationRegistry: cleanup must be callable');
				}
			}
			/**
			 * @param {unknown} target
			 * @param {unknown} held
			 * @param {unknown} [token]
			 */
			register(target, held, token) {
				if (collectable(target) === held) {
					throw new TypeError('FinalizationRegistry: target and holdings must not be the same');
				}
				if (token !== undefined) this.#tokens.add(token);
			}
			/** @param {unknown} token */
			unregister(token) {
				return this.#tokens.delete(token);
			}
		}
		for (const Inert of [WeakRef, FinalizationRegistry]) {
			Object.defineProperty(Inert.prototype, Symbol.toStringTag, {
				value: Inert.name,
				configurable: true
			});
			replace_member(global, Inert.name, () => Inert);
		}
	}

	// the console's timers print nothing, so stderr is the same each run
	for (const name of ['time', 'timeLog', 'timeEnd']) {
		replace_member(
			global.console,
			name,
			() => /** @type {Record<string, () => void>} */ ({ [name]() {} })[name]
		);
	}

	// no timers at all: late work runs as promise jobs
	delete global.setTimeout;
	delete global.setInterval;
	delete global.clearTimeout;
	delete global.clearInterval;

	// no blobs: a `File` holds the clock and a blob part a random id, each
	// in state its class keeps, and the object URLs exist only for blobs
	delete global.Blob;
	delete global.File;
	delete url_ns.URL.createObjectURL;
	delete url_ns.URL.revokeObjectURL;

	// nor the fetch classes, whose bodies read as blobs, nor a form, which makes
	// files and whose boundary is random, until a config needs one
	delete global.FormData;
	delete global.Headers;
	delete global.Request;
	delete global.Response;
};
