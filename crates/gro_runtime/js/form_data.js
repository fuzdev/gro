// `FormData`, gro's own, written from the XHR and HTML specs. It holds data
// and reaches nothing. One script, loaded at a run's first use of the name
// (`bootstrap.js`'s lazy groups), which loads the fetch classes' for what
// they share; that one never loads this one, so a run that uses only a
// `Response` pays for none of it. A form given as a body is written out once,
// by `write`, as the body is made.
//
// A form's list is a private field, an array with no prototype, so no accessor
// or method a program puts on a prototype is read or called while a form is
// written, nor does one see an entry kept.
//
// Where gro differs from the spec, on purpose:
//
// - There are no HTML forms, so the constructor takes no `form`, and ignores a
//   `submitter` given with none.
//
// This file must stay 7-bit ASCII: the build fails otherwise.

(function () {
	const { core, host, primordials } = __bootstrap;
	const {
		ArrayIteratorPrototype,
		ArrayPrototypePush,
		DateNow,
		ObjectDefineProperty,
		ObjectFreeze,
		ObjectGetOwnPropertySymbols,
		ObjectGetPrototypeOf,
		ObjectPrototypeIsPrototypeOf,
		ObjectSetPrototypeOf,
		ReflectApply,
		StringPrototypeCharCodeAt,
		StringPrototypeIndexOf,
		StringPrototypeSlice,
		StringPrototypeToLowerCase,
		SymbolIterator,
		TypeError,
		Uint8Array
	} = primordials;

	const webidl = core.loadExtScript('ext:deno_webidl/00_webidl.js');
	const {
		INSPECT,
		REDACTED,
		configure_interface,
		configure_iterator,
		is_blob,
		load_file,
		printed_name,
		table_of,
		wrong_receiver
	} = core.loadExtScript('ext:gro/fetch_classes.js');

	/**
	 * A form's entries, flat: each one's name, then its value, a string or a
	 * `File`. Every string is well-formed.
	 * @typedef {Array<any>} EntryList
	 */

	/** @returns {EntryList} */
	const empty_list = () => ObjectSetPrototypeOf([], null);

	// Entries.

	/** A list of no parts for a new blob, no array, whose iterator a program can replace. */
	const NO_PARTS = ObjectFreeze({
		__proto__: null,
		[SymbolIterator]: () => ({ __proto__: null, next: () => ({ __proto__: null, done: true }) })
	});

	/**
	 * The keys `Blob` keeps a blob's own state under, its parts, size, and type
	 * among them, once a file is made of one.
	 * @type {Array<symbol> | undefined}
	 */
	let blob_fields;

	/**
	 * A new `File` named `name` that is `blob`, sharing its bytes: made of no
	 * parts and given the blob's own state, since `Blob`'s constructor asks a part
	 * for its size by a getter a program can replace.
	 * @param {any} blob
	 * @param {string} name
	 * @param {number} last_modified
	 */
	const named_file = (blob, name, last_modified) => {
		const { Blob, File } = load_file();
		blob_fields ??= ObjectGetOwnPropertySymbols(new Blob(NO_PARTS));
		// every member: webidl reads one left out through `Object.prototype`
		const file = new File(NO_PARTS, name, {
			__proto__: null,
			type: '',
			endings: 'transparent',
			lastModified: last_modified
		});
		for (let i = 0; i < blob_fields.length; i++) {
			const field = /** @type {symbol} */ (blob_fields[i]);
			ObjectDefineProperty(
				file,
				field,
				/** @type {any} */ ({ __proto__: null, value: blob[field] })
			);
		}
		return file;
	};

	/**
	 * The value of a new entry, HTML's "create an entry": a string, or a `File`,
	 * which is `value` itself when it's one and no `filename` is given.
	 * @param {unknown} value
	 * @param {unknown} filename
	 * @param {number} count how many arguments the member was given
	 * @param {string} prefix
	 */
	const to_entry_value = (value, filename, count, prefix) => {
		// what only inherits from a blob is none, as for a body
		if (!is_blob(value)) {
			// WebIDL picks the overload that takes a blob by the third argument
			if (count > 2) {
				throw new TypeError(`${prefix}: Argument 2 is not a Blob, which a filename needs`);
			}
			return webidl.converters.USVString(value, prefix, 'Argument 2');
		}
		const is_file = ObjectPrototypeIsPrototypeOf(load_file().FilePrototype, value);
		const is_named = filename !== undefined;
		if (is_file && !is_named) return value;
		const name = is_named ? webidl.converters.USVString(filename, prefix, 'Argument 3') : 'blob';
		return named_file(
			value,
			name,
			is_file ? ReflectApply(core.file_last_modified, value, []) : DateNow()
		);
	};

	/**
	 * A member's one argument, an entry's name.
	 * @param {unknown} name
	 * @param {number} count how many arguments the member was given
	 * @param {string} prefix
	 * @returns {string}
	 */
	const name_argument = (name, count, prefix) => {
		webidl.requiredArguments(count, 1, prefix);
		return webidl.converters.USVString(name, prefix, 'Argument 1');
	};

	/**
	 * Removes each of `list`'s entries named `name` from the index `from` on.
	 * @param {EntryList} list
	 * @param {string} name
	 * @param {number} from
	 */
	const remove = (list, name, from) => {
		let to = from;
		for (let i = from; i < list.length; i += 2) {
			if (list[i] === name) continue;
			list[to] = list[i];
			list[to + 1] = list[i + 1];
			to += 2;
		}
		list.length = to;
	};

	// Printing.

	/** What a hidden entry's name has in it, each in lower case. */
	const HIDDEN = [
		'password',
		'passwd',
		'passphrase',
		'secret',
		'token',
		'authorization',
		'cookie',
		'api-key',
		'api_key',
		'apikey'
	];

	/**
	 * Whether the console hides the string value of an entry named `name`: when
	 * the name has one of `HIDDEN` anywhere in it, in any case. That is every name
	 * `Headers` hides and more, since a form's names come in any style, and it's
	 * where passwords are. A guardrail against a credential left in a log by
	 * accident: `get` returns the value, a credential under another name prints,
	 * and a harmless value under one of these is hidden.
	 * @param {string} name
	 */
	const is_hidden = (name) => {
		const lower = StringPrototypeToLowerCase(name);
		for (let i = 0; i < HIDDEN.length; i++) {
			if (StringPrototypeIndexOf(lower, /** @type {string} */ (HIDDEN[i])) !== -1) return true;
		}
		return false;
	};

	/**
	 * What's printed for an entry's value: a file as it is, whose own printing
	 * shows its name, size, and type, and a hidden string's stand-in.
	 * @param {string} name
	 * @param {unknown} value
	 */
	const printed_value = (name, value) =>
		typeof value === 'string' && is_hidden(name) ? REDACTED : value;

	/**
	 * What `console.table` reads in place of `data` when it's a `FormData`, and
	 * `undefined` when it isn't, as the fetch classes' does for a `Headers`.
	 * @param {unknown} data
	 * @returns {object | undefined}
	 */
	const table_data = (data) => {
		const list = list_of(data);
		return list === undefined ? undefined : table_of(list, printed_value);
	};

	// The class.

	/**
	 * `value`'s own list, or `undefined` when it's no `FormData`.
	 * @type {(value: unknown) => EntryList | undefined}
	 */
	let list_of;

	class FormData {
		/** @type {EntryList} */
		#list = empty_list();

		static {
			list_of = (value) =>
				typeof value === 'object' && value !== null && #list in value ? value.#list : undefined;
		}

		/**
		 * @param {unknown} [form]
		 * @param {unknown} [_submitter]
		 */
		constructor(form = undefined, _submitter = undefined) {
			if (form !== undefined) {
				throw new TypeError(
					"Failed to construct 'FormData': Argument 1 can only be undefined, since gro has no HTML forms"
				);
			}
		}

		/**
		 * @param {unknown} name
		 * @param {unknown} value
		 * @param {unknown} [filename]
		 */
		append(name, value, filename = undefined) {
			const list = own_list(this);
			const prefix = "Failed to execute 'append' on 'FormData'";
			webidl.requiredArguments(arguments.length, 2, prefix);
			const key = name_argument(name, arguments.length, prefix);
			const entry = to_entry_value(value, filename, arguments.length, prefix);
			const { length } = list;
			list[length] = key;
			list[length + 1] = entry;
		}

		/** @param {unknown} name */
		delete(name) {
			const list = own_list(this);
			const prefix = "Failed to execute 'delete' on 'FormData'";
			remove(list, name_argument(name, arguments.length, prefix), 0);
		}

		/** @param {unknown} name */
		get(name) {
			const list = own_list(this);
			const prefix = "Failed to execute 'get' on 'FormData'";
			const key = name_argument(name, arguments.length, prefix);
			for (let i = 0; i < list.length; i += 2) if (list[i] === key) return list[i + 1];
			return null;
		}

		/** @param {unknown} name */
		getAll(name) {
			const list = own_list(this);
			const prefix = "Failed to execute 'getAll' on 'FormData'";
			const key = name_argument(name, arguments.length, prefix);
			/** @type {Array<unknown>} */
			const values = [];
			for (let i = 0; i < list.length; i += 2) {
				if (list[i] === key) ArrayPrototypePush(values, list[i + 1]);
			}
			return values;
		}

		/** @param {unknown} name */
		has(name) {
			const list = own_list(this);
			const prefix = "Failed to execute 'has' on 'FormData'";
			const key = name_argument(name, arguments.length, prefix);
			for (let i = 0; i < list.length; i += 2) if (list[i] === key) return true;
			return false;
		}

		/**
		 * @param {unknown} name
		 * @param {unknown} value
		 * @param {unknown} [filename]
		 */
		set(name, value, filename = undefined) {
			const list = own_list(this);
			const prefix = "Failed to execute 'set' on 'FormData'";
			webidl.requiredArguments(arguments.length, 2, prefix);
			const key = name_argument(name, arguments.length, prefix);
			const entry = to_entry_value(value, filename, arguments.length, prefix);
			let at = 0;
			while (at < list.length && list[at] !== key) at += 2;
			list[at] = key;
			list[at + 1] = entry;
			remove(list, key, at + 2);
		}

		entries() {
			return new FormDataIterator(own_list(this), ENTRIES);
		}

		/**
		 * @param {unknown} callback
		 * @param {unknown} [this_arg]
		 */
		forEach(callback, this_arg = undefined) {
			const list = own_list(this);
			const prefix = "Failed to execute 'forEach' on 'FormData'";
			webidl.requiredArguments(arguments.length, 1, prefix);
			if (typeof callback !== 'function') {
				throw new TypeError(`${prefix}: Argument 1 is not a function`);
			}
			// the callback can change the list
			for (let i = 0; i < list.length; i += 2) {
				ReflectApply(callback, this_arg, [list[i + 1], list[i], this]);
			}
		}

		keys() {
			return new FormDataIterator(own_list(this), KEYS);
		}

		values() {
			return new FormDataIterator(own_list(this), VALUES);
		}

		/**
		 * What the console prints, laid out as a `URLSearchParams`, since a name can
		 * come twice. Any program can call this and is handed what it makes, so no
		 * hidden value is in it.
		 * @param {(value: unknown, options: unknown) => string} inspect
		 * @param {any} options
		 */
		[INSPECT](inspect, options) {
			const name = printed_name(this, 'FormData');
			if (options?.depth < 0) return `[${name}]`;
			const list = list_of(this);
			if (list === undefined || list.length === 0) return `${name} {}`;
			let inlined = '';
			let broken = '';
			for (let i = 0; i < list.length; i += 2) {
				const key = inspect(list[i], options);
				const pair = `${key} => ${inspect(printed_value(list[i], list[i + 1]), options)}`;
				inlined += i === 0 ? pair : `, ${pair}`;
				broken += i === 0 ? pair : `,\n  ${pair}`;
			}
			const one_line = `${name} { ${inlined} }`;
			return one_line.length > options?.breakLength ? `${name} {\n  ${broken}\n}` : one_line;
		}
	}
	const FormDataPrototype = FormData.prototype;

	/**
	 * A member's receiver's list, or webidl's `TypeError` for a receiver that
	 * is no `FormData`.
	 * @param {unknown} receiver
	 * @returns {EntryList}
	 */
	const own_list = (receiver) => {
		const list = list_of(receiver);
		if (list === undefined) throw wrong_receiver(receiver, FormDataPrototype, 'FormData');
		return list;
	};

	const KEYS = 0;
	const VALUES = 1;
	const ENTRIES = 2;

	class FormDataIterator {
		/** @type {EntryList} */
		#list;
		/** @type {number} */
		#kind;
		#index = 0;

		/**
		 * @param {EntryList} list
		 * @param {number} kind
		 */
		constructor(list, kind) {
			this.#list = list;
			this.#kind = kind;
		}

		/** @returns {{value: unknown, done: boolean}} */
		next() {
			if (typeof this !== 'object' || this === null || !(#list in this)) {
				throw wrong_receiver(this, FormDataIteratorPrototype, 'FormDataIterator');
			}
			// the entries as they are now, by index, as WebIDL iterates
			const list = this.#list;
			const index = this.#index;
			if (index >= list.length) return { value: undefined, done: true };
			this.#index = index + 2;
			const kind = this.#kind;
			return {
				value:
					kind === KEYS
						? list[index]
						: kind === VALUES
							? list[index + 1]
							: [list[index], list[index + 1]],
				done: false
			};
		}
	}
	const FormDataIteratorPrototype = FormDataIterator.prototype;

	configure_interface(FormData);
	configure_iterator(FormData, FormDataIterator, ObjectGetPrototypeOf(ArrayIteratorPrototype));

	// A form as a body, `multipart/form-data` by HTML's algorithm.

	/** The lowercase hex digits, each at its value. */
	const HEX_DIGITS = '0123456789abcdef';

	/**
	 * A new boundary, from the operating system's random source, of enough bits
	 * that no value is searched for it. In lower case, since a blob's type is.
	 */
	const make_boundary = () => {
		const bytes = new Uint8Array(16);
		host.random_fill(bytes);
		let boundary = '----';
		for (let i = 0; i < 16; i++) {
			const byte = /** @type {number} */ (bytes[i]);
			boundary += `${HEX_DIGITS[byte >> 4]}${HEX_DIGITS[byte & 0x0f]}`;
		}
		return boundary;
	};

	/**
	 * `text` with each line's end, a CR, an LF, or both, as a CRLF.
	 * @param {string} text
	 */
	const to_crlf = (text) => {
		if (StringPrototypeIndexOf(text, '\n') === -1 && StringPrototypeIndexOf(text, '\r') === -1) {
			return text;
		}
		let written = '';
		let start = 0;
		for (let i = 0; i < text.length; i++) {
			const code = StringPrototypeCharCodeAt(text, i);
			if (code !== 10 && code !== 13) continue;
			written += `${StringPrototypeSlice(text, start, i)}\r\n`;
			if (code === 13 && StringPrototypeCharCodeAt(text, i + 1) === 10) i++;
			start = i + 1;
		}
		return `${written}${StringPrototypeSlice(text, start)}`;
	};

	/**
	 * `text` as a quoted parameter of a part's header holds it: an LF, a CR, and
	 * a quote escaped, and nothing else, so it ends neither the quotes nor the
	 * line.
	 * @param {string} text
	 */
	const to_quoted = (text) => {
		let written = '';
		let start = 0;
		for (let i = 0; i < text.length; i++) {
			const code = StringPrototypeCharCodeAt(text, i);
			if (code !== 10 && code !== 13 && code !== 34) continue;
			const escaped = code === 10 ? '%0A' : code === 13 ? '%0D' : '%22';
			written += `${StringPrototypeSlice(text, start, i)}${escaped}`;
			start = i + 1;
		}
		return start === 0 ? text : `${written}${StringPrototypeSlice(text, start)}`;
	};

	/**
	 * What `form`, a `FormData`, is as a body, now: its `Content-Type`, and its text, or, when it
	 * has a file, an array with no prototype of text and the files between, whose
	 * bytes aren't copied. Every form gets a boundary of its own each time. Nothing
	 * of a program's runs: a file's name and type are its own, whatever it or a
	 * prototype has over them.
	 * @param {FormData} form
	 * @returns {{type: string, source: string | Array<string | object>}}
	 */
	const write = (form) => {
		const list = /** @type {EntryList} */ (list_of(form));
		const boundary = make_boundary();
		/** @type {Array<string | object> | undefined} */
		let parts;
		let text = '';
		for (let i = 0; i < list.length; i += 2) {
			const name = to_quoted(to_crlf(list[i]));
			const value = list[i + 1];
			text += `--${boundary}\r\nContent-Disposition: form-data; name="${name}"`;
			if (typeof value === 'string') {
				text += `\r\n\r\n${to_crlf(value)}\r\n`;
				continue;
			}
			const filename = to_quoted(ReflectApply(core.file_name, value, []));
			const type = ReflectApply(core.blob_type, value, []);
			text += `; filename="${filename}"\r\n`;
			text += `Content-Type: ${type === '' ? 'application/octet-stream' : type}\r\n\r\n`;
			parts ??= empty_list();
			parts[parts.length] = text;
			parts[parts.length] = value;
			text = '\r\n';
		}
		text += `--${boundary}--\r\n`;
		if (parts !== undefined) parts[parts.length] = text;
		return { type: `multipart/form-data; boundary=${boundary}`, source: parts ?? text };
	};

	/** @param {unknown} value */
	const is_form = (value) => list_of(value) !== undefined;

	return { FormData, is_form, is_uncloneable: is_form, table_data, write };
})();
