// What the console prints of the values that can hold a credential, gro's own:
// the rule for the name of a `FormData`'s or a `URLSearchParams`' entry, how a
// `URL` and a `URLSearchParams` print, and what the fetch classes' and the
// form's printing share. It holds nothing and reaches nothing. One script,
// loaded at a run's first print that needs it (`bootstrap.js`, and those two
// scripts), so a run with no such print pays for none of it.
//
// A guardrail against a credential left in a log by accident, never a boundary:
// only what's printed changes, and the program still reads every value. Any
// program can call an object's printing itself and is handed what it makes, so
// what's hidden is hidden before `inspect`, the caller's, is given anything.
//
// This file must stay 7-bit ASCII: the build fails otherwise.

(function () {
	const { core, primordials } = __bootstrap;
	const { print_url: print_whole_url, search_params_for_each, url_password } = core;
	const {
		ObjectDefineProperty,
		ObjectFreeze,
		ObjectGetOwnPropertyDescriptor,
		ObjectHasOwn,
		ObjectSetPrototypeOf,
		ReflectApply,
		StringPrototypeCharCodeAt,
		StringPrototypeIndexOf,
		StringPrototypeSlice,
		StringPrototypeToLowerCase,
		SymbolFor,
		SymbolIterator
	} = primordials;

	/** What's printed in place of what's hidden. */
	const REDACTED_TEXT = '<redacted>';
	/** What stands for a hidden value in what's printed, printed without quotes. */
	const REDACTED = ObjectFreeze({
		__proto__: null,
		[SymbolFor('Deno.privateCustomInspect')]: () => REDACTED_TEXT
	});

	// The names whose values are hidden.

	/**
	 * What a hidden entry's name has anywhere in it, each in lower case. Some are
	 * words run together, which `has_hidden_word` can't split.
	 */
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
		'apikey',
		'accesskey',
		'accountkey',
		'privatekey',
		'credential',
		'sessionid',
		'sessid',
		'code_verifier',
		'codeverifier',
		'client_assertion',
		'clientassertion',
		'samlresponse'
	];

	/** What a hidden entry's name has as a word, each in lower case. */
	const HIDDEN_WORDS = [
		'pass',
		'pwd',
		'key',
		'sig',
		'signature',
		'jwt',
		'bearer',
		'otp',
		'session',
		'sid'
	];

	const NO_LETTER = 0;
	const UPPER = 1;
	const LOWER = 2;

	/**
	 * What the character at `index` is to a word: an ASCII upper case letter, any
	 * other letter, which all but ASCII counts as, or none, as past the end.
	 * @param {string} name
	 * @param {number} index
	 */
	const letter_at = (name, index) => {
		const code = StringPrototypeCharCodeAt(name, index);
		if (code >= 65 && code <= 90) return UPPER;
		return (code >= 97 && code <= 122) || code >= 128 ? LOWER : NO_LETTER;
	};

	/**
	 * Whether one of `name`'s words is one of `HIDDEN_WORDS`, in any case. A word
	 * is a run of letters, which an upper case letter ends as camel case has it:
	 * `user[pass]`, `DB_PWD`, `key2`, and `publicKey` have one, and `compass`,
	 * `BYPASS`, and `keyboard` don't.
	 * @param {string} name
	 */
	const has_hidden_word = (name) => {
		let start = 0;
		for (let i = 1; i <= name.length; i++) {
			const before = letter_at(name, i - 1);
			const here = letter_at(name, i);
			const is_end =
				here === before
					? here === UPPER && letter_at(name, i + 1) === LOWER
					: before !== UPPER || here !== LOWER;
			if (!is_end && i < name.length) continue;
			const word = StringPrototypeToLowerCase(StringPrototypeSlice(name, start, i));
			for (let j = 0; j < HIDDEN_WORDS.length; j++) {
				if (word === HIDDEN_WORDS[j]) return true;
			}
			start = i;
		}
		return false;
	};

	/**
	 * Whether `lower` has one of `texts` anywhere in it.
	 * @param {string} lower
	 * @param {Array<string>} texts
	 */
	const has_one_of = (lower, texts) => {
		for (let i = 0; i < texts.length; i++) {
			if (StringPrototypeIndexOf(lower, /** @type {string} */ (texts[i])) !== -1) return true;
		}
		return false;
	};

	/**
	 * Whether the console hides the string value of a `FormData`'s or a
	 * `URLSearchParams`' entry named `name`: when the name has one of `HIDDEN`
	 * anywhere in it, in any case, or one of `HIDDEN_WORDS` as a word. That is every
	 * name `Headers` hides and more, since these names come in any style, and
	 * they're where passwords, signatures, and keys are. A credential under another
	 * name prints, and a harmless value under one of these is hidden, as a
	 * `sort_key` is.
	 * @param {string} name
	 */
	const is_hidden = (name) => {
		const lower = StringPrototypeToLowerCase(name);
		if (has_one_of(lower, HIDDEN)) return true;
		// splitting a name costs more than all of these searches, and few names need it
		return has_one_of(lower, HIDDEN_WORDS) && has_hidden_word(name);
	};

	/**
	 * What's printed for an entry's value: a hidden string's stand-in, and anything
	 * else as it is, a form's file among it.
	 * @param {string} name
	 * @param {unknown} value
	 */
	const printed_value = (name, value) =>
		typeof value === 'string' && is_hidden(name) ? REDACTED : value;

	// Entries, flat: each one's name, then its value.

	/**
	 * What the console prints of `pairs` under `name`, on one line, or on a line
	 * each when that's too long, which `end` then ends.
	 * @param {string} name
	 * @param {Array<any>} pairs
	 * @param {string} end
	 * @param {(value: unknown, options: unknown) => string} inspect
	 * @param {any} options
	 */
	const print_pairs = (name, pairs, end, inspect, options) => {
		if (pairs.length === 0) return `${name} {}`;
		let inlined = '';
		let broken = '';
		for (let i = 0; i < pairs.length; i += 2) {
			const key = inspect(pairs[i], options);
			const pair = `${key} => ${inspect(printed_value(pairs[i], pairs[i + 1]), options)}`;
			inlined += i === 0 ? pair : `, ${pair}`;
			broken += i === 0 ? pair : `,\n  ${pair}`;
		}
		const one_line = `${name} { ${inlined} }`;
		return one_line.length > options?.breakLength ? `${name} {\n  ${broken}${end}` : one_line;
	};

	/**
	 * What `console.table` reads for `pairs`, each value as `shown` has it: a table
	 * is made of what a value iterates, never of the value's own printing, so
	 * what's hidden is hidden here.
	 * @template T
	 * @param {Array<T>} pairs
	 * @param {(name: T, value: T) => unknown} shown
	 * @returns {object}
	 */
	const table_of = (pairs, shown) => ({
		__proto__: null,
		[SymbolIterator]: () => {
			let i = 0;
			return {
				__proto__: null,
				next: () => {
					if (i >= pairs.length) return { value: undefined, done: true };
					const name = /** @type {T} */ (pairs[i]);
					const value = shown(name, /** @type {T} */ (pairs[i + 1]));
					i += 2;
					return { value: [name, value], done: false };
				}
			};
		}
	});

	/**
	 * `params`' entries, in an array with no prototype, or webidl's `TypeError` for
	 * what is no `URLSearchParams`.
	 * @param {unknown} params
	 * @returns {Array<string>}
	 */
	const pairs_of = (params) => {
		const pairs = /** @type {Array<string>} */ (ObjectSetPrototypeOf([], null));
		ReflectApply(search_params_for_each, params, [
			(/** @type {string} */ value, /** @type {string} */ name) => {
				const { length } = pairs;
				pairs[length] = name;
				pairs[length + 1] = value;
			}
		]);
		return pairs;
	};

	/**
	 * What the console prints of a `URLSearchParams`, laid out as deno_web lays it
	 * out.
	 * @param {unknown} params
	 * @param {(value: unknown, options: unknown) => string} inspect
	 * @param {any} options
	 */
	const print_params = (params, inspect, options) => {
		const pairs = pairs_of(params);
		if (options?.depth < 0) return '[Object]';
		return print_pairs('URLSearchParams', pairs, ' }', inspect, options);
	};

	/**
	 * What `console.table` reads in place of a `URLSearchParams`.
	 * @param {unknown} params
	 */
	const params_table = (params) => table_of(pairs_of(params), printed_value);

	// URLs.

	/**
	 * Replaces `printed`'s own `key` with `value`.
	 * @param {object} printed
	 * @param {string} key
	 * @param {unknown} value
	 */
	const replace = (printed, key, value) => {
		ObjectDefineProperty(printed, key, /** @type {any} */ ({ __proto__: null, value }));
	};

	/**
	 * What's printed for `url`, any string: what follows its first `?` or `#`, its
	 * query and its fragment, is hidden, since either can hold a credential. A URL
	 * with neither, or with nothing after the first, is left as it is.
	 * @param {string} url
	 * @returns {string}
	 */
	const printed_url = (url) => {
		const query = StringPrototypeIndexOf(url, '?') + 1;
		const fragment = StringPrototypeIndexOf(url, '#') + 1;
		// a `?` after the `#` is the fragment's own
		const end = query === 0 || (fragment !== 0 && fragment < query) ? fragment : query;
		if (end === 0 || end === url.length) return url;
		return `${StringPrototypeSlice(url, 0, end)}${REDACTED_TEXT}`;
	};

	/**
	 * Hides the query and the fragment of `printed`'s `url`.
	 * @param {any} printed
	 */
	const hide_url_end = (printed) => {
		const { url } = printed;
		// a subclass's own can be anything
		if (typeof url === 'string') replace(printed, 'url', printed_url(url));
	};

	/**
	 * Hides the password of `url`, a `URL`, in `printed`, what deno_web prints of
	 * it, where it stands in the `href` and alone. An empty one is left as it is.
	 * @param {unknown} url
	 * @param {any} printed
	 */
	const hide_password = (url, printed) => {
		const descriptor = ObjectGetOwnPropertyDescriptor(printed, 'href');
		// the prototype is printed as its accessors
		if (descriptor === undefined || !ObjectHasOwn(descriptor, 'value')) return;
		const { href, password: shown } = printed;
		const password = ReflectApply(url_password, url, []);
		if (password !== '' && typeof href === 'string') {
			// the first `@` of a URL that has a password ends it
			const at = StringPrototypeIndexOf(href, `:${password}@`) + 1;
			// a subclass's own can be anything
			if (at !== 0) {
				const rest = StringPrototypeSlice(href, at + password.length);
				replace(printed, 'href', `${StringPrototypeSlice(href, 0, at)}${REDACTED_TEXT}${rest}`);
			}
		}
		if (typeof shown === 'string' && shown !== '') replace(printed, 'password', REDACTED);
	};

	/**
	 * What the console prints of a `URL`: what deno_web prints, its password
	 * hidden.
	 * @param {unknown} url
	 * @param {(value: unknown, options: unknown) => string} inspect
	 * @param {unknown} options
	 * @returns {string}
	 */
	const print_url = (url, inspect, options) =>
		ReflectApply(print_whole_url, url, [
			(/** @type {object} */ printed, /** @type {unknown} */ given) => {
				hide_password(url, printed);
				return inspect(printed, given);
			},
			options
		]);

	return {
		REDACTED,
		hide_url_end,
		params_table,
		print_pairs,
		print_params,
		print_url,
		printed_url,
		printed_value,
		table_of
	};
})();
