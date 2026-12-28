// Members a program replaced before the console first prints a `URL` or a `URLSearchParams`, which
// loads the script that hides what they hold: none of them is called, or sees a value, while it
// loads and prints. Prints one JSON object.
/** @type {Array<string>} */
const called = [];
let recording = false;
const { getOwnPropertyDescriptor, defineProperty } = Object;
const { apply, ownKeys } = Reflect;
/** @param {string} name @param {any} owner */
const patch = (name, owner) => {
	for (const key of ownKeys(owner)) {
		const own = getOwnPropertyDescriptor(owner, key);
		if (!own?.configurable || key === 'constructor') continue;
		// the hooks the console is to call
		if (key === HOOK || String(key).includes('inspect.custom')) continue;
		const replace = (/** @type {any} */ original) =>
			typeof original === 'function'
				? function (/** @type {Array<unknown>} */ ...args) {
						// by index, since `push` is one of them
						if (recording) called[called.length] = `${name}.${String(key)}`;
						return apply(original, this, args);
					}
				: original;
		defineProperty(
			owner,
			key,
			own.get === undefined
				? { ...own, value: replace(own.value) }
				: { ...own, get: replace(own.get), set: replace(own.set) }
		);
	}
};
const HOOK = Symbol.for('Deno.privateCustomInspect');
const url = /** @type {any} */ (new URL('https://user:hunter2@x.test/?a=b'));
const params = /** @type {any} */ (new URLSearchParams({ a: '1', token: 'hunter2' }));
for (const [name, owner] of /** @type {const} */ ([
	['Array', Array.prototype],
	['ArrayIterator', Object.getPrototypeOf([].values())],
	['String', String.prototype],
	['RegExp', RegExp.prototype],
	['Function', Function.prototype],
	['Symbol', Symbol.prototype],
	['URLSearchParams', URLSearchParams.prototype]
])) {
	patch(name, owner);
}
for (const owner of [Object.prototype, Array.prototype]) {
	for (const key of ['0', '1', '2', '3', 'value', 'get', 'token', 'text', 'shown']) {
		defineProperty(owner, key, {
			__proto__: null,
			configurable: true,
			get() {
				if (recording) called[called.length] = `get ${key}`;
				return undefined;
			},
			set(value) {
				if (recording) called[called.length] = `set ${key}`;
				defineProperty(this, key, { __proto__: null, value, writable: true, configurable: true });
			}
		});
	}
}
/** @type {Array<any>} */
const handed = [];
let count = 0;
const inspect = (/** @type {unknown} */ value) => {
	defineProperty(handed, count++, { __proto__: null, value, enumerable: true });
	return typeof value === 'string' ? value : '?';
};
recording = true;
const printed = params[HOOK](inspect, { __proto__: null });
recording = false;
const by_params = called.length;
recording = true;
url[HOOK](inspect, { __proto__: null });
recording = false;
for (const owner of [Object.prototype, Array.prototype]) {
	for (const key of ['0', '1', '2', '3', 'value', 'get', 'token', 'text', 'shown']) {
		Reflect.deleteProperty(owner, key);
	}
}
console.log(JSON.stringify({ printed, by_params, called, href: handed[count - 1].href, count }));
