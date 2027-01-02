// `Headers`, `Request`, and `Response`, gro's own, written from the Fetch and
// WebIDL specs. They hold data and reach nothing: `fetch` isn't here, nor any
// other authority. What they have of it is what only they can do with a private
// field: read the body of a response the host fetched, by functions it hands
// over with the first (`open_fetched`), and give the host what a fetch asks for
// (`open_fetch`), which decides alone whether it's sent. One script, loaded at
// a run's first use of one of the names (`bootstrap.js`'s lazy groups), so its
// top level runs after the program's code may have changed an intrinsic: it
// calls the captured primordials, and the members of the other web classes it
// needs as `bootstrap.js` captured them. The header lists are plain arrays, so
// an accessor a program puts at
// an index on `Array.prototype` or `Object.prototype` is called for an entry
// added there, which is lost.
//
// Where gro differs from the spec, on purpose:
//
// - `Headers` has no guard but `immutable`'s, on a fetched response's,
//   `Response.error()`'s, and `Response.redirect()`'s. The others protect a
//   user from a page, and a server has to set cookies. So a fetched response
//   shows its `Set-Cookie`, which the web's leaves out.
// - A read of a whole fetched body refuses one past the host's limit, with a
//   `RangeError` (`host/fetched.rs`). A stream of it has none.
// - A body can't be a `SharedArrayBuffer` or a view on one, which another
//   thread could change while it's copied: a `TypeError`.
// - There's no base URL, so a relative URL is a `TypeError`, in a `Request` as
//   in `Response.redirect`.
// - `formData()` refuses a multipart body written as no browser writes one,
//   since runtimes read many of those differently (`src/form_data/multipart.rs`),
//   and one of too many entries.
// - A `Request` has none of the fields that say how a browser fetches (`mode`,
//   `credentials`, `cache`, and the rest). One set in its `init` is ignored
//   once its type is checked, but for the three values that ask for a check
//   ignoring them would skip, each a `TypeError` (`check_unsupported`), and
//   for `cache`, `referrer`, and `referrerPolicy`, which are kept, unseen, for
//   a fetch to send the headers of.
// - An async iterable is a body, a stream of its chunks, as on Node. The spec
//   has no such body: it would be WebIDL's string, its `toString()`.
// - A body that only inherits from a stream is a `TypeError`, where the spec
//   makes WebIDL's string of it.
// - A read of a body already in memory settles before it's returned, where
//   the spec queues a task.
//
// Every slot is a private field, which no program can list, forge, or read.
//
// This file must stay 7-bit ASCII: the build fails otherwise.

(function () {
	const { core, host, primordials } = __bootstrap;
	const {
		array_iterator_next,
		array_values,
		search_params_to_string,
		signal_reason,
		url_href,
		url_password,
		url_username
	} = core;
	const { op_encoding_decode, op_encoding_new_decoder } = core.ops;
	const {
		ArrayBufferIsView,
		ArrayBufferPrototypeGetDetached,
		ArrayIsArray,
		ArrayIteratorPrototype,
		ArrayPrototypePush,
		ArrayPrototypeSort,
		DataViewPrototypeGetBuffer,
		DataViewPrototypeGetByteLength,
		DataViewPrototypeGetByteOffset,
		JSONParse,
		JSONStringify,
		MathTrunc,
		NumberPrototypeToString,
		ObjectDefineProperty,
		ObjectFreeze,
		ObjectGetOwnPropertyDescriptor,
		ObjectGetOwnPropertyNames,
		ObjectGetOwnPropertySymbols,
		ObjectGetPrototypeOf,
		ObjectHasOwn,
		ObjectPrototypeIsPrototypeOf,
		ObjectSetPrototypeOf,
		Promise,
		PromisePrototypeThen,
		PromiseReject,
		PromiseResolve,
		RangeError,
		ReflectApply,
		ReflectDeleteProperty,
		ReflectOwnKeys,
		SafeSet,
		SafeWeakMap,
		StringPrototypeCharCodeAt,
		StringPrototypeCodePointAt,
		StringPrototypeEndsWith,
		StringPrototypeIndexOf,
		StringPrototypeSlice,
		StringPrototypeToLowerCase,
		StringPrototypeToUpperCase,
		StringPrototypeToWellFormed,
		SymbolAsyncIterator,
		SymbolFor,
		SymbolIterator,
		SymbolToStringTag,
		TypeError,
		TypedArrayPrototypeGetBuffer,
		TypedArrayPrototypeGetByteLength,
		TypedArrayPrototypeGetByteOffset,
		TypedArrayPrototypeGetSymbolToStringTag,
		TypedArrayPrototypeSet,
		TypeErrorPrototype,
		Uint8Array
	} = primordials;

	const webidl = core.loadExtScript('ext:deno_webidl/00_webidl.js');
	const { createFilteredInspectProxy } = core.loadExtScript('ext:deno_web/01_console.js');
	const { URL, URLSearchParamsPrototype } = core.loadExtScript('ext:deno_web/00_url.js');
	const { AbortSignalPrototype, addAbortSteps, followAbortSignals, newSignal } = core.loadExtScript(
		'ext:deno_web/03_abort_signal.js'
	);

	// The scripts only some bodies need, each kept once it's loaded, whoever
	// loaded it. A value is a stream, a blob, or a form only when that class's
	// script has loaded, so asking whether it's one loads none.
	const STREAMS = 'ext:deno_web/06_streams.js';
	const FILE = 'ext:deno_web/09_file.js';
	// `FormData`'s, which loads this one
	const FORM_DATA = 'ext:gro/form_data.js';
	/** @type {any} */
	let streams_script;
	/** @type {any} */
	let file_script;
	/** @type {any} */
	let form_data_script;
	/** The streams' script's exports, the script loaded if it isn't. */
	const load_streams = () => (streams_script ??= core.loadExtScript(STREAMS));
	/** The blobs' script's exports, the script loaded if it isn't. */
	const load_file = () => (file_script ??= core.loadExtScript(FILE));
	/** The form's script's exports, the script loaded if it isn't. */
	const load_form_data = () => (form_data_script ??= core.loadExtScript(FORM_DATA));
	/**
	 * Makes `Class`'s members enumerable and tags its prototype, as WebIDL has
	 * them. `webidl.configureInterface` does it by reading `value` of each
	 * member's descriptor, own or not, so a function a program put at
	 * `Object.prototype.value` would turn every getter to `undefined`.
	 * @param {any} Class
	 */
	const configure_interface = (Class) => {
		const objects = [Class, Class.prototype];
		for (let at = 0; at < 2; at++) {
			const object = objects[at];
			const names = ObjectGetOwnPropertyNames(object);
			for (let index = 0; index < names.length; index++) {
				const name = /** @type {string} */ (names[index]);
				const member = /** @type {PropertyDescriptor} */ (
					ObjectGetOwnPropertyDescriptor(object, name)
				);
				if (name === 'constructor') continue;
				if (ObjectHasOwn(member, 'value') && typeof member.value !== 'function') continue;
				ObjectDefineProperty(
					object,
					name,
					/** @type {any} */ ({ __proto__: null, enumerable: true })
				);
			}
		}
		ObjectDefineProperty(
			Class.prototype,
			SymbolToStringTag,
			/** @type {any} */ ({
				__proto__: null,
				value: Class.name,
				writable: false,
				enumerable: false,
				configurable: true
			})
		);
	};

	/**
	 * Makes `Iterator` what iterates a `Class`, whose own `[Symbol.iterator]` is its
	 * `entries`, as WebIDL has it: its prototype has `next` and a tag alone, over
	 * `prototype`, `%IteratorPrototype%`.
	 * @param {any} Class
	 * @param {any} Iterator
	 * @param {object} prototype
	 */
	const configure_iterator = (Class, Iterator, prototype) => {
		ObjectDefineProperty(
			Class.prototype,
			SymbolIterator,
			/** @type {any} */ ({
				__proto__: null,
				value: Class.prototype.entries,
				writable: true,
				enumerable: false,
				configurable: true
			})
		);
		ReflectDeleteProperty(Iterator.prototype, 'constructor');
		configure_interface(Iterator);
		ObjectDefineProperty(
			Iterator.prototype,
			SymbolToStringTag,
			/** @type {any} */ ({
				__proto__: null,
				value: `${Class.name} Iterator`,
				writable: false,
				enumerable: false,
				configurable: true
			})
		);
		ObjectSetPrototypeOf(Iterator.prototype, prototype);
	};

	/**
	 * Whether `value` inherits from a stream, as each stream does.
	 * @param {object} value
	 */
	const inherits_stream = (value) => {
		streams_script ??= core.loadedExtScript(STREAMS);
		return (
			streams_script !== undefined &&
			ObjectPrototypeIsPrototypeOf(streams_script.ReadableStreamPrototype, value)
		);
	};
	/** @param {object} value */
	const is_stream = (value) =>
		// `isReadableStream` alone also passes a writable or a transform stream
		inherits_stream(value) && streams_script.isReadableStream(value) === true;
	/**
	 * Whether `value` is a blob, which holds webidl's brand as its own, and not
	 * only an object that inherits from one.
	 * @param {unknown} value
	 */
	const is_blob = (value) =>
		is_object(value) &&
		ObjectHasOwn(/** @type {object} */ (value), webidl.brand) &&
		(file_script ??= core.loadedExtScript(FILE))?.isBlob(value) === true;
	/** @param {unknown} value */
	const is_form = (value) =>
		(form_data_script ??= core.loadedExtScript(FORM_DATA))?.is_form(value) === true;

	/** The key the console calls an object's own printing by. */
	const INSPECT = SymbolFor('Deno.privateCustomInspect');

	/**
	 * The `TypeError` a member throws when its receiver isn't one of
	 * `prototype`'s, webidl's own. A class here has no webidl brand, so the
	 * check throws for any receiver but an object of another web class given
	 * this prototype.
	 * @param {unknown} receiver
	 * @param {object} prototype
	 * @param {string} name
	 * @returns {TypeError}
	 */
	const wrong_receiver = (receiver, prototype, name) => {
		try {
			webidl.assertBranded(receiver, prototype, name);
		} catch (error) {
			return /** @type {TypeError} */ (error);
		}
		return new TypeError('Illegal invocation');
	};

	// Header names and values.

	/**
	 * What each ASCII code is in a header name: 0 not allowed, 1 a token
	 * character, 2 an upper case letter.
	 */
	const NAME_CODES = new Uint8Array(128);
	{
		const others = "!#$%&'*+-.^_`|~0123456789abcdefghijklmnopqrstuvwxyz";
		for (let i = 0; i < others.length; i++) NAME_CODES[StringPrototypeCharCodeAt(others, i)] = 1;
		for (let code = 65; code <= 90; code++) NAME_CODES[code] = 2;
	}

	/** @param {number} code */
	const is_token_code = (code) => code < 128 && NAME_CODES[code] !== 0;

	/**
	 * `name` lowercased, or `undefined` when it isn't a header name.
	 * @param {string} name
	 * @returns {string | undefined}
	 */
	const lower_name = (name) => {
		const { length } = name;
		if (length === 0) return undefined;
		let seen = 0;
		for (let i = 0; i < length; i++) {
			const code = StringPrototypeCharCodeAt(name, i);
			const kind = code < 128 ? NAME_CODES[code] : 0;
			if (kind === 0) return undefined;
			seen |= /** @type {number} */ (kind);
		}
		return (seen & 2) === 0 ? name : StringPrototypeToLowerCase(name);
	};

	/** @param {number} code */
	const is_http_whitespace = (code) => code === 32 || code === 9 || code === 10 || code === 13;

	/**
	 * Where the HTTP whitespace at `at` ends.
	 * @param {string} text
	 * @param {number} at
	 * @param {number} end
	 */
	const skip_whitespace = (text, at, end) => {
		while (at < end && is_http_whitespace(StringPrototypeCharCodeAt(text, at))) at++;
		return at;
	};

	/**
	 * Where what starts at `at` ends, less the HTTP whitespace before `end`.
	 * @param {string} text
	 * @param {number} at
	 * @param {number} end
	 */
	const trimmed_end = (text, at, end) => {
		while (end > at && is_http_whitespace(StringPrototypeCharCodeAt(text, end - 1))) end--;
		return end;
	};

	/**
	 * `value` less the HTTP whitespace around it, or `undefined` when it isn't
	 * a header value: one holding a NUL, a CR, an LF, or anything past a byte.
	 * @param {string} value
	 * @returns {string | undefined}
	 */
	const clean_value = (value) => {
		const { length } = value;
		const start = skip_whitespace(value, 0, length);
		const end = trimmed_end(value, start, length);
		for (let i = start; i < end; i++) {
			const code = StringPrototypeCharCodeAt(value, i);
			if (code === 0 || code === 10 || code === 13 || code > 255) return undefined;
		}
		return end - start === length ? value : StringPrototypeSlice(value, start, end);
	};

	/**
	 * Whether every character of `text` fits a byte.
	 * @param {string} text
	 */
	const is_byte_string = (text) => {
		for (let i = 0; i < text.length; i++) {
			if (StringPrototypeCharCodeAt(text, i) > 255) return false;
		}
		return true;
	};

	/**
	 * What's wrong with `text`, whose character at `at` isn't allowed: that
	 * character alone and where it is, counted from 1. Printable ASCII is
	 * shown as it is, a quote or a backslash behind a backslash, and anything
	 * else by its code.
	 * @param {string} text
	 * @param {number} at
	 */
	const bad_character = (text, at) => {
		const code = /** @type {number} */ (StringPrototypeCodePointAt(text, at));
		let shown;
		if (code < 32 || code > 126) shown = `\\u{${NumberPrototypeToString(code, 16)}}`;
		else
			shown = `${code === 34 || code === 92 ? '\\' : ''}${StringPrototypeSlice(text, at, at + 1)}`;
		return `character ${at + 1} is "${shown}"`;
	};

	// The errors of a bad name or value never print the bad text: it can hold
	// a credential, a value by its nature and a name by a mistake such as
	// `'authorization: ...'`. A name's says where it broke, and a value's
	// names its header.

	/**
	 * What keeps `text`, which `lower_name` refused, from being a token.
	 * @param {string} text
	 */
	const token_fault = (text) => {
		let at = 0;
		for (; at < text.length; at++) {
			if (!is_token_code(StringPrototypeCharCodeAt(text, at))) break;
		}
		return text.length === 0 ? 'it is empty' : bad_character(text, at);
	};

	/**
	 * @param {string} prefix
	 * @param {string} name one `lower_name` refused
	 */
	const bad_name = (prefix, name) =>
		new TypeError(`${prefix}: Invalid header name: ${token_fault(name)}`);

	/**
	 * @param {string} prefix
	 * @param {string} name
	 */
	const bad_value = (prefix, name) =>
		new TypeError(`${prefix}: Invalid value for header "${name}"`);

	/**
	 * A header list: three elements an entry, the name lowercased, the name as
	 * given, and the value.
	 * @typedef {Array<string>} HeaderList
	 */

	/**
	 * An `init`'s `name` lowercased, or `undefined` when it isn't a header name.
	 * Throws for one that's no `ByteString`.
	 * @param {string} name
	 * @param {string} prefix
	 */
	const read_name = (name, prefix) => {
		const lower = lower_name(name);
		if (lower === undefined && !is_byte_string(name)) throw bad_name(prefix, name);
		return lower;
	};

	/**
	 * An `init`'s `value` cleaned, or `undefined` when it isn't a header value.
	 * Throws for one that's no `ByteString`, for its name when that's bad too.
	 * @param {string} value
	 * @param {string | undefined} lower its name, lowercased
	 * @param {string} given its name
	 * @param {string} prefix
	 */
	const read_value = (value, lower, given, prefix) => {
		const cleaned = clean_value(value);
		if (cleaned === undefined && !is_byte_string(value)) {
			throw lower === undefined ? bad_name(prefix, given) : bad_value(prefix, given);
		}
		return cleaned;
	};

	/**
	 * Adds an entry of an `init` to `list`, its name lowercased as `lower` and
	 * its value cleaned, or returns the error of the one that couldn't be.
	 * @param {HeaderList} list
	 * @param {string | undefined} lower
	 * @param {string} given
	 * @param {string | undefined} value
	 * @param {string} prefix
	 * @returns {TypeError | undefined}
	 */
	const add_entry = (list, lower, given, value, prefix) => {
		if (lower === undefined) return bad_name(prefix, given);
		if (value === undefined) return bad_value(prefix, given);
		ArrayPrototypePush(list, lower, given, value);
		return undefined;
	};

	/**
	 * @param {string} prefix
	 * @param {string} context
	 */
	const not_a_sequence = (prefix, context) =>
		new TypeError(`${prefix}: ${context} can not be converted to sequence.`);

	/**
	 * @param {unknown} value
	 * @returns {boolean}
	 */
	const is_object = (value) =>
		(typeof value === 'object' && value !== null) || typeof value === 'function';

	/** What `next_of` returns at a sequence's end. */
	const END = ObjectFreeze({ __proto__: null });
	/** What `next_of` returns for what proves to be no sequence. */
	const NO_SEQUENCE = ObjectFreeze({ __proto__: null });

	/**
	 * `iterable` as `next_of` reads it, by the iterator `method` makes, as
	 * WebIDL reads a sequence, or `undefined` where it proves to be none.
	 * @param {any} iterable
	 * @param {unknown} method
	 */
	const open_sequence = (iterable, method) => {
		if (typeof method !== 'function') return undefined;
		const iterator = ReflectApply(method, iterable, []);
		if (!is_object(iterator)) return undefined;
		const { next } = iterator;
		// that iterator reads a typed array's own length, not its `length`
		const by_index =
			next === array_iterator_next && method === array_values && !ArrayBufferIsView(iterable);
		return { by_index, from: by_index ? iterable : iterator, next };
	};

	/**
	 * The next value of what `open_sequence` gave, the one at `index`, which
	 * counts up from 0; `END` past the last. What an array's iterator would
	 * read is read by index, in that iterator's steps, which take a `length`
	 * as a whole number, without a result for each. A caller converts the
	 * value itself, never in a callback, since an error's stack holds few
	 * frames and has to reach the program's.
	 * @param {{by_index: boolean, from: any, next: any} | undefined} sequence
	 * @param {number} index
	 */
	const next_of = (sequence, index) => {
		if (sequence === undefined) return NO_SEQUENCE;
		const { from } = sequence;
		if (sequence.by_index) return index < MathTrunc(from.length) ? from[index] : END;
		const result = ReflectApply(sequence.next, from, []);
		if (!is_object(result)) return NO_SEQUENCE;
		return result.done ? END : result.value;
	};

	/**
	 * Adds the name and the value the iterable `pair` holds to `list`, or
	 * returns the error of a pair that couldn't be added. One of another length
	 * fails only once the whole of the sequence is read, so its error is
	 * returned too. After a `failure`, that of an earlier pair, `pair` is only
	 * read, and `failure` returned.
	 * @param {HeaderList} list
	 * @param {TypeError | undefined} failure
	 * @param {any} pair
	 * @param {string} prefix
	 * @param {string} context
	 * @param {number} index the pair's in the sequence `context` names
	 * @returns {TypeError | undefined}
	 */
	const read_pair = (list, failure, pair, prefix, context, index) => {
		let count = 0;
		/** @type {string | undefined} */
		let lower;
		let given = '';
		/** @type {string | undefined} */
		let value;
		const method = is_object(pair) ? pair[SymbolIterator] : undefined;
		const sequence = open_sequence(pair, method);
		for (;;) {
			const part = next_of(sequence, count);
			if (part === END) break;
			if (part === NO_SEQUENCE) throw not_a_sequence(prefix, `${context}, index ${index}`);
			const text = typeof part === 'string' ? part : webidl.converters.DOMString(part);
			if (count === 0) {
				lower = read_name(text, prefix);
				given = text;
			} else if (count === 1) value = read_value(text, lower, given, prefix);
			count++;
		}
		if (failure !== undefined) return failure;
		if (count === 2) return add_entry(list, lower, given, value, prefix);
		return new TypeError(
			`${prefix}: ${context}, index ${index}: expected name/value pair to be length 2, found ${count}`
		);
	};

	/**
	 * `ReflectOwnKeys(object)`, which V8 makes slowly, by the two calls it
	 * answers fast for an object whose keys are all enumerable strings.
	 * @param {object} object
	 * @param {boolean} is_proxy
	 * @returns {Array<string | symbol>}
	 */
	const own_keys = (object, is_proxy) => {
		// a proxy's trap runs once
		if (is_proxy) return ReflectOwnKeys(object);
		const names = ObjectGetOwnPropertyNames(object);
		return ObjectGetOwnPropertySymbols(object).length === 0 ? names : ReflectOwnKeys(object);
	};

	/**
	 * `init` read as WebIDL reads a `HeadersInit`: another `Headers`' list
	 * copied when nothing has changed how it iterates, else a sequence of pairs
	 * when it has an iterator, else a record. What isn't a `ByteString` throws
	 * at once, and a name or a value that is one and still not a header's only
	 * once `init` is read whole, so that error is returned, not the list, for
	 * the caller to throw when it would fill its headers.
	 * @param {any} init
	 * @param {string} prefix
	 * @param {string} context
	 * @returns {HeaderList | TypeError}
	 */
	const read_init = (init, prefix, context) => {
		if (!is_object(init)) {
			throw new TypeError(`${prefix}: ${context} can not be converted to sequence or record`);
		}
		/** @type {HeaderList} */
		const list = [];
		/** @type {TypeError | undefined} */
		let failure;
		const method = init[SymbolIterator];
		if (method !== undefined && method !== null) {
			if (method === headers_entries && HeadersIteratorPrototype.next === iterator_next) {
				const from = list_of(init);
				if (from !== undefined) return copy_list(from);
			}
			const sequence = open_sequence(init, method);
			for (let i = 0; ; i++) {
				const item = next_of(sequence, i);
				if (item === END) break;
				if (item === NO_SEQUENCE) throw not_a_sequence(prefix, context);
				failure = read_pair(list, failure, item, prefix, context, i);
			}
		} else {
			const is_proxy = core.isProxy(init);
			const keys = own_keys(init, is_proxy);
			for (let i = 0; i < keys.length; i++) {
				const key = /** @type {string} */ (keys[i]);
				const own = ObjectGetOwnPropertyDescriptor(init, key);
				if (own === undefined || !own.enumerable) continue;
				// a symbol throws here, as it converts to no string
				const name = typeof key === 'string' ? key : webidl.converters.DOMString(key);
				const lower = read_name(name, prefix);
				// a getter or a trap has to run, and other values are at hand
				const given = is_proxy || 'get' in own ? init[key] : own.value;
				const text = typeof given === 'string' ? given : webidl.converters.DOMString(given);
				const value = read_value(text, lower, name, prefix);
				failure ??= add_entry(list, lower, name, value, prefix);
			}
		}
		return failure ?? list;
	};

	/**
	 * @param {HeaderList} list
	 * @returns {HeaderList}
	 */
	const copy_list = (list) => {
		/** @type {HeaderList} */
		const copy = [];
		for (let i = 0; i < list.length; i += 3) {
			ArrayPrototypePush(
				copy,
				/** @type {string} */ (list[i]),
				/** @type {string} */ (list[i + 1]),
				/** @type {string} */ (list[i + 2])
			);
		}
		return copy;
	};

	/**
	 * The value of `name`, lowercased, in `list`, its entries' values joined;
	 * `null` for none.
	 * @param {HeaderList} list
	 * @param {string} name
	 * @returns {string | null}
	 */
	const list_get = (list, name) => {
		/** @type {string | null} */
		let value = null;
		for (let i = 0; i < list.length; i += 3) {
			if (list[i] !== name) continue;
			const own = /** @type {string} */ (list[i + 2]);
			value = value === null ? own : `${value}, ${own}`;
		}
		return value;
	};

	/**
	 * @param {HeaderList} list
	 * @param {string} name
	 */
	const list_has = (list, name) => {
		for (let i = 0; i < list.length; i += 3) if (list[i] === name) return true;
		return false;
	};

	/**
	 * The value of each of `list`'s entries of `name`, lowercased.
	 * @param {HeaderList} list
	 * @param {string} name
	 */
	const list_values = (list, name) => {
		/** @type {Array<string>} */
		const values = [];
		for (let i = 0; i < list.length; i += 3) {
			if (list[i] === name) ArrayPrototypePush(values, /** @type {string} */ (list[i + 2]));
		}
		return values;
	};

	/**
	 * Removes the entries of `name`, lowercased, from `list`'s index `from` on.
	 * @param {HeaderList} list
	 * @param {string} name
	 * @param {number} from
	 */
	const list_remove = (list, name, from) => {
		let kept = from;
		for (let i = from; i < list.length; i += 3) {
			if (list[i] === name) continue;
			if (kept !== i) {
				for (let j = 0; j < 3; j++) list[kept + j] = /** @type {string} */ (list[i + j]);
			}
			kept += 3;
		}
		list.length = kept;
	};

	/** The most entries put in order by insertion, whose steps are their square. */
	const FEW = 128;

	/**
	 * Where each of `list`'s entries starts, sorted by name, those of one name in
	 * the order they were given.
	 * @param {HeaderList} list
	 * @returns {Array<number>}
	 */
	const order_of = (list) => {
		/** @type {Array<number>} */
		const order = [];
		for (let i = 0; i < list.length; i += 3) ArrayPrototypePush(order, i);
		return ArrayPrototypeSort(order, (a, b) => {
			const x = /** @type {string} */ (list[a]);
			const y = /** @type {string} */ (list[b]);
			return x < y ? -1 : x === y ? 0 : 1;
		});
	};

	/**
	 * Where in `pairs`, as `sort_and_combine` makes them, one named `name` goes,
	 * after any of its name.
	 * @param {Array<string>} pairs
	 * @param {string} name
	 */
	const place_of = (pairs, name) => {
		let high = pairs.length;
		// last, as each of a sorted list is
		if (high === 0 || !(/** @type {string} */ (pairs[high - 2]) > name)) return high;
		high -= 2;
		for (let low = 0; low < high;) {
			const middle = ((low + high) >> 2) * 2;
			if (/** @type {string} */ (pairs[middle]) > name) high = middle;
			else low = middle + 2;
		}
		return high;
	};

	/**
	 * The pairs iteration gives for `list`, flat: each name lowercased, in
	 * order, with its values joined, but `set-cookie`, whose values stay apart
	 * in the order they were given.
	 * @param {HeaderList} list
	 * @returns {Array<string>}
	 */
	const sort_and_combine = (list) => {
		const count = list.length / 3;
		// many are taken in order, so each goes last and moves nothing
		const order = count > FEW ? order_of(list) : undefined;
		/** @type {Array<string>} */
		const pairs = [];
		for (let i = 0; i < count; i++) {
			const from = order === undefined ? i * 3 : /** @type {number} */ (order[i]);
			const name = /** @type {string} */ (list[from]);
			const value = /** @type {string} */ (list[from + 2]);
			const at = place_of(pairs, name);
			if (at > 0 && pairs[at - 2] === name && name !== 'set-cookie') {
				pairs[at - 1] = `${pairs[at - 1]}, ${value}`;
				continue;
			}
			ArrayPrototypePush(pairs, name, value);
			for (let j = pairs.length - 1; j > at + 1; j--) {
				pairs[j] = /** @type {string} */ (pairs[j - 2]);
			}
			pairs[at] = name;
			pairs[at + 1] = value;
		}
		return pairs;
	};

	/**
	 * `pairs`, `sort_and_combine`'s, brought up to date with their list once
	 * `value` is the one value of `name` in it, or once `name` is gone from it,
	 * for no `value`; `undefined` when they're to be made again.
	 * @param {Array<string> | undefined} pairs
	 * @param {string} name
	 * @param {string | undefined} value
	 */
	const update_pairs = (pairs, name, value) => {
		// `set-cookie` can have several pairs
		if (pairs === undefined || name === 'set-cookie') return undefined;
		const at = place_of(pairs, name) - 2;
		if (at < 0 || pairs[at] !== name) return undefined;
		if (value === undefined) {
			for (let i = at + 2; i < pairs.length; i++) pairs[i - 2] = /** @type {string} */ (pairs[i]);
			pairs.length -= 2;
		} else pairs[at + 1] = value;
		return pairs;
	};

	// Printing.

	/**
	 * Whether the console hides the value of the header `name`, lowercased:
	 * when one of its dash-separated words is `authorization`, `cookie`,
	 * `token`, or `secret`, or it ends in `api-key`. A guardrail against a
	 * credential left in a log by accident: `get` returns the value, a
	 * credential under another name prints, and a harmless value under one of
	 * these is hidden.
	 * @param {string} name
	 */
	const is_hidden = (name) => {
		if (StringPrototypeEndsWith(name, 'api-key')) return true;
		for (let start = 0; ;) {
			const dash = StringPrototypeIndexOf(name, '-', start);
			const word = StringPrototypeSlice(name, start, dash === -1 ? name.length : dash);
			if (word === 'authorization' || word === 'cookie' || word === 'token' || word === 'secret') {
				return true;
			}
			if (dash === -1) return false;
			start = dash + 1;
		}
	};

	/** What the printing of these classes and others share, loaded at the first print that needs it. */
	const load_printing = () => core.loadExtScript('ext:gro/printing.js');

	/**
	 * What's printed for the value of the header `name`, lowercased: a hidden
	 * one's stand-in, `location`'s with its query and its fragment hidden, since a
	 * redirect often carries a code or a token there, and any other as it is, a
	 * URL among it.
	 * @param {string} name
	 * @param {string} value
	 * @returns {unknown}
	 */
	const printed_header = (name, value) => {
		if (is_hidden(name)) return load_printing().REDACTED;
		return name === 'location' ? load_printing().printed_url(value) : value;
	};

	/**
	 * What `console.table` reads in place of `data` when it's a `Headers`, and
	 * `undefined` when it isn't.
	 * @param {unknown} data
	 * @returns {object | undefined}
	 */
	const table_data = (data) => {
		if (list_of(data) === undefined) return undefined;
		return load_printing().table_of(pairs_of(/** @type {Headers} */ (data)), printed_header);
	};

	/**
	 * The name a value of the class `name` prints under, a subclass's its own.
	 * @param {any} value
	 * @param {string} name
	 * @returns {string}
	 */
	const printed_name = (value, name) => {
		const own = value.constructor?.name;
		return typeof own === 'string' && own !== '' ? own : name;
	};

	/**
	 * The error of a change to headers that take none.
	 * @param {string} prefix
	 */
	const immutable_error = (prefix) => new TypeError(`${prefix}: Headers are immutable`);

	/**
	 * A member's one argument, a header's name, lowercased.
	 * @param {unknown} name
	 * @param {number} count how many arguments the member was given
	 * @param {string} prefix
	 * @returns {string}
	 */
	const name_argument = (name, count, prefix) => {
		webidl.requiredArguments(count, 1, prefix);
		const given = typeof name === 'string' ? name : webidl.converters.DOMString(name);
		const lower = lower_name(given);
		if (lower === undefined) throw bad_name(prefix, given);
		return lower;
	};

	// The classes' private fields as the rest of the script reaches them, each
	// set in its class's body.

	/**
	 * `value`'s own list, or `undefined` when it's no `Headers`.
	 * @type {(value: unknown) => HeaderList | undefined}
	 */
	let list_of;
	/** @type {(headers: Headers) => Array<string>} */
	let pairs_of;
	/** @type {(headers: Headers) => boolean} */
	let is_immutable;
	/** @type {(list: HeaderList, immutable: boolean) => Headers} */
	let make_headers;

	class Headers {
		/** @type {HeaderList} */
		#list = [];
		/**
		 * What iteration gives, made at its first use, then brought up to date
		 * when one name's values are replaced or removed, and dropped on another
		 * change.
		 * @type {Array<string> | undefined}
		 */
		#pairs = undefined;
		#immutable = false;

		static {
			list_of = (value) =>
				typeof value === 'object' && value !== null && #list in value ? value.#list : undefined;
			pairs_of = (headers) => (headers.#pairs ??= sort_and_combine(headers.#list));
			is_immutable = (headers) => headers.#immutable;
			make_headers = (list, immutable) => {
				const headers = new Headers();
				headers.#list = list;
				headers.#immutable = immutable;
				return headers;
			};
		}

		/** @param {unknown} [init] */
		constructor(init = undefined) {
			if (init === undefined) return;
			const read = read_init(init, "Failed to construct 'Headers'", 'Argument 1');
			if (!ArrayIsArray(read)) throw read;
			this.#list = read;
		}

		/**
		 * @param {unknown} name
		 * @param {unknown} value
		 */
		append(name, value) {
			const list = own_list(this);
			const prefix = "Failed to execute 'append' on 'Headers'";
			webidl.requiredArguments(arguments.length, 2, prefix);
			const given = typeof name === 'string' ? name : webidl.converters.DOMString(name);
			const text = typeof value === 'string' ? value : webidl.converters.DOMString(value);
			const lower = lower_name(given);
			if (lower === undefined) throw bad_name(prefix, given);
			const cleaned = clean_value(text);
			if (cleaned === undefined) throw bad_value(prefix, given);
			if (this.#immutable) throw immutable_error(prefix);
			// a repeated name isn't looked for, so appending stays linear
			ArrayPrototypePush(list, lower, given, cleaned);
			this.#pairs = undefined;
		}

		/** @param {unknown} name */
		delete(name) {
			const list = own_list(this);
			const prefix = "Failed to execute 'delete' on 'Headers'";
			const lower = name_argument(name, arguments.length, prefix);
			if (this.#immutable) throw immutable_error(prefix);
			const { length } = list;
			list_remove(list, lower, 0);
			if (list.length < length) this.#pairs = update_pairs(this.#pairs, lower, undefined);
		}

		/** @param {unknown} name */
		get(name) {
			const list = own_list(this);
			const prefix = "Failed to execute 'get' on 'Headers'";
			return list_get(list, name_argument(name, arguments.length, prefix));
		}

		getSetCookie() {
			return list_values(own_list(this), 'set-cookie');
		}

		/** @param {unknown} name */
		has(name) {
			const list = own_list(this);
			const prefix = "Failed to execute 'has' on 'Headers'";
			return list_has(list, name_argument(name, arguments.length, prefix));
		}

		/**
		 * @param {unknown} name
		 * @param {unknown} value
		 */
		set(name, value) {
			const list = own_list(this);
			const prefix = "Failed to execute 'set' on 'Headers'";
			webidl.requiredArguments(arguments.length, 2, prefix);
			const given = typeof name === 'string' ? name : webidl.converters.DOMString(name);
			const text = typeof value === 'string' ? value : webidl.converters.DOMString(value);
			const lower = lower_name(given);
			if (lower === undefined) throw bad_name(prefix, given);
			const cleaned = clean_value(text);
			if (cleaned === undefined) throw bad_value(prefix, given);
			if (this.#immutable) throw immutable_error(prefix);
			for (let i = 0; i < list.length; i += 3) {
				if (list[i] === lower) {
					list[i + 2] = cleaned;
					list_remove(list, lower, i + 3);
					this.#pairs = update_pairs(this.#pairs, lower, cleaned);
					return;
				}
			}
			this.#pairs = undefined;
			ArrayPrototypePush(list, lower, given, cleaned);
		}

		entries() {
			own_list(this);
			return new HeadersIterator(this, ENTRIES);
		}

		/**
		 * @param {unknown} callback
		 * @param {unknown} [this_arg]
		 */
		forEach(callback, this_arg = undefined) {
			own_list(this);
			const prefix = "Failed to execute 'forEach' on 'Headers'";
			webidl.requiredArguments(arguments.length, 1, prefix);
			if (typeof callback !== 'function') {
				throw new TypeError(`${prefix}: Argument 1 is not a function`);
			}
			// the pairs are read again at each step, since the callback can change them
			for (let i = 0; ; i += 2) {
				const pairs = pairs_of(this);
				if (i >= pairs.length) return;
				ReflectApply(callback, this_arg, [pairs[i + 1], pairs[i], this]);
			}
		}

		keys() {
			own_list(this);
			return new HeadersIterator(this, KEYS);
		}

		values() {
			own_list(this);
			return new HeadersIterator(this, VALUES);
		}

		/**
		 * What the console prints. Any program can call this and is handed what
		 * it makes, so no hidden value is in it.
		 * @param {(value: unknown, options: unknown) => string} inspect
		 * @param {unknown} options
		 */
		[INSPECT](inspect, options) {
			const printed = {};
			if (list_of(this) !== undefined) {
				const pairs = pairs_of(this);
				for (let i = 0; i < pairs.length; i += 2) {
					const name = /** @type {string} */ (pairs[i]);
					// defined, not assigned, so a header named `__proto__` is one too
					ObjectDefineProperty(
						printed,
						name,
						/** @type {PropertyDescriptor} */ (
							/** @type {object} */ ({
								__proto__: null,
								value: printed_header(name, /** @type {string} */ (pairs[i + 1])),
								writable: true,
								enumerable: true,
								configurable: true
							})
						)
					);
				}
			}
			return `${printed_name(this, 'Headers')} ${inspect(printed, options)}`;
		}
	}
	const HeadersPrototype = Headers.prototype;

	/**
	 * A member's receiver's list, or webidl's `TypeError` for a receiver that
	 * is no `Headers`.
	 * @param {unknown} receiver
	 * @returns {HeaderList}
	 */
	const own_list = (receiver) => {
		const list = list_of(receiver);
		if (list === undefined) throw wrong_receiver(receiver, HeadersPrototype, 'Headers');
		return list;
	};

	/**
	 * New headers of `list`, given `type`, their body's, when it isn't `null`
	 * and they name none.
	 * @param {HeaderList} list
	 * @param {string | null} type
	 */
	const make_typed_headers = (list, type) => {
		if (type !== null && !list_has(list, 'content-type')) {
			ArrayPrototypePush(list, 'content-type', 'Content-Type', type);
		}
		return make_headers(list, false);
	};

	/**
	 * The headers of an object whose program gave none, `type` alone when it
	 * isn't `null`.
	 * @param {string | null} type
	 */
	const make_type_header = (type) =>
		make_headers(type === null ? [] : ['content-type', 'Content-Type', type], false);

	/**
	 * What the `Content-Type` headers in `headers`, a class's own as it holds
	 * them, hold, joined, or `null` for none.
	 * @param {Headers | string | null} headers
	 * @returns {string | null}
	 */
	const type_in = (headers) =>
		headers === null || typeof headers === 'string'
			? headers
			: list_get(/** @type {HeaderList} */ (list_of(headers)), 'content-type');

	/**
	 * A copy of `headers`, a class's own as it holds them.
	 * @param {Headers | string | null} headers
	 */
	const copy_headers = (headers) =>
		headers === null || typeof headers === 'string'
			? headers
			: make_headers(
					copy_list(/** @type {HeaderList} */ (list_of(headers))),
					is_immutable(headers)
				);

	const KEYS = 0;
	const VALUES = 1;
	const ENTRIES = 2;

	class HeadersIterator {
		/** @type {Headers} */
		#headers;
		/** @type {number} */
		#kind;
		#index = 0;

		/**
		 * @param {Headers} headers
		 * @param {number} kind
		 */
		constructor(headers, kind) {
			this.#headers = headers;
			this.#kind = kind;
		}

		/** @returns {{value: unknown, done: boolean}} */
		next() {
			if (typeof this !== 'object' || this === null || !(#headers in this)) {
				throw wrong_receiver(this, HeadersIteratorPrototype, 'HeadersIterator');
			}
			// the headers' pairs as they are now, by index, as WebIDL iterates
			const pairs = pairs_of(this.#headers);
			const index = this.#index;
			if (index >= pairs.length) return { value: undefined, done: true };
			this.#index = index + 2;
			const kind = this.#kind;
			return {
				value:
					kind === KEYS
						? pairs[index]
						: kind === VALUES
							? pairs[index + 1]
							: [pairs[index], pairs[index + 1]],
				done: false
			};
		}
	}
	const HeadersIteratorPrototype = HeadersIterator.prototype;
	const iterator_next = HeadersIteratorPrototype.next;
	const headers_entries = HeadersPrototype.entries;

	configure_interface(Headers);
	configure_iterator(Headers, HeadersIterator, ObjectGetPrototypeOf(ArrayIteratorPrototype));

	// Bodies.
	//
	// A body is its source, what the program gave or the host fetched, until
	// something reads `.body` or calls `textStream()`: only then is there a
	// stream, whose own state decides from there on whether the body is used. So
	// a body no one streams never loads the streams' script. One given as a
	// stream has it from the start, and a clone of what's still arriving makes
	// one, since what arrives is read once.

	/** A string, made well-formed when it's read. */
	const TEXT = 0;
	/** A `Uint8Array` of the body's own. */
	const BYTES = 1;
	/** A `Blob`, or the text and the files of a form with one, none of which changes. */
	const BLOB = 2;
	/** A stream with no other source: the program's, or a branch of a clone's. */
	const STREAM = 3;
	/** A `URLSearchParams`, held as `TEXT`. */
	const PARAMS = 4;
	/** An `Arriving`: a body the host fetched, read as it comes. */
	const NATIVE = 5;
	/** An `Iterated`: a program's async iterable, read as it comes. */
	const ITERABLE = 6;
	/** A `FormData`, held as `TEXT`, or as `BLOB` when it has a file. */
	const FORM = 7;

	/**
	 * Whether a body of `kind` is read once, as it comes, so only by its stream or
	 * the host.
	 * @param {number} kind
	 */
	const is_read_once = (kind) => kind === STREAM || kind === NATIVE || kind === ITERABLE;

	/** A body, which only this script holds. */
	class Body {
		/**
		 * @param {number} kind
		 * @param {any} source
		 */
		constructor(kind, source) {
			this.kind = kind;
			this.source = source;
			/** The body's stream, once it has one. @type {any} */
			this.stream = undefined;
			/** Whether it was read while it had no stream. */
			this.used = false;
			/**
			 * Whether something else holds the source's bytes, a clone, the pool,
			 * or every empty body, so what's handed out must be a copy.
			 */
			this.shared = false;
		}
	}
	ObjectSetPrototypeOf(Body.prototype, null);

	/**
	 * A body that is `stream`, with no other source.
	 * @param {any} stream
	 */
	const stream_body = (stream) => {
		const body = new Body(STREAM, undefined);
		body.stream = stream;
		return body;
	};

	/**
	 * The body each stream made here streams, so a request or a response made
	 * of another's `.body` is still read from the source.
	 */
	const streamed = new SafeWeakMap();

	/**
	 * Whether `buffer`, which can be a shared one, is detached.
	 * @param {ArrayBufferLike} buffer
	 */
	const is_detached = (buffer) =>
		core.isArrayBuffer(buffer) && ArrayBufferPrototypeGetDetached(buffer);

	/**
	 * A copy of `bytes` in a buffer of its own.
	 * @param {Uint8Array} bytes
	 */
	const copy = (bytes) => new Uint8Array(bytes);

	// V8 makes even an empty `ArrayBuffer` slowly, so a small body of bytes is
	// copied into a buffer many share, and the empty ones are one array. Each is
	// `shared`, so what a program is handed is a copy, and no object a program's
	// patch is handed holds it.
	const POOL_SIZE = 32 * 1024;
	const POOLED = 4 * 1024;
	/** @type {Uint8Array | undefined} */
	let pool;
	let pool_used = 0;
	const NO_BYTES = new Uint8Array(0);

	/**
	 * A copy of `bytes`, `length` of them, in the pool.
	 * @param {Uint8Array} bytes
	 * @param {number} length
	 */
	const pooled_copy = (bytes, length) => {
		if (pool === undefined || pool_used + length > POOL_SIZE) {
			pool = new Uint8Array(POOL_SIZE);
			pool_used = 0;
		}
		TypedArrayPrototypeSet(pool, bytes, pool_used);
		const pooled = new Uint8Array(TypedArrayPrototypeGetBuffer(pool), pool_used, length);
		pool_used += length;
		return pooled;
	};

	/**
	 * A body holding a copy of `bytes`, `length` of them.
	 * @param {Uint8Array} bytes
	 * @param {number} length
	 * @returns {Body}
	 */
	const copied_body = (bytes, length) => {
		if (length > POOLED) return new Body(BYTES, copy(bytes));
		const body = new Body(BYTES, length === 0 ? NO_BYTES : pooled_copy(bytes, length));
		body.shared = true;
		return body;
	};

	/**
	 * A body holding a copy of the bytes `source`, a buffer or a view, holds
	 * now; none for a detached one.
	 * @param {any} source
	 * @returns {Body}
	 */
	const copy_bytes = (source) => {
		/** @type {Uint8Array} */
		let view;
		if (!ArrayBufferIsView(source)) {
			view = new Uint8Array(is_detached(source) ? 0 : source);
		} else if (core.isDataView(source)) {
			const buffer = DataViewPrototypeGetBuffer(source);
			view = is_detached(buffer)
				? new Uint8Array(0)
				: new Uint8Array(
						buffer,
						DataViewPrototypeGetByteOffset(source),
						DataViewPrototypeGetByteLength(source)
					);
		} else if (TypedArrayPrototypeGetSymbolToStringTag(source) === 'Uint8Array') {
			view = /** @type {Uint8Array} */ (source);
		} else {
			const length = TypedArrayPrototypeGetByteLength(source);
			view =
				length === 0
					? new Uint8Array(0)
					: new Uint8Array(
							TypedArrayPrototypeGetBuffer(source),
							TypedArrayPrototypeGetByteOffset(source),
							length
						);
		}
		return copied_body(view, TypedArrayPrototypeGetByteLength(view));
	};

	/**
	 * What kind of body `value` is, by WebIDL's union: anything it doesn't
	 * name is a string, or what `to_iterated_or_text` makes of it.
	 * @param {unknown} value
	 * @param {string} prefix
	 * @param {string} context
	 */
	const kind_of = (value, prefix, context) => {
		if (typeof value !== 'object' || value === null) return TEXT;
		if (ArrayBufferIsView(value) || core.isAnyArrayBuffer(value)) {
			if (!ArrayBufferIsView(value) && !core.isArrayBuffer(value)) {
				throw new TypeError(`${prefix}: ${context} is a SharedArrayBuffer, which is not allowed`);
			}
			// throws for a view on one
			webidl.converters.BufferSource(value, prefix, context);
			return BYTES;
		}
		// a stream, a blob, and a `URLSearchParams` each hold webidl's brand as
		// their own, and what only inherits from one is `TEXT`
		if (!ObjectHasOwn(value, webidl.brand)) return is_form(value) ? FORM : TEXT;
		if (is_stream(value)) return STREAM;
		if (is_blob(value)) return BLOB;
		if (ObjectPrototypeIsPrototypeOf(URLSearchParamsPrototype, value)) return PARAMS;
		return TEXT;
	};

	/**
	 * What `value`, a body `kind_of` takes for text, is read from: an `Iterated`
	 * when it's an async iterable, none of which runs yet, and otherwise the string
	 * WebIDL makes of it. What only inherits from a stream is refused: a string of
	 * it is never what the program meant, and the iteration it inherits fails an
	 * assertion on it while the stream is open.
	 * @param {any} value
	 * @param {string} prefix
	 * @returns {Iterated | string}
	 */
	const to_iterated_or_text = (value, prefix) => {
		if (is_object(value)) {
			if (inherits_stream(value)) {
				throw new TypeError(
					`${prefix}: a body that only inherits from a ReadableStream isn't one: it would be sent as text`
				);
			}
			const method = value[SymbolAsyncIterator];
			if (typeof method === 'function') return new Iterated(value, method);
		}
		return webidl.converters.DOMString(value);
	};

	/**
	 * The body of `value`, a `kind`, a string by now if it's `TEXT`, an
	 * `Iterated` if it's `ITERABLE`, and what `write` gives if it's a `FORM`.
	 * @param {number} kind
	 * @param {any} value
	 * @param {string} prefix
	 * @returns {Body}
	 */
	const extract = (kind, value, prefix) => {
		if (kind === TEXT || kind === ITERABLE) return new Body(kind, value);
		if (kind === BYTES) return copy_bytes(value);
		if (kind === PARAMS) return new Body(TEXT, ReflectApply(search_params_to_string, value, []));
		if (kind === BLOB) return new Body(BLOB, value);
		if (kind === FORM) {
			const { source } = value;
			return new Body(typeof source === 'string' ? TEXT : BLOB, source);
		}
		const streams = load_streams();
		if (streams.isReadableStreamDisturbed(value)) {
			throw new TypeError(`${prefix}: the stream has already been read or cancelled`);
		}
		if (streams.isReadableStreamLocked(value)) {
			throw new TypeError(`${prefix}: the stream is locked`);
		}
		// the same body as that of the request or response whose stream it is, so
		// a read by either lets go of the source for both
		return streamed.get(value) ?? stream_body(value);
	};

	/**
	 * The `Content-Type` a body of `value`, a `kind`, gives its headers, or
	 * `null` for none, `value` as `extract` takes it.
	 * @param {number} kind
	 * @param {any} value
	 * @returns {string | null}
	 */
	const type_of = (kind, value) => {
		if (kind === TEXT) return 'text/plain;charset=UTF-8';
		if (kind === PARAMS) return 'application/x-www-form-urlencoded;charset=UTF-8';
		if (kind === FORM) return value.type;
		if (kind !== BLOB) return null;
		// the class's own getter, whatever a subclass or a program puts over it
		const type = ReflectApply(core.blob_type, value, []);
		return type === '' ? null : type;
	};

	/**
	 * Throws when `body` can't be read or cloned: it was read or cancelled
	 * already, or its stream is locked.
	 * @param {Body} body
	 */
	const check_usable = (body) => {
		let locked = false;
		let { used } = body;
		if (body.stream !== undefined) {
			const streams = load_streams();
			used = streams.isReadableStreamDisturbed(body.stream);
			locked = streams.isReadableStreamLocked(body.stream);
		}
		if (used) throw new TypeError('Body is unusable: Body has already been read or cancelled');
		if (locked) throw new TypeError('Body is unusable: Body is locked');
	};

	/**
	 * Leaves `stream`, one made here that nothing has read, as reading it
	 * whole would: disturbed, locked, and closed unless an abort has errored it.
	 * @param {any} stream
	 */
	const spend = (stream) => {
		const streams = load_streams();
		streams.acquireReadableStreamDefaultReader(stream);
		streams.readableStreamDisturb(stream);
		// an abort's reason is never `undefined`
		if (streams.getReadableStreamStoredError(stream) === undefined) {
			streams.readableStreamClose(stream);
		}
	};

	/**
	 * Leaves `body`, which nothing has read, as reading it whole would.
	 * @param {Body} body
	 */
	const use_up = (body) => {
		if (body.stream === undefined) body.used = true;
		else spend(body.stream);
	};

	/**
	 * Closes a byte stream made here, by its `controller`. Throws when a BYOB
	 * read of wide elements is left with part of one, which has errored the
	 * stream by then.
	 * @param {any} controller
	 */
	const close_byte_stream = (controller) => {
		const streams = load_streams();
		streams.readableByteStreamControllerClose(controller);
		// a BYOB read has no bytes to come, whether it waits still or its reader was
		// released, which leaves its view ahead of whatever the next reader reads into
		if (controller[streams._pendingPullIntos].size > 0) {
			streams.readableByteStreamControllerRespond(controller, 0);
		}
	};

	/**
	 * The stream of `body`'s source, a byte stream, so a BYOB reader works on
	 * it: one chunk of the whole, made when it's first pulled.
	 * @param {Body} body
	 */
	const make_stream = (body) => {
		const streams = load_streams();
		/** @type {any} */
		let controller;
		/** @type {any} */
		const stream = streams.createReadableByteStream(
			(/** @type {any} */ started) => {
				controller = started;
			},
			() => {
				try {
					const bytes = to_bytes(body);
					if (TypedArrayPrototypeGetByteLength(bytes) > 0) {
						streams.readableByteStreamControllerEnqueue(controller, bytes);
					}
					close_byte_stream(controller);
				} catch (error) {
					// does nothing when closing it already errored it
					streams.readableByteStreamControllerError(controller, error);
				} finally {
					// the stream has it all, or never will
					body.source = undefined;
				}
			},
			() => {
				body.source = undefined;
				return PromiseResolve(undefined);
			}
		);
		return stream;
	};

	// A `NATIVE` body, read by the host's functions, which `open_fetched` is
	// handed. Its handle is only ever a field of an `Arriving`, or an argument of
	// theirs, so no program's code sees it.

	/**
	 * What a read gives, a record with no prototype: a chunk in a buffer of its
	 * own, or `done` at the end.
	 * @typedef {{done: boolean, value: Uint8Array}} NativeRead
	 */
	/** @type {(handle: object) => Promise<NativeRead>} */
	let read_next;
	/** What reads all that's left, as one chunk. @type {(handle: object) => Promise<NativeRead>} */
	let read_rest;
	/** @type {(handle: object, reason: unknown) => void} */
	let cancel_native;
	/** Whether a pending read holds the run open. @type {(handle: object, is_held: boolean) => void} */
	let hold_native;

	/** What a `NATIVE` body is read from, which only this script holds. */
	class Arriving {
		/**
		 * @param {object} handle - the host's, on the body
		 * @param {any} signal - what ends it early, its own follower of the one the
		 * fetch was given, or `null`
		 */
		constructor(handle, signal) {
			this.handle = handle;
			this.signal = signal;
			/** Its stream's controller, once it has a stream. @type {any} */
			this.controller = undefined;
			/**
			 * Whether its stream has asked for a chunk, which it then holds or is to
			 * get, so what's left is the stream's to give. It can have with nothing
			 * read, for a reader's `closed`.
			 */
			this.begun = false;
			/**
			 * Whether its stream's pending read of the host's holds the run, as each
			 * does when it's made, or `undefined` with none pending.
			 * @type {boolean | undefined}
			 */
			this.is_held = undefined;
		}
	}
	ObjectSetPrototypeOf(Arriving.prototype, null);

	/**
	 * Why `arriving`'s signal aborted, or `undefined` until it does, which no
	 * reason is.
	 * @param {Arriving} arriving
	 * @returns {unknown}
	 */
	const abort_reason = ({ signal }) =>
		signal === null ? undefined : ReflectApply(signal_reason, signal, []);

	/**
	 * Ends `arriving` when its signal has aborted, for its reason: a pending read
	 * is rejected with it, the source is dropped, and its stream is errored. A
	 * body with no stream yet is left to be read, and that read finds the signal
	 * aborted. Nothing when it hasn't.
	 * @param {Arriving} arriving
	 */
	const heed_abort = (arriving) => {
		const reason = abort_reason(arriving);
		if (reason === undefined) return;
		const { handle, controller } = arriving;
		cancel_native(handle, reason);
		if (controller !== undefined) {
			// does nothing once the stream has closed
			load_streams().readableByteStreamControllerError(controller, reason);
		}
	};

	/**
	 * What reads the body `handle` is on, ended when `signal` aborts, or now when
	 * it has.
	 *
	 * The body holds a follower of `signal`, which `signal` holds weakly, so one
	 * that outlives many fetches keeps no unread body, nor the connection it
	 * comes by. A pending read holds its `Arriving`, and so the follower.
	 * @param {object} handle
	 * @param {object | null} signal
	 */
	const arrive = (handle, signal) => {
		const arriving = new Arriving(handle, signal === null ? null : follow(signal));
		// adds nothing to one that has aborted
		if (signal !== null) addAbortSteps(arriving.signal, () => heed_abort(arriving));
		heed_abort(arriving);
		return arriving;
	};

	const NO_CONSTRUCTOR = ObjectFreeze({ __proto__: null, value: undefined });

	/**
	 * Calls `done` with what `read`, a promise the host just made, gives, or
	 * `fail` with why it gave nothing, and returns the promise of that. It has a
	 * `constructor` of its own first, or `then` would look for one on
	 * `Promise.prototype`, where a program can put a getter.
	 * @param {Promise<NativeRead>} read
	 * @param {(read: NativeRead) => void} done
	 * @param {(error: unknown) => void} [fail]
	 */
	const when_read = (read, done, fail) => {
		ObjectDefineProperty(read, 'constructor', NO_CONSTRUCTOR);
		return PromisePrototypeThen(read, done, fail);
	};

	/**
	 * The stream of `arriving`, a byte stream too, which asks the host for a
	 * chunk only when a reader wants one, or, once a reader's `closed` has been
	 * read and until that reader is released, whenever it has none: so `closed`
	 * settles with no read pending, a chunk held at most. The host's read holds
	 * the run open while something waits on it.
	 * @param {Arriving} arriving
	 */
	const make_native_stream = (arriving) => {
		const streams = load_streams();
		/** @type {any} */
		const stream = streams.createReadableByteStream(
			(/** @type {any} */ controller) => {
				arriving.controller = controller;
			},
			// a pull that rejects errors the stream with why
			() => {
				arriving.begun = arriving.is_held = true;
				return when_read(read_next(arriving.handle), ({ done, value }) => {
					arriving.is_held = undefined;
					if (done) close_byte_stream(arriving.controller);
					else streams.readableByteStreamControllerEnqueue(arriving.controller, value);
				});
			},
			(/** @type {unknown} */ reason) => {
				cancel_native(arriving.handle, reason);
				return PromiseResolve(undefined);
			}
		);
		streams.readableByteStreamWatchWaits(stream, (/** @type {boolean} */ is_waited_on) => {
			// most reads and releases find no read of the host's pending, or it held
			if (arriving.is_held === undefined || is_waited_on === arriving.is_held) return;
			arriving.is_held = is_waited_on;
			hold_native(arriving.handle, is_waited_on);
		});
		heed_abort(arriving);
		return stream;
	};

	/**
	 * Reads the whole of a native `body`, which nothing has read and whose stream
	 * hasn't begun, by one read of the host's and with no stream: calls `done`
	 * with a body of its bytes, or `fail` with why not.
	 * @param {Body} body
	 * @param {(body: Body) => void} done
	 * @param {(error: unknown) => void} fail
	 */
	const read_native = (body, done, fail) => {
		/** @type {Arriving} */
		const arriving = body.source;
		use_up(body);
		const reason = abort_reason(arriving);
		if (reason !== undefined) {
			fail(reason);
			return;
		}
		void when_read(
			read_rest(arriving.handle),
			({ value }) => {
				// no abort has anything to end now. Until then this holds the signal,
				// which the program may have let go of
				arriving.signal = null;
				done(new Body(BYTES, value));
			},
			fail
		);
	};

	/**
	 * The bytes of `chunk`, one an async iterable gave, in a buffer nothing else
	 * holds: a string's as UTF-8, and a copy of a `Uint8Array`'s, since the stream
	 * takes the buffer it's given and the program can go on using its own.
	 * @param {unknown} chunk
	 * @returns {Uint8Array}
	 */
	const chunk_bytes = (chunk) => {
		if (typeof chunk === 'string') return core.encode(chunk);
		if (TypedArrayPrototypeGetSymbolToStringTag(chunk) !== 'Uint8Array') {
			throw new TypeError('Received non-Uint8Array chunk');
		}
		const bytes = /** @type {Uint8Array} */ (chunk);
		// a detached one has none, and can't be copied
		return TypedArrayPrototypeGetByteLength(bytes) === 0 ? NO_BYTES : copy(bytes);
	};

	/**
	 * What an `ITERABLE` body is read from: a program's async iterable, whose
	 * iterator is opened at the first read, or at a cancel before one, so that what
	 * holds something open always hears it's let go of. The iterable's own code is
	 * called as `for await` calls it, and is handed nothing but why it's ended.
	 */
	class Iterated {
		/**
		 * @param {object} iterable
		 * @param {Function} method - its `[Symbol.asyncIterator]`, read once
		 */
		constructor(iterable, method) {
			/** Until the iterator is opened. @type {object | undefined} */
			this.iterable = iterable;
			/** @type {Function | undefined} */
			this.method = method;
			/** From then until it ends. @type {any} */
			this.iterator = undefined;
			/** @type {any} */
			this.next = undefined;
			/** Whether it was cancelled. */
			this.over = false;
			/** Why, for an iterator still being opened. @type {unknown} */
			this.reason = undefined;
		}

		/** Opens the iterator, unless it was opened already. */
		open() {
			const { iterable, method } = this;
			if (method === undefined) return;
			this.iterable = this.method = undefined;
			const iterator = ReflectApply(method, iterable, []);
			if (!is_object(iterator)) {
				throw new TypeError('Result of the Symbol.asyncIterator method is not an object');
			}
			this.iterator = iterator;
			this.next = iterator.next;
		}

		/** Lets go of the iterator, which is done with. */
		let_go() {
			this.iterator = this.next = undefined;
		}

		/**
		 * Hands `controller` the next chunk that has bytes, or closes its stream at
		 * the end. A chunk goes through no promise made here, whose `then` a
		 * program's `Object.prototype.then` would supply. Rejects, which errors the
		 * stream, with whatever the iterable throws, or for a chunk that isn't one,
		 * which ends the iterator too.
		 * @param {any} controller
		 * @returns {Promise<void>}
		 */
		async pull(controller) {
			try {
				this.open();
				// opening it can cancel it, before there's an iterator to end
				if (this.over) {
					void this.drop(this.reason);
					return;
				}
				const { iterator, next } = this;
				for (;;) {
					const result = await ReflectApply(next, iterator, []);
					if (this.over) return;
					if (!is_object(result)) throw new TypeError('Iterator result is not an object');
					if (result.done) {
						close_byte_stream(controller);
						break;
					}
					const { value } = result;
					try {
						const bytes = chunk_bytes(value);
						// a byte stream takes no empty chunk
						if (TypedArrayPrototypeGetByteLength(bytes) === 0) continue;
						load_streams().readableByteStreamControllerEnqueue(controller, bytes);
						return;
					} catch (error) {
						void this.drop(error);
						throw error;
					}
				}
			} catch (error) {
				this.let_go();
				throw error;
			}
			this.let_go();
		}

		/**
		 * Ends the iterator early by its `return`, when it has one, handed `reason`.
		 * @param {unknown} reason
		 * @returns {Promise<void>}
		 */
		async cancel(reason) {
			this.over = true;
			this.reason = reason;
			this.open();
			const { iterator } = this;
			this.let_go();
			// opening it failed
			if (iterator === undefined) return;
			const method = iterator.return;
			if (method === undefined || method === null) return;
			const result = await ReflectApply(method, iterator, [reason]);
			if (!is_object(result)) throw new TypeError('Iterator result is not an object');
		}

		/**
		 * Cancels with no one to hear how it went.
		 * @param {unknown} reason
		 */
		async drop(reason) {
			try {
				await this.cancel(reason);
			} catch {
				// the body fails with `reason`
			}
		}
	}
	ObjectSetPrototypeOf(Iterated.prototype, null);

	/**
	 * The stream of `iterated`, a byte stream too, which asks for a chunk only
	 * when a reader wants one.
	 * @param {Iterated} iterated
	 */
	const make_iterated_stream = (iterated) => {
		/** @type {any} */
		let controller;
		/** @type {any} */
		const stream = load_streams().createReadableByteStream(
			(/** @type {any} */ started) => {
				controller = started;
			},
			() => iterated.pull(controller),
			(/** @type {unknown} */ reason) => iterated.cancel(reason)
		);
		return stream;
	};

	/**
	 * `body`'s stream, made at its first read. One of a body used already is
	 * spent as it's made and reads nothing, so it's made of no source that's read
	 * once, which may be another body's by now.
	 * @param {Body} body
	 */
	const stream_of = (body) => {
		if (body.stream === undefined) {
			const { kind, source, used } = body;
			let stream;
			if (used || !is_read_once(kind)) stream = make_stream(body);
			else if (kind === NATIVE) stream = make_native_stream(source);
			else stream = make_iterated_stream(source);
			streamed.set(stream, body);
			if (body.used) spend(stream);
			body.stream = stream;
		}
		return body.stream;
	};

	// What a read makes of a body with a source, each by its kind.

	/**
	 * @param {Body} body
	 * @returns {string}
	 */
	const to_text = (body) => {
		if (body.kind !== TEXT) {
			return core.decode(body.kind === BLOB ? blob_bytes(body.source) : body.source);
		}
		const text = StringPrototypeToWellFormed(body.source);
		// the one BOM the spec's decode drops
		return StringPrototypeCharCodeAt(text, 0) === 0xfeff ? StringPrototypeSlice(text, 1) : text;
	};

	/**
	 * The body's bytes, a view of the whole of a buffer nothing else holds.
	 * @param {Body} body
	 * @returns {Uint8Array}
	 */
	const to_bytes = (body) => {
		if (body.kind === TEXT) return core.encode(body.source);
		if (body.kind === BLOB) return blob_bytes(body.source);
		return body.shared ? copy(body.source) : body.source;
	};

	/** @param {Body} body */
	const to_array_buffer = (body) => TypedArrayPrototypeGetBuffer(to_bytes(body));

	/**
	 * An iterable of `value` alone, once, whose iteration reads nothing a
	 * program can replace, as an array's would.
	 */
	class Only {
		/** @param {unknown} value */
		constructor(value) {
			this.value = value;
			this.done = false;
		}

		[SymbolIterator]() {
			return this;
		}

		next() {
			const { value, done } = this;
			this.done = true;
			return done ? { value: undefined, done } : { value, done };
		}
	}
	ObjectSetPrototypeOf(Only.prototype, null);

	/** @param {Body} body */
	const to_json = (body) => JSONParse(to_text(body));

	/**
	 * @param {Body} body
	 * @param {string | null} type the `Content-Type` of what holds it
	 */
	const to_blob = (body, type) => {
		const { Blob } = load_file();
		// `Blob` keeps what it's given in a plain array on the way
		return new Blob(new Only(to_bytes(body)), { __proto__: null, type: mime_type(type) });
	};

	/**
	 * The `FormData` `body` is, by `type`, the `Content-Type` of what holds it.
	 * @param {Body} body
	 * @param {string | null} type
	 * @returns {object}
	 */
	const to_form = (body, type) =>
		// a shared source needs no copy, since nothing writes to one, nor does the form
		load_form_data().read(body.kind === BYTES ? body.source : to_bytes(body), type);

	/**
	 * The bytes of a `BLOB`'s source, read at once, so no promise carries them.
	 * @param {object} source
	 * @returns {Uint8Array}
	 */
	const blob_bytes = (source) => {
		const { getParts } = load_file();
		// no prototype, so the host's read of the list never runs a program's accessor
		/** @type {Array<string | Uint8Array>} */
		const parts = ObjectSetPrototypeOf([], null);
		if (!ArrayIsArray(source)) return host.blob_bytes(getParts(source, parts));
		for (let i = 0; i < source.length; i++) {
			const part = source[i];
			if (typeof part === 'string') parts[parts.length] = core.encode(part);
			else getParts(part, parts);
		}
		return host.blob_bytes(parts);
	};

	/**
	 * A reader of `stream` that is its own read request, the streams' own way
	 * to read: each chunk is handed to `chunkSteps`, never through a promise of
	 * `{value, done}`, whose `then` a program's `Object.prototype.then` would
	 * supply and so swap the bytes. That keeps a body what it was sent as; it's
	 * no boundary against the realm's own code.
	 */
	class Read {
		/** @param {any} stream */
		constructor(stream) {
			this.reader = load_streams().acquireReadableStreamDefaultReader(stream);
			this.reading = false;
			this.again = false;
		}

		/**
		 * Asks for the next chunk. One already queued comes before its read
		 * returns, so a read asked for in `chunkSteps` waits for this loop,
		 * never deeper on the stack.
		 */
		read() {
			if (this.reading) {
				this.again = true;
				return;
			}
			const { readableStreamDefaultReaderRead } = load_streams();
			this.reading = true;
			do {
				this.again = false;
				readableStreamDefaultReaderRead(this.reader, this);
			} while (this.again);
			this.reading = false;
		}
	}
	ObjectSetPrototypeOf(Read.prototype, null);

	/** A chunk of a stream, and the one after it. */
	class Chunk {
		/** @param {Body} body */
		constructor(body) {
			this.body = body;
			/** @type {Chunk | undefined} */
			this.next = undefined;
		}
	}
	// or a program's setter on `Object.prototype` would be handed the body
	ObjectSetPrototypeOf(Chunk.prototype, null);

	/**
	 * A read of the whole of `stream`, which calls `done` with a body of its
	 * bytes, or `fail` with why not. Each chunk is copied as it comes, since the
	 * program can write to it after.
	 */
	class WholeRead extends Read {
		/**
		 * @param {any} stream
		 * @param {(body: Body) => void} done
		 * @param {(error: unknown) => void} fail
		 */
		constructor(stream, done, fail) {
			super(stream);
			this.done = done;
			this.fail = fail;
			// a linked list, so an index accessor a program puts on `Array.prototype`
			// is neither handed a chunk nor read for one
			/** @type {Chunk | undefined} */
			this.first = undefined;
			/** @type {Chunk | undefined} */
			this.last = undefined;
			this.length = 0;
		}

		/** @param {unknown} chunk */
		chunkSteps(chunk) {
			try {
				if (TypedArrayPrototypeGetSymbolToStringTag(chunk) !== 'Uint8Array') {
					throw new TypeError('Received non-Uint8Array chunk');
				}
				const bytes = /** @type {Uint8Array} */ (chunk);
				const length = TypedArrayPrototypeGetByteLength(bytes);
				const given = new Chunk(copied_body(bytes, length));
				if (this.last === undefined) this.first = given;
				else this.last.next = given;
				this.last = given;
				this.length += length;
			} catch (error) {
				// the chunk isn't bytes, or doesn't fit in memory
				this.errorSteps(error);
				return;
			}
			this.read();
		}

		closeSteps() {
			const { first, last, done } = this;
			let whole = first?.body;
			try {
				if (whole === undefined || first !== last) {
					const bytes = new Uint8Array(this.length);
					let at = 0;
					for (let chunk = first; chunk !== undefined; chunk = chunk.next) {
						const { source } = chunk.body;
						TypedArrayPrototypeSet(bytes, source, at);
						at += TypedArrayPrototypeGetByteLength(source);
					}
					whole = new Body(BYTES, bytes);
				}
			} catch (error) {
				// they don't fit in memory together
				this.errorSteps(error);
				return;
			}
			done(whole);
		}

		/** @param {unknown} error */
		errorSteps(error) {
			const { fail } = this;
			fail(error);
		}
	}

	/** What lets webidl take a shared chunk, as a `TextDecoderStream` does. */
	const ALLOW_SHARED = ObjectFreeze({ __proto__: null, allowShared: true });

	/**
	 * The chunks of a stream handed on to `controller`'s stream as they are, as
	 * through a `TransformStream` that changes none, whose own parts a program
	 * can replace.
	 */
	class PipedRead extends Read {
		/**
		 * @param {any} stream
		 * @param {any} controller
		 */
		constructor(stream, controller) {
			super(stream);
			this.controller = controller;
			/**
			 * Settles the pull waiting for a chunk. One that none comes for is left
			 * as it is: the stream has ended, and pulls no more.
			 * @type {() => void}
			 */
			this.pulled = () => {};
			/** Whether the source has ended, failed, or been cancelled. */
			this.over = false;
		}

		/** Reads until there's a chunk to hand on, or the stream ends. */
		pull() {
			return new Promise((/** @type {(value: undefined) => void} */ resolve) => {
				this.pulled = () => resolve(undefined);
				this.read();
			});
		}

		/**
		 * Cancels the source for a reader that wants no more, which neither waits
		 * for the source's own cancel nor hears of its failure, as through a pipe.
		 * @param {unknown} reason
		 */
		cancel(reason) {
			if (!this.over) {
				this.over = true;
				const streams = load_streams();
				const release = () => streams.readableStreamReaderGenericRelease(this.reader);
				PromisePrototypeThen(
					streams.readableStreamReaderGenericCancel(this.reader, reason),
					release,
					release
				);
			}
			return PromiseResolve(undefined);
		}

		/**
		 * Unlocks the source once it ends or fails, as a pipe does. One that's
		 * cancelled is unlocked when its own cancel settles.
		 */
		end() {
			if (this.over) return;
			this.over = true;
			load_streams().readableStreamReaderGenericRelease(this.reader);
		}

		/** @param {unknown} chunk */
		chunkSteps(chunk) {
			load_streams().readableStreamDefaultControllerEnqueue(this.controller, chunk);
			this.pulled();
		}

		closeSteps() {
			// does nothing once the stream's reader has cancelled it
			load_streams().readableStreamDefaultControllerClose(this.controller);
			this.end();
		}

		/** @param {unknown} error */
		errorSteps(error) {
			load_streams().readableStreamDefaultControllerError(this.controller, error);
			this.end();
		}
	}

	/**
	 * The text of a stream of bytes, decoded as UTF-8 a chunk at a time, as
	 * through a `TextDecoderStream`.
	 */
	class TextRead extends PipedRead {
		/**
		 * @param {any} stream
		 * @param {any} controller
		 * @param {string} prefix what its errors start with
		 */
		constructor(stream, controller, prefix) {
			super(stream, controller);
			this.prefix = prefix;
			// not fatal, and a byte order mark is dropped
			this.decoder = op_encoding_new_decoder('utf-8', false, false);
		}

		/** @param {unknown} chunk */
		chunkSteps(chunk) {
			let text;
			try {
				const { prefix } = this;
				const given = webidl.converters.BufferSource(chunk, prefix, 'chunk', ALLOW_SHARED);
				// a shared one is copied, since another thread can write to it while
				// it's decoded
				const bytes =
					TypedArrayPrototypeGetSymbolToStringTag(given) === 'Uint8Array' &&
					core.isArrayBuffer(TypedArrayPrototypeGetBuffer(given))
						? given
						: copy_bytes(given).source;
				text = op_encoding_decode(bytes, this.decoder, true);
			} catch (error) {
				// the chunk isn't bytes, or its text is longer than a string can be
				load_streams().readableStreamDefaultControllerError(this.controller, error);
				void this.cancel(error);
				return;
			}
			// a character's first bytes alone are no text yet
			if (text === '') this.read();
			else super.chunkSteps(text);
		}

		closeSteps() {
			const rest = op_encoding_decode(NO_BYTES, this.decoder, false);
			// does nothing once the stream's reader has cancelled it
			if (rest !== '') {
				load_streams().readableStreamDefaultControllerEnqueue(this.controller, rest);
			}
			super.closeSteps();
		}
	}

	/**
	 * A stream of what a `Piped`'s read of `stream` hands its controller.
	 * `stream` is locked and read from now on, a chunk ahead of what's asked for,
	 * as one piped through a transform is.
	 * @param {any} stream
	 * @param {new (stream: any, controller: any, prefix: string) => PipedRead} Piped
	 * @param {string} prefix what a `TextRead`'s errors start with
	 */
	const pipe = (stream, Piped, prefix) => {
		const streams = load_streams();
		/** @type {PipedRead} */
		let read;
		const piped = streams.createReadableStream(
			(/** @type {any} */ controller) => {
				read = new Piped(stream, controller, prefix);
			},
			() => read.pull(),
			(/** @type {unknown} */ reason) => read.cancel(reason)
		);
		streams.readableStreamDisturb(stream);
		return piped;
	};

	// What `Request` and `Response` do alike with the body each holds, `null`
	// for none.

	/** @param {Body | null} body */
	const is_used = (body) => {
		if (body === null) return false;
		if (body.stream === undefined) return body.used;
		return /** @type {boolean} */ (load_streams().isReadableStreamDisturbed(body.stream));
	};

	/**
	 * `body` as two, each read apart from the other: the one its holder keeps,
	 * and the one its clone gets.
	 * @param {Body} body
	 * @returns {[Body, Body]}
	 */
	const fork = (body) => {
		check_usable(body);
		if (body.stream === undefined && !is_read_once(body.kind)) {
			const copied = new Body(body.kind, body.source);
			copied.shared = body.shared = true;
			return [body, copied];
		}
		// each reads its own branch from here, whatever the source was
		const branches = load_streams().readableStreamTee(stream_of(body), true);
		return [stream_body(branches[0]), stream_body(branches[1])];
	};

	/**
	 * Whether `body`, a usable one, is read by its stream alone: it has no other
	 * source, or its stream has asked the host for a chunk.
	 * @param {Body} body
	 */
	const is_streaming = ({ kind, source }) => kind === STREAM || (kind === NATIVE && source.begun);

	/**
	 * What `body` holds moved to a new body, as a request made of another takes
	 * its body: `body` is left used, as reading it whole would leave it.
	 * @param {Body} body
	 * @returns {Body}
	 */
	const take = (body) => {
		check_usable(body);
		if (is_streaming(body)) return stream_body(pipe(body.stream, PipedRead, ''));
		const taken = new Body(body.kind, body.source);
		taken.shared = body.shared;
		use_up(body);
		body.source = undefined;
		return taken;
	};

	/**
	 * What `textStream` returns.
	 * @param {Body | null} body
	 * @param {string} prefix what its errors start with
	 */
	const text_stream = (body, prefix) => {
		if (body === null) {
			const streams = load_streams();
			const nothing = () => PromiseResolve(undefined);
			const empty = streams.createReadableStream(() => {}, nothing, nothing);
			streams.readableStreamClose(empty);
			return empty;
		}
		check_usable(body);
		return pipe(stream_of(body), TextRead, prefix);
	};

	/**
	 * A read of `holder`'s `body`: a promise of what `convert` makes of it,
	 * settled already when the body is in memory, unless `convert` returns a
	 * promise.
	 * @template T
	 * @template {Request | Response} Holder
	 * @param {Holder} holder
	 * @param {Body | null} body
	 * @param {(body: Body, holder: Holder) => T} convert
	 * @returns {Promise<T>}
	 */
	const consume = (holder, body, convert) => {
		try {
			if (body === null) return PromiseResolve(convert(new Body(TEXT, ''), holder));
			check_usable(body);
			if (is_read_once(body.kind)) {
				return new Promise((resolve, reject) => {
					/** @param {Body} read */
					const done = (read) => {
						try {
							resolve(convert(read, holder));
						} catch (error) {
							reject(error);
						}
					};
					if (body.kind === NATIVE && !is_streaming(body)) read_native(body, done, reject);
					else new WholeRead(stream_of(body), done, reject).read();
				});
			}
			use_up(body);
			try {
				return PromiseResolve(convert(body, holder));
			} finally {
				// a holder kept after its body is read keeps none of it
				body.source = undefined;
			}
		} catch (error) {
			return PromiseReject(error);
		}
	};

	/**
	 * @param {Body} body
	 * @param {Response} response
	 */
	const to_response_blob = (body, response) => to_blob(body, content_type_of(response));

	/**
	 * @param {Body} body
	 * @param {Response} response
	 */
	const to_response_form = (body, response) => to_form(body, content_type_of(response));

	/** @param {number} status */
	const is_null_body_status = (status) =>
		status === 101 || status === 103 || status === 204 || status === 205 || status === 304;

	/** @param {number} status */
	const is_ok_status = (status) => status >= 200 && status <= 299;

	/** @param {number} status */
	const is_redirect_status = (status) =>
		status === 301 || status === 302 || status === 303 || status === 307 || status === 308;

	/**
	 * The index of the first character of `text` that a reason phrase, what a
	 * status text is, can't hold, or -1 when it's all one.
	 * @param {string} text
	 */
	const find_bad_reason = (text) => {
		for (let i = 0; i < text.length; i++) {
			const code = StringPrototypeCharCodeAt(text, i);
			if (!(code === 9 || (code >= 32 && code !== 127 && code <= 255))) return i;
		}
		return -1;
	};

	/**
	 * A `ResponseInit`, converted as WebIDL converts it, its members read in
	 * its order, before anything in it is checked.
	 * @typedef {{
	 *   headers: HeaderList | TypeError | undefined,
	 *   status: number,
	 *   status_text: string
	 * }} ResponseInit
	 */

	/**
	 * @param {any} init
	 * @param {string} prefix
	 * @returns {ResponseInit | undefined} `undefined` when no member can be given
	 */
	const read_response_init = (init, prefix) => {
		if (init === undefined || init === null) return undefined;
		if (!is_object(init)) {
			throw new TypeError(`${prefix}: Argument 2 can not be converted to a dictionary`);
		}
		const { headers } = init;
		const list =
			headers === undefined
				? undefined
				: read_init(headers, prefix, "'headers' of 'ResponseInit' (Argument 2)");
		let { status } = init;
		if (status === undefined) status = 200;
		else if (typeof status !== 'number' || !(status >= 200 && status <= 599)) {
			status = webidl.converters['unsigned short'](
				status,
				prefix,
				"'status' of 'ResponseInit' (Argument 2)"
			);
		} else status = MathTrunc(status);
		const { statusText } = init;
		let status_text = '';
		if (statusText !== undefined) {
			status_text =
				typeof statusText === 'string' ? statusText : webidl.converters.DOMString(statusText);
		}
		return { headers: list, status, status_text };
	};

	/** @type {(response: unknown) => boolean} */
	let is_response;
	/**
	 * What `response`'s `Content-Type` headers hold, joined, or `null` for none.
	 * @type {(response: Response) => string | null}
	 */
	let content_type_of;
	/**
	 * The bytes of the module the response `value` holds, for
	 * `WebAssembly.compileStreaming` and `instantiateStreaming`: refused for
	 * what isn't a response, isn't typed `application/wasm`, with no
	 * parameter, or whose status isn't ok, in the order the WebAssembly Web
	 * API has them. They're handed to `compile`, which copies them in the
	 * call, never to a promise, whose `then` a program can replace.
	 * @type {(value: unknown, compile: (bytes: Uint8Array) => Promise<unknown>) => Promise<unknown>}
	 */
	let read_wasm;
	/** @type {(response: Response, init: ResponseInit | undefined, body: Body | null, type: string | null, prefix: string) => void} */
	let initialize;
	/**
	 * The response of what the host fetched, given as it came: the host checked
	 * it, so nothing here does. `list` becomes the headers' own, `body` is a
	 * handle, or `null` for none, and `signal` is the `AbortSignal` that ends its
	 * reads, or `null`.
	 * @type {(status: number, status_text: string, list: HeaderList, body: object | null, signal: object | null, url: string, redirected: boolean) => Response}
	 */
	let make_fetched;

	/**
	 * What the host says of a response it fetched.
	 * @typedef {{url: string, redirected: boolean}} Fetched
	 */

	class Response {
		#status = 200;
		#status_text = '';
		/**
		 * The headers, or until something reads them, when the program gave
		 * none, the `Content-Type` they'd hold, `null` for none.
		 * @type {Headers | string | null}
		 */
		#headers = null;
		/** @type {Body | null} */
		#body = null;
		/**
		 * `null` for a program's own, whatever it was made of: only `make_fetched`
		 * and a clone of what that made set it.
		 * @type {Fetched | null}
		 */
		#fetched = null;

		static {
			is_response = (value) => typeof value === 'object' && value !== null && #body in value;
			content_type_of = (response) => type_in(response.#headers);
			read_wasm = (value, compile) => {
				if (!is_response(value)) {
					throw new TypeError(
						'The "source" argument must be an instance of Response or a Promise resolving to Response'
					);
				}
				const response = /** @type {Response} */ (value);
				const type = content_type_of(response);
				if (type === null || clean_value(StringPrototypeToLowerCase(type)) !== 'application/wasm') {
					throw new TypeError(`WebAssembly response has unsupported MIME type '${type}'`);
				}
				const status = response.#status;
				if (!is_ok_status(status)) {
					throw new TypeError(`WebAssembly response has status code ${status}`);
				}
				return consume(response, response.#body, (body) =>
					compile(body.kind === BYTES ? body.source : to_bytes(body))
				);
			};
			initialize = (response, init, body, type, prefix) => {
				if (init !== undefined) {
					const { headers, status, status_text } = init;
					if (status < 200 || status > 599) {
						throw new RangeError(`${prefix}: the status must be from 200 to 599, not ${status}`);
					}
					const bad = find_bad_reason(status_text);
					if (bad !== -1) {
						throw new TypeError(
							`${prefix}: Invalid status text: ${bad_character(status_text, bad)}`
						);
					}
					if (headers !== undefined && !ArrayIsArray(headers)) throw headers;
					if (body !== null && is_null_body_status(status)) {
						throw new TypeError(`${prefix}: a response with status ${status} can't have a body`);
					}
					response.#status = status;
					response.#status_text = status_text;
					if (headers !== undefined) {
						response.#headers = make_typed_headers(headers, type);
						response.#body = body;
						return;
					}
				}
				response.#headers = type;
				response.#body = body;
			};
			make_fetched = (status, status_text, list, body, signal, url, redirected) => {
				const response = new Response();
				response.#status = status;
				response.#status_text = status_text;
				response.#headers = make_headers(list, true);
				if (body !== null) {
					// what a server sent with a status that has no body is let go of
					if (is_null_body_status(status)) cancel_native(body, undefined);
					else response.#body = new Body(NATIVE, arrive(body, signal));
				}
				response.#fetched = { url, redirected };
				return response;
			};
		}

		/**
		 * @param {unknown} [body]
		 * @param {unknown} [init]
		 */
		constructor(body = null, init = undefined) {
			const prefix = "Failed to construct 'Response'";
			if (body === null) {
				if (init !== undefined) {
					initialize(this, read_response_init(init, prefix), null, null, prefix);
				}
				return;
			}
			// WebIDL converts both arguments before the body's bytes are copied
			let kind = kind_of(body, prefix, 'Argument 1');
			let value = body;
			if (kind === TEXT && typeof body !== 'string') {
				value = to_iterated_or_text(body, prefix);
				if (typeof value !== 'string') kind = ITERABLE;
			}
			const read = read_response_init(init, prefix);
			// as it is once both are converted
			if (kind === FORM) value = form_data_script.write(value);
			initialize(this, read, extract(kind, value, prefix), type_of(kind, value), prefix);
		}

		static error() {
			const response = new Response();
			response.#status = 0;
			response.#headers = make_headers([], true);
			return response;
		}

		/**
		 * @param {unknown} data
		 * @param {unknown} [init]
		 */
		static json(data, init = undefined) {
			const prefix = "Failed to execute 'json' on 'Response'";
			webidl.requiredArguments(arguments.length, 1, prefix);
			const read = read_response_init(init, prefix);
			const text = JSONStringify(data);
			if (text === undefined) {
				throw new TypeError(`${prefix}: the data can't be written as JSON`);
			}
			const response = new Response();
			initialize(response, read, new Body(TEXT, text), 'application/json', prefix);
			return response;
		}

		/**
		 * @param {unknown} url
		 * @param {unknown} [status]
		 */
		static redirect(url, status = 302) {
			const prefix = "Failed to execute 'redirect' on 'Response'";
			webidl.requiredArguments(arguments.length, 1, prefix);
			const given = webidl.converters.USVString(url, prefix, 'Argument 1');
			const code = webidl.converters['unsigned short'](status, prefix, 'Argument 2');
			const location = ReflectApply(url_href, parse_argument(given, prefix), []);
			if (!is_redirect_status(code)) {
				throw new RangeError(
					`${prefix}: the status must be 301, 302, 303, 307, or 308, not ${code}`
				);
			}
			const response = new Response();
			response.#status = code;
			response.#headers = make_headers(['location', 'Location', location], true);
			return response;
		}

		get type() {
			own_response(this);
			if (this.#fetched !== null) return 'basic';
			return this.#status === 0 ? 'error' : 'default';
		}

		get url() {
			own_response(this);
			return this.#fetched === null ? '' : this.#fetched.url;
		}

		get redirected() {
			own_response(this);
			return this.#fetched !== null && this.#fetched.redirected;
		}

		get status() {
			own_response(this);
			return this.#status;
		}

		get ok() {
			own_response(this);
			return is_ok_status(this.#status);
		}

		get statusText() {
			own_response(this);
			return this.#status_text;
		}

		/** @returns {Headers} */
		get headers() {
			own_response(this);
			const headers = this.#headers;
			if (headers !== null && typeof headers !== 'string') return headers;
			return (this.#headers = make_type_header(headers));
		}

		get body() {
			own_response(this);
			return this.#body === null ? null : stream_of(this.#body);
		}

		get bodyUsed() {
			own_response(this);
			return is_used(this.#body);
		}

		clone() {
			own_response(this);
			const response = new Response();
			if (this.#body !== null) {
				// by index, since destructuring runs an array's iterator, which a
				// program can replace
				const bodies = fork(this.#body);
				this.#body = bodies[0];
				response.#body = bodies[1];
			}
			response.#status = this.#status;
			response.#status_text = this.#status_text;
			response.#headers = copy_headers(this.#headers);
			response.#fetched = this.#fetched;
			return response;
		}

		arrayBuffer() {
			return is_response(this) ? consume(this, this.#body, to_array_buffer) : refuse(this);
		}

		blob() {
			return is_response(this) ? consume(this, this.#body, to_response_blob) : refuse(this);
		}

		bytes() {
			return is_response(this) ? consume(this, this.#body, to_bytes) : refuse(this);
		}

		formData() {
			return is_response(this) ? consume(this, this.#body, to_response_form) : refuse(this);
		}

		json() {
			return is_response(this) ? consume(this, this.#body, to_json) : refuse(this);
		}

		text() {
			return is_response(this) ? consume(this, this.#body, to_text) : refuse(this);
		}

		textStream() {
			own_response(this);
			return text_stream(this.#body, "Failed to execute 'textStream' on 'Response'");
		}

		/**
		 * What the console prints: never the body, the URL without its query and
		 * its fragment, and the headers as `Headers` prints them.
		 * @param {(value: unknown, options: unknown) => string} inspect
		 * @param {unknown} options
		 */
		[INSPECT](inspect, options) {
			const evaluate = is_response(this);
			const printed = createFilteredInspectProxy({
				object: this,
				evaluate,
				keys: ['status', 'statusText', 'url', 'bodyUsed', 'headers']
			});
			if (evaluate) load_printing().hide_url_end(printed);
			return inspect(printed, options);
		}
	}
	const ResponsePrototype = Response.prototype;
	configure_interface(Response);

	/**
	 * Throws webidl's `TypeError` for a receiver that is no `Response`.
	 * @param {unknown} receiver
	 */
	const own_response = (receiver) => {
		if (!is_response(receiver)) throw wrong_receiver(receiver, ResponsePrototype, 'Response');
	};

	/**
	 * What a member that returns a promise gives a receiver that is no
	 * `Response`: the error as a rejection, as WebIDL has it.
	 * @param {unknown} receiver
	 * @returns {Promise<never>}
	 */
	const refuse = (receiver) =>
		PromiseReject(wrong_receiver(receiver, ResponsePrototype, 'Response'));

	/** The type of a form's body that can hold files. */
	const MULTIPART = 'multipart/form-data';

	// A body's type: what Fetch's "extract a MIME type" makes of its
	// `Content-Type`, which a blob has serialized. The header, each character of
	// which fits a byte, is read where it stands, from one index to another, and
	// the type written as it's read.

	/**
	 * The index of the first `code` in `text` from `at` on, or `end` for none.
	 * @param {string} text
	 * @param {number} code
	 * @param {number} at
	 * @param {number} end
	 */
	const find_code = (text, code, at, end) => {
		while (at < end && StringPrototypeCharCodeAt(text, at) !== code) at++;
		return at;
	};

	/**
	 * Where the token at `at` ends, `at` itself for none.
	 * @param {string} text
	 * @param {number} at
	 * @param {number} end
	 */
	const token_end = (text, at, end) => {
		while (at < end && is_token_code(StringPrototypeCharCodeAt(text, at))) at++;
		return at;
	};

	/**
	 * The index of the quote that closes the quoted string whose first
	 * character is at `at`, or `end` when none does.
	 * @param {string} text
	 * @param {number} at
	 * @param {number} end
	 */
	const closing_quote = (text, at, end) => {
		for (; at < end; at++) {
			const code = StringPrototypeCharCodeAt(text, at);
			if (code === 34) return at;
			if (code === 92) at++;
		}
		return end;
	};

	/**
	 * The index of the comma that ends the first of `text`'s values from `at`
	 * on, one outside every quoted string, or `text`'s length.
	 * @param {string} text
	 * @param {number} at
	 */
	const value_end = (text, at) => {
		const { length } = text;
		for (; at < length; at++) {
			const code = StringPrototypeCharCodeAt(text, at);
			if (code === 44) return at;
			if (code === 34) at = closing_quote(text, at + 1, length);
		}
		return length;
	};

	/**
	 * A parameter's value as a type is serialized with it, quoted when it's no
	 * token, or `undefined` when it holds what no value can.
	 * @param {string} text
	 * @param {number} at
	 * @param {number} end
	 * @param {boolean} escaped whether a backslash stands for what follows it
	 * @returns {string | undefined}
	 */
	const serialize_value = (text, at, end, escaped) => {
		let value = '';
		let is_token = at < end;
		// what's from here on is still to be added to `value`
		let from = at;
		for (; at < end; at++) {
			let code = StringPrototypeCharCodeAt(text, at);
			if (code === 92 && escaped && at + 1 < end) {
				value += StringPrototypeSlice(text, from, at);
				from = ++at;
				code = StringPrototypeCharCodeAt(text, at);
			}
			if (is_token_code(code)) continue;
			is_token = false;
			if (code === 34 || code === 92) {
				value += `${StringPrototypeSlice(text, from, at)}\\`;
				from = at;
			} else if ((code < 32 && code !== 9) || code === 127) return undefined;
		}
		value += StringPrototypeSlice(text, from, end);
		return is_token ? value : `"${value}"`;
	};

	/**
	 * A MIME type: its essence, its parameters serialized, the values of its
	 * `charset` and its `boundary` as they are among them, `''` for none, and
	 * whether it gives a boundary again, or in the pieces or the encoding of RFC
	 * 2231 (`boundary*`), where parsers differ on which counts.
	 * @typedef {{essence: string, parameters: string, charset: string, boundary: string, has_two_boundaries: boolean}} MimeType
	 */

	/**
	 * The MIME type in `text` from `at` to `end`, or `undefined` when there's no
	 * type there.
	 * @param {string} text
	 * @param {number} at
	 * @param {number} end
	 * @returns {MimeType | undefined}
	 */
	const parse_mime_type = (text, at, end) => {
		at = skip_whitespace(text, at, end);
		end = trimmed_end(text, at, end);
		const slash = token_end(text, at, end);
		if (slash === at || slash === end || StringPrototypeCharCodeAt(text, slash) !== 47) {
			return undefined;
		}
		const essence_end = token_end(text, slash + 1, end);
		if (essence_end === slash + 1) return undefined;
		const essence = StringPrototypeToLowerCase(StringPrototypeSlice(text, at, essence_end));
		at = skip_whitespace(text, essence_end, end);
		if (at < end && StringPrototypeCharCodeAt(text, at) !== 59) return undefined;
		let parameters = '';
		let charset = '';
		let boundary = '';
		let has_two_boundaries = false;
		// the parameters' names, the first of them apart, since most types have
		// one at most
		/** @type {string | undefined} */
		let first;
		/** @type {Set<string> | undefined} */
		let others;
		// each turn starts at a semicolon
		while (at < end) {
			const name_start = skip_whitespace(text, at + 1, end);
			const name_end = token_end(text, name_start, end);
			at = name_end;
			let code = 0;
			for (; at < end; at++) {
				code = StringPrototypeCharCodeAt(text, at);
				if (code === 59 || code === 61) break;
			}
			if (code === 59) continue;
			// a name that's no token is passed over with its value
			const is_name = name_end > name_start && at === name_end;
			at++;
			// what's past the end is another value's
			if (at >= end) break;
			const is_quoted = StringPrototypeCharCodeAt(text, at) === 34;
			const value_start = is_quoted ? at + 1 : at;
			let value_stop;
			if (is_quoted) {
				value_stop = closing_quote(text, value_start, end);
				// what's between the quote and the next semicolon is nothing
				at = find_code(text, 59, value_stop, end);
			} else {
				at = find_code(text, 59, value_start, end);
				value_stop = trimmed_end(text, value_start, at);
				if (value_stop === value_start) continue;
			}
			if (!is_name) continue;
			const name = StringPrototypeToLowerCase(StringPrototypeSlice(text, name_start, name_end));
			// of two with one name, the first counts
			if (name === first || (others !== undefined && others.has(name))) {
				if (name === 'boundary') has_two_boundaries = true;
				continue;
			}
			if (StringPrototypeSlice(name, 0, 9) === 'boundary*') has_two_boundaries = true;
			const value = serialize_value(text, value_start, value_stop, is_quoted);
			if (value === undefined) continue;
			if (first === undefined) first = name;
			else (others ??= new SafeSet()).add(name);
			parameters += `;${name}=${value}`;
			if (name === 'charset') charset = value;
			else if (name === 'boundary') boundary = value;
		}
		return { essence, parameters, charset, boundary, has_two_boundaries };
	};

	/**
	 * The type `text`, a body's `Content-Type`, names, or `undefined` for none:
	 * the last that is one, and when it gives no `charset`, with the one that the
	 * first of the types of its essence just before it gave.
	 * @param {string} text
	 * @returns {MimeType | undefined}
	 */
	const last_mime_type = (text) => {
		// most hold one value, and this finds it sooner than a scan for its end
		const is_one = StringPrototypeIndexOf(text, ',') === -1;
		/** @type {MimeType | undefined} */
		let last;
		let charset = '';
		for (let at = 0; at < text.length; at++) {
			const end = is_one ? text.length : value_end(text, at);
			const parsed = parse_mime_type(text, at, end);
			at = end;
			// `*/*` is a type that names none, so the ones before it stand
			if (parsed === undefined || parsed.essence === '*/*') continue;
			if (parsed.essence !== last?.essence) charset = parsed.charset;
			else if (parsed.charset === '' && charset !== '') parsed.parameters += `;charset=${charset}`;
			last = parsed;
		}
		return last;
	};

	/**
	 * Whether `text`, a `Content-Type`, names a form's type beside another type, or
	 * twice, as two of the header joined do, where parsers differ on which counts.
	 * @param {string} text
	 */
	const is_form_type_mixed = (text) => {
		if (StringPrototypeIndexOf(text, ',') === -1) return false;
		/** @type {string | undefined} */
		let essence;
		for (let at = 0; at < text.length; at++) {
			const end = value_end(text, at);
			const parsed = parse_mime_type(text, at, end);
			at = end;
			if (parsed === undefined) continue;
			// one of these twice is one type, with no parameter that counts
			if (essence !== undefined && (parsed.essence !== essence || essence === MULTIPART))
				return true;
			({ essence } = parsed);
		}
		return false;
	};

	/**
	 * The type `text`, a body's `Content-Type`, names, serialized, `''` for none.
	 * @param {string | null} text
	 * @returns {string}
	 */
	const mime_type = (text) => {
		const type = text === null ? undefined : last_mime_type(text);
		return type === undefined ? '' : `${type.essence}${type.parameters}`;
	};

	// Requests.

	/**
	 * The init's member `name`, `value`, when it's one of `allowed`, the values of
	 * the enumeration `type`. The error of one that isn't doesn't print it: a URL
	 * given as `redirect` or a password as `credentials` is a likely mistake.
	 * @param {unknown} value
	 * @param {string} name
	 * @param {string} type
	 * @param {Array<string>} allowed
	 * @param {string} prefix
	 * @returns {string}
	 */
	const read_enum = (value, name, type, allowed, prefix) => {
		const text = webidl.converters.DOMString(value);
		for (let i = 0; i < allowed.length; i++) if (allowed[i] === text) return text;
		throw new TypeError(
			`${prefix}: '${name}' of 'RequestInit' (Argument 2) is not a valid ${type}`
		);
	};

	const CACHES = ['default', 'no-store', 'reload', 'no-cache', 'force-cache', 'only-if-cached'];
	const CREDENTIALS = ['omit', 'same-origin', 'include'];
	const DUPLEXES = ['half'];
	const MODES = ['navigate', 'same-origin', 'no-cors', 'cors'];
	const PRIORITIES = ['high', 'low', 'auto'];
	const REDIRECTS = ['follow', 'error', 'manual'];
	const REFERRER_POLICIES = [
		'',
		'no-referrer',
		'no-referrer-when-downgrade',
		'same-origin',
		'origin',
		'strict-origin',
		'origin-when-cross-origin',
		'strict-origin-when-cross-origin',
		'unsafe-url'
	];

	/** The kind of no body, beside those of `Body`. */
	const NO_BODY = -1;

	/**
	 * A `RequestInit`, converted as WebIDL converts it, before anything in it
	 * is checked; `undefined` for a member left out. Those that change nothing
	 * once they're converted are left out of it, and `is_empty` is whether no
	 * member was given, one of those included.
	 * @typedef {{
	 *   kind: number,
	 *   value: any,
	 *   cache: string | undefined,
	 *   duplex: string | undefined,
	 *   headers: HeaderList | TypeError | undefined,
	 *   integrity: string | undefined,
	 *   method: string | undefined,
	 *   mode: string | undefined,
	 *   redirect: string | undefined,
	 *   referrer: string | undefined,
	 *   referrer_policy: string | undefined,
	 *   signal: object | null | undefined,
	 *   window: unknown,
	 *   is_empty: boolean
	 * }} RequestInit
	 */

	/**
	 * `init`'s members, each read once, in WebIDL's order, which is their names'.
	 * @param {any} init
	 * @param {string} prefix
	 * @returns {RequestInit | undefined} `undefined` when no member can be given
	 */
	const read_request_init = (init, prefix) => {
		if (init === undefined || init === null) return undefined;
		if (!is_object(init)) {
			throw new TypeError(`${prefix}: Argument 2 can not be converted to a dictionary`);
		}
		const { converters } = webidl;
		let kind = NO_BODY;
		let value = init.body;
		if (value !== undefined && value !== null) {
			kind = kind_of(value, prefix, "'body' of 'RequestInit' (Argument 2)");
			if (kind === TEXT && typeof value !== 'string') {
				value = to_iterated_or_text(value, prefix);
				if (typeof value !== 'string') kind = ITERABLE;
			}
		}
		let { cache } = init;
		if (cache !== undefined) cache = read_enum(cache, 'cache', 'RequestCache', CACHES, prefix);
		const { credentials } = init;
		if (credentials !== undefined) {
			read_enum(credentials, 'credentials', 'RequestCredentials', CREDENTIALS, prefix);
		}
		let { duplex } = init;
		if (duplex !== undefined)
			duplex = read_enum(duplex, 'duplex', 'RequestDuplex', DUPLEXES, prefix);
		// the web's requests have a `duplex` of `half` for an init to give
		else if (is_request(init)) duplex = 'half';
		const { headers } = init;
		const list =
			headers === undefined
				? undefined
				: read_init(headers, prefix, "'headers' of 'RequestInit' (Argument 2)");
		let { integrity } = init;
		if (integrity !== undefined) integrity = converters.DOMString(integrity);
		// any value converts to a boolean, so it's only read
		const { keepalive } = init;
		let { method } = init;
		if (method !== undefined) {
			method = converters.ByteString(method, prefix, "'method' of 'RequestInit' (Argument 2)");
		}
		let { mode } = init;
		if (mode !== undefined) mode = read_enum(mode, 'mode', 'RequestMode', MODES, prefix);
		const { priority } = init;
		if (priority !== undefined)
			read_enum(priority, 'priority', 'RequestPriority', PRIORITIES, prefix);
		let { redirect } = init;
		if (redirect !== undefined) {
			redirect = read_enum(redirect, 'redirect', 'RequestRedirect', REDIRECTS, prefix);
		}
		let { referrer } = init;
		if (referrer !== undefined) referrer = converters.DOMString(referrer);
		let { referrerPolicy: referrer_policy } = init;
		if (referrer_policy !== undefined) {
			referrer_policy = read_enum(
				referrer_policy,
				'referrerPolicy',
				'ReferrerPolicy',
				REFERRER_POLICIES,
				prefix
			);
		}
		const { signal } = init;
		if (signal !== undefined && signal !== null && !is_signal(signal)) {
			throw webidl.makeException(
				TypeError,
				'is not of type AbortSignal',
				prefix,
				"'signal' of 'RequestInit' (Argument 2)"
			);
		}
		const { window } = init;
		return {
			kind,
			value,
			cache,
			duplex,
			headers: list,
			integrity,
			method,
			mode,
			redirect,
			referrer,
			referrer_policy,
			signal,
			window,
			is_empty:
				value === undefined &&
				cache === undefined &&
				credentials === undefined &&
				duplex === undefined &&
				headers === undefined &&
				integrity === undefined &&
				keepalive === undefined &&
				method === undefined &&
				mode === undefined &&
				priority === undefined &&
				redirect === undefined &&
				referrer === undefined &&
				referrer_policy === undefined &&
				signal === undefined &&
				window === undefined
		};
	};

	/**
	 * Whether `value` is an `AbortSignal`, and not only an object that inherits
	 * from one, which its abort would never reach.
	 * @param {unknown} value
	 */
	const is_signal = (value) =>
		is_object(value) &&
		ObjectHasOwn(/** @type {object} */ (value), webidl.brand) &&
		ObjectPrototypeIsPrototypeOf(AbortSignalPrototype, value);

	/**
	 * Throws for what the web refuses of the members a request here doesn't
	 * keep, and for the values that ask for a check nothing here makes, which
	 * ignoring them would skip in silence.
	 * @param {RequestInit} init
	 * @param {string} prefix
	 */
	const check_unsupported = (init, prefix) => {
		const { cache, integrity, mode, window } = init;
		if (window !== undefined && window !== null) {
			throw new TypeError(`${prefix}: 'window' can only be null`);
		}
		if (mode === 'navigate') throw new TypeError(`${prefix}: mode 'navigate' isn't allowed`);
		if (mode === 'same-origin') {
			throw new TypeError(
				`${prefix}: mode 'same-origin' isn't supported: the request's origin would go unchecked`
			);
		}
		if (cache === 'only-if-cached') {
			throw new TypeError(
				`${prefix}: cache 'only-if-cached' isn't supported: the request would go to the network`
			);
		}
		if (integrity !== undefined && integrity !== '') {
			throw new TypeError(
				`${prefix}: 'integrity' isn't supported: the response would go unchecked`
			);
		}
	};

	/**
	 * `method` as a request holds it: one of the six the spec normalizes in
	 * upper case, and any other as it is.
	 * @param {string} method
	 * @param {string} prefix
	 * @returns {string}
	 */
	const read_method = (method, prefix) => {
		if (method === 'GET' || method === 'POST') return method;
		const lower = lower_name(method);
		switch (lower) {
			case undefined:
				throw new TypeError(`${prefix}: Invalid method: ${token_fault(method)}`);
			case 'connect':
			case 'trace':
			case 'track':
				throw new TypeError(
					`${prefix}: the method ${StringPrototypeToUpperCase(lower)} isn't allowed`
				);
			case 'delete':
			case 'get':
			case 'head':
			case 'options':
			case 'post':
			case 'put':
				return StringPrototypeToUpperCase(lower);
			default:
				return method;
		}
	};

	/**
	 * `url` parsed, or `undefined` when it isn't an absolute URL.
	 * @param {string} url
	 * @returns {any}
	 */
	const parse_url = (url) => {
		try {
			return new URL(url);
		} catch (error) {
			// no stack left to parse it with
			if (!ObjectPrototypeIsPrototypeOf(TypeErrorPrototype, error)) throw error;
			return undefined;
		}
	};

	/**
	 * `url`, a member's first argument, parsed. The error prints none of it, nor
	 * has a cause that would, since its query, its path, and its credentials can
	 * each hold a secret.
	 * @param {string} url
	 * @param {string} prefix
	 * @returns {any}
	 */
	const parse_argument = (url, prefix) => {
		const parsed = parse_url(url);
		if (parsed !== undefined) return parsed;
		let is_relative = true;
		try {
			new URL(url, 'http://base.invalid/');
		} catch {
			is_relative = false;
		}
		throw new TypeError(
			`${prefix}: Argument 1 is not ${is_relative ? 'an absolute' : 'a valid'} URL`
		);
	};

	/**
	 * `url`, absolute, serialized. The errors print none of it.
	 * @param {string} url
	 * @param {string | undefined} prefix - `undefined` for a fetch's own URL,
	 * whose errors are its own
	 * @returns {string}
	 */
	const read_url = (url, prefix) => {
		const parsed = prefix === undefined ? parse_url(url) : parse_argument(url, prefix);
		if (parsed === undefined) throw new TypeError('a request has an invalid URL');
		/** @type {string} */
		const href = ReflectApply(url_href, parsed, []);
		if (
			StringPrototypeIndexOf(href, '@') !== -1 &&
			(ReflectApply(url_username, parsed, []) !== '' ||
				ReflectApply(url_password, parsed, []) !== '')
		) {
			throw new TypeError(
				prefix === undefined
					? "a request's URL holds credentials"
					: `${prefix}: the URL has a username or a password, which isn't allowed`
			);
		}
		return href;
	};

	/**
	 * A new signal that aborts when `signal` does, with its reason. It's made
	 * when a request is given `signal`, never at a later read: a program can
	 * tell by the order the listeners of two requests' signals run in, and by a
	 * listener added while `signal`'s own run.
	 * @param {object} signal
	 * @returns {object}
	 */
	const follow = (signal) => followAbortSignals([signal]);

	/** What makes a request with nothing in it, to be filled. */
	const BLANK = ObjectFreeze({ __proto__: null });

	const REQUEST_PREFIX = "Failed to construct 'Request'";

	/** @type {(value: unknown) => boolean} */
	let is_request;
	/** @type {(request: Request) => string | null} */
	let request_type_of;
	/** @type {(input: unknown, init: unknown, id: number) => Asked} */
	let ask;

	/**
	 * @param {Body} body
	 * @param {Request} request
	 */
	const to_request_blob = (body, request) => to_blob(body, request_type_of(request));

	/**
	 * @param {Body} body
	 * @param {Request} request
	 */
	const to_request_form = (body, request) => to_form(body, request_type_of(request));

	class Request {
		#method = 'GET';
		#url = '';
		#redirect = 'follow';
		/** What a fetch of it sends for the caches on its way. */
		#cache = 'default';
		/** The URL it's made from, whole, or `''` for none, for a fetch alone too. */
		#referrer = '';
		/** How much of that a fetch sends where, or `''` for the default. */
		#referrer_policy = '';
		/**
		 * The headers, as a `Response` holds its own.
		 * @type {Headers | string | null}
		 */
		#headers = null;
		/** @type {Body | null} */
		#body = null;
		/**
		 * The signal, or until something reads it, when it follows no other and
		 * so never aborts, `undefined`.
		 * @type {object | undefined}
		 */
		#signal = undefined;

		static {
			is_request = (value) => typeof value === 'object' && value !== null && #body in value;
			request_type_of = (request) => type_in(request.#headers);
			ask = (input, init, id) => {
				const request = new Request(BLANK);
				const is_taken = request.#fill(input, init, true);
				const headers = request.#headers;
				const body = request.#body;
				const signal = request.#signal;
				return [
					request.#method,
					request.#url,
					request.#redirect,
					request.#cache,
					request.#referrer,
					request.#referrer_policy,
					list_of(
						headers === null || typeof headers === 'string' ? make_type_header(headers) : headers
					),
					body === null ? null : to_sent(body, id, is_taken),
					signal ?? null
				];
			};
		}

		/**
		 * @param {unknown} input
		 * @param {unknown} [init]
		 */
		constructor(input, init = undefined) {
			if (input === BLANK) return;
			webidl.requiredArguments(arguments.length, 1, REQUEST_PREFIX);
			this.#fill(input, init, false);
		}

		/**
		 * Makes this blank request the one of `input` and `init`.
		 * @param {unknown} input
		 * @param {unknown} init
		 * @param {boolean} is_fetch - whether it's a fetch's own, which refuses a
		 * URL and a `referrer` in its own words
		 * @returns {boolean} whether its body is one taken from the `Request` `input` is
		 */
		#fill(input, init, is_fetch) {
			const prefix = REQUEST_PREFIX;
			// WebIDL converts both arguments before anything in either is checked
			const from = is_request(input) ? /** @type {Request} */ (input) : undefined;
			const url = from === undefined ? webidl.converters.USVString(input) : from.#url;
			const read = read_request_init(init, prefix);
			this.#url = from === undefined ? read_url(url, is_fetch ? undefined : prefix) : url;
			if (from !== undefined) {
				this.#method = from.#method;
				this.#redirect = from.#redirect;
				this.#cache = from.#cache;
				if (read === undefined || read.is_empty) {
					this.#referrer = from.#referrer;
					this.#referrer_policy = from.#referrer_policy;
				}
			}
			let signal = from === undefined ? undefined : from.#signal;
			/** @type {HeaderList | undefined} */
			let headers;
			/** @type {string | null} */
			let type = null;
			/** @type {Body | null} */
			let body = null;
			if (read !== undefined) {
				const { referrer, referrer_policy } = read;
				if (referrer !== undefined && referrer !== '') {
					const parsed = parse_url(referrer);
					if (parsed === undefined) {
						throw new TypeError(
							is_fetch
								? "a request's referrer is an invalid URL"
								: `${prefix}: 'referrer' is not an absolute URL`
						);
					}
					this.#referrer = ReflectApply(url_href, parsed, []);
				}
				if (referrer_policy !== undefined) this.#referrer_policy = referrer_policy;
				check_unsupported(read, prefix);
				if (read.cache !== undefined) this.#cache = read.cache;
				if (read.method !== undefined) this.#method = read_method(read.method, prefix);
				if (read.redirect !== undefined) this.#redirect = read.redirect;
				if (read.signal !== undefined) signal = read.signal ?? undefined;
				if (read.headers !== undefined) {
					if (!ArrayIsArray(read.headers)) throw read.headers;
					({ headers } = read);
				}
			}
			const kind = read === undefined ? NO_BODY : read.kind;
			const taken = from === undefined ? null : from.#body;
			if (
				(kind !== NO_BODY || taken !== null) &&
				(this.#method === 'GET' || this.#method === 'HEAD')
			) {
				throw new TypeError(`${prefix}: a request with method ${this.#method} can't have a body`);
			}
			if (read !== undefined && kind !== NO_BODY) {
				const value = kind === FORM ? form_data_script.write(read.value) : read.value;
				body = extract(kind, value, prefix);
				type = type_of(kind, value);
				if ((kind === STREAM || kind === ITERABLE) && read.duplex === undefined) {
					throw new TypeError(`${prefix}: a body that is a stream needs 'duplex' to be 'half'`);
				}
			} else if (taken !== null) {
				// the last thing that throws, so a refused request takes no body
				body = take(taken);
			}
			this.#body = body;
			const held = from === undefined ? null : from.#headers;
			if (headers === undefined && held !== null && typeof held !== 'string') {
				headers = copy_list(/** @type {HeaderList} */ (list_of(held)));
			}
			this.#headers = headers === undefined ? (held ?? type) : make_typed_headers(headers, type);
			if (signal !== undefined) this.#signal = follow(signal);
			return taken !== null && kind === NO_BODY;
		}

		get method() {
			own_request(this);
			return this.#method;
		}

		get url() {
			own_request(this);
			return this.#url;
		}

		/** @returns {Headers} */
		get headers() {
			own_request(this);
			const headers = this.#headers;
			if (headers !== null && typeof headers !== 'string') return headers;
			return (this.#headers = make_type_header(headers));
		}

		get redirect() {
			own_request(this);
			return this.#redirect;
		}

		/** @returns {object} */
		get signal() {
			own_request(this);
			return (this.#signal ??= newSignal());
		}

		get body() {
			own_request(this);
			return this.#body === null ? null : stream_of(this.#body);
		}

		get bodyUsed() {
			own_request(this);
			return is_used(this.#body);
		}

		clone() {
			own_request(this);
			const request = new Request(BLANK);
			if (this.#body !== null) {
				// by index, as in a response's
				const bodies = fork(this.#body);
				this.#body = bodies[0];
				request.#body = bodies[1];
			}
			request.#method = this.#method;
			request.#url = this.#url;
			request.#redirect = this.#redirect;
			request.#cache = this.#cache;
			request.#referrer = this.#referrer;
			request.#referrer_policy = this.#referrer_policy;
			request.#headers = copy_headers(this.#headers);
			if (this.#signal !== undefined) request.#signal = follow(this.#signal);
			return request;
		}

		arrayBuffer() {
			return is_request(this) ? consume(this, this.#body, to_array_buffer) : refuse_request(this);
		}

		blob() {
			return is_request(this) ? consume(this, this.#body, to_request_blob) : refuse_request(this);
		}

		bytes() {
			return is_request(this) ? consume(this, this.#body, to_bytes) : refuse_request(this);
		}

		formData() {
			return is_request(this) ? consume(this, this.#body, to_request_form) : refuse_request(this);
		}

		json() {
			return is_request(this) ? consume(this, this.#body, to_json) : refuse_request(this);
		}

		text() {
			return is_request(this) ? consume(this, this.#body, to_text) : refuse_request(this);
		}

		textStream() {
			own_request(this);
			return text_stream(this.#body, "Failed to execute 'textStream' on 'Request'");
		}

		/**
		 * What the console prints: never the body, the URL without its query and
		 * its fragment, and the headers as `Headers` prints them.
		 * @param {(value: unknown, options: unknown) => string} inspect
		 * @param {unknown} options
		 */
		[INSPECT](inspect, options) {
			const evaluate = is_request(this);
			const printed = createFilteredInspectProxy({
				object: this,
				evaluate,
				keys: ['method', 'url', 'bodyUsed', 'headers']
			});
			if (evaluate) load_printing().hide_url_end(printed);
			return inspect(printed, options);
		}
	}
	const RequestPrototype = Request.prototype;
	configure_interface(Request);

	/**
	 * Throws webidl's `TypeError` for a receiver that is no `Request`.
	 * @param {unknown} receiver
	 */
	const own_request = (receiver) => {
		if (!is_request(receiver)) throw wrong_receiver(receiver, RequestPrototype, 'Request');
	};

	/**
	 * What a member that returns a promise gives a receiver that is no
	 * `Request`: the error as a rejection, as WebIDL has it.
	 * @param {unknown} receiver
	 * @returns {Promise<never>}
	 */
	const refuse_request = (receiver) =>
		PromiseReject(wrong_receiver(receiver, RequestPrototype, 'Request'));

	// What a fetch asks for, and how the host reads it.

	/** @type {(id: number, reason: unknown) => void} */
	let end_fetch;
	/** @type {(id: number, chunk: Uint8Array | undefined) => void} */
	let give_chunk;
	/** @type {(id: number, error: unknown) => void} */
	let fail_upload;

	/**
	 * The body of fetch `id` that is a stream, read a chunk at a time as the host
	 * asks, each handed to it as it comes, and the stream's end or its error.
	 */
	class Upload extends Read {
		/**
		 * @param {any} stream
		 * @param {number} id
		 * @param {boolean} is_taken - whether the stream was a `Request`'s, so no
		 * program holds it
		 */
		constructor(stream, id, is_taken) {
			super(stream);
			this.id = id;
			this.is_taken = is_taken;
			/** Whether the stream has ended, failed, or been cancelled. */
			this.over = false;
		}

		/**
		 * Cancels the stream, which the host wants no more of, for `reason`, and
		 * unlocks it when that settles, heard by no one.
		 * @param {unknown} reason
		 */
		stop(reason) {
			if (this.over) return;
			this.over = true;
			const streams = load_streams();
			const release = () => streams.readableStreamReaderGenericRelease(this.reader);
			PromisePrototypeThen(
				streams.readableStreamReaderGenericCancel(this.reader, reason),
				release,
				release
			);
		}

		/**
		 * Unlocks the stream, of which nothing was read, for its program to use, or
		 * cancels one no program can use.
		 */
		release() {
			if (this.is_taken) {
				this.stop(undefined);
				return;
			}
			this.over = true;
			load_streams().readableStreamReaderGenericRelease(this.reader);
		}

		/** @param {unknown} chunk */
		chunkSteps(chunk) {
			try {
				if (TypedArrayPrototypeGetSymbolToStringTag(chunk) !== 'Uint8Array') {
					throw new TypeError('Received non-Uint8Array chunk');
				}
				give_chunk(this.id, /** @type {Uint8Array} */ (chunk));
			} catch (error) {
				// the chunk isn't bytes, or doesn't fit in memory
				fail_upload(this.id, error);
				this.stop(error);
			}
		}

		closeSteps() {
			this.over = true;
			give_chunk(this.id, undefined);
		}

		/** @param {unknown} error */
		errorSteps(error) {
			this.over = true;
			fail_upload(this.id, error);
		}
	}

	/**
	 * What the host sends of `body`, fetch `id`'s own: its bytes, which it copies
	 * and can send again, or what reads them where they come from a stream.
	 * @param {Body} body
	 * @param {number} id
	 * @param {boolean} is_taken - as an `Upload` has it
	 */
	const to_sent = (body, id, is_taken) => {
		if (is_read_once(body.kind)) {
			return new Upload(stream_of(body), id, is_taken);
		}
		const bytes = to_bytes(body);
		use_up(body);
		return bytes;
	};

	/**
	 * What a fetch asks for: the method, the URL, the `redirect` mode, the `cache`
	 * mode, the referrer and its policy, the headers as a flat list of each one's
	 * name in lower case, name as given, and value, what `to_sent` gives of the
	 * body, and the signal, a follower of the caller's that no one else holds.
	 * @typedef {[
	 *   string, string, string, string, string, string, HeaderList | undefined,
	 *   Uint8Array | Upload | null, object | null
	 * ]} Asked
	 */

	/**
	 * Has fetch `id` ended when `signal` aborts, with its reason, or returns the
	 * reason when it has, which is never `undefined`.
	 * @param {any} signal
	 * @param {number} id
	 */
	const heed = (signal, id) => {
		const reason = ReflectApply(signal_reason, signal, []);
		if (reason === undefined) {
			addAbortSteps(signal, () => end_fetch(id, ReflectApply(signal_reason, signal, [])));
		}
		return reason;
	};

	/**
	 * Takes what the signal of a watch or a `spawn` call calls, and returns what
	 * the host calls: a follower of a signal, `undefined` for anything else, and
	 * what has the follower of a number call it when it aborts, or returns its
	 * reason when it has. It's called once, before the first such signal
	 * (`host/abort.rs`).
	 * @param {(number: number) => void} end
	 */
	const open_signal = (end) => [
		(/** @type {any} */ signal) => (is_signal(signal) ? follow(signal) : undefined),
		(/** @type {any} */ signal, /** @type {number} */ number) => {
			const reason = ReflectApply(signal_reason, signal, []);
			if (reason === undefined) addAbortSteps(signal, () => end(number));
			return reason;
		}
	];

	/** @param {Upload} upload */
	const pull_upload = (upload) => upload.read();

	/**
	 * @param {Upload} upload
	 * @param {unknown} reason
	 */
	const stop_upload = (upload, reason) => upload.stop(reason);

	/** @param {Upload} upload */
	const release_upload = (upload) => upload.release();

	/**
	 * Takes what a fetch's signal and its body's stream call, and returns what the
	 * host calls: it's called once, before the run's first fetch
	 * (`host/net/client.rs`), and no program's code is handed any of it.
	 * @param {typeof end_fetch} end
	 * @param {typeof give_chunk} give
	 * @param {typeof fail_upload} fail
	 */
	const open_fetch = (end, give, fail) => {
		end_fetch = end;
		give_chunk = give;
		fail_upload = fail;
		return [ask, heed, pull_upload, stop_upload, release_upload];
	};

	/**
	 * Whether `value` is of one of the three classes, none of which has a
	 * structured clone, and not only an object with a prototype of theirs.
	 * @param {unknown} value
	 */
	const is_uncloneable = (value) =>
		list_of(value) !== undefined || is_request(value) || is_response(value);

	/**
	 * Takes what reads, cancels, and holds a native body, and returns `make_fetched`: the
	 * host calls it once, before the first response it makes (`host/fetched.rs`),
	 * and no program's code is handed it or what it returns.
	 * @param {typeof read_next} next
	 * @param {typeof read_rest} rest
	 * @param {typeof cancel_native} cancel
	 * @param {typeof hold_native} hold
	 */
	const open_fetched = (next, rest, cancel, hold) => {
		read_next = next;
		read_rest = rest;
		cancel_native = cancel;
		hold_native = hold;
		return make_fetched;
	};

	return {
		Headers,
		Request,
		Response,
		is_uncloneable,
		open_fetch,
		open_fetched,
		open_signal,
		table_data,
		read_wasm,
		// what `FormData`'s script shares
		INSPECT,
		Only,
		configure_interface,
		configure_iterator,
		is_blob,
		is_form_type_mixed,
		last_mime_type,
		load_file,
		printed_name,
		wrong_receiver
	};
})();
