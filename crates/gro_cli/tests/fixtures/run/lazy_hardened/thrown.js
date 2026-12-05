// A program's throw from code the streams' script reaches as it loads, a setter on
// `Object.prototype` its top level assigns through, reaches the program's catch as the value
// thrown, whatever it is: an error of the program's own class with its own properties, one that
// names itself, a primitive, `null`, and values whose reads run the program's code (getters, a
// `Symbol.toPrimitive`, proxies), none of which the load reads. Each throw leaves the streams
// unloaded, and a later use loads them. Prints one JSON object.
class MyError extends Error {
	/** @param {string} message */
	constructor(message) {
		super(message);
		this.code = 'E_MINE';
	}
}
class Named extends Error {
	/** @param {string} message */
	constructor(message) {
		super(message);
		this.name = 'Named';
	}
}
const mine = new MyError('mine');
const values = [
	mine,
	new Named('named'),
	new AggregateError([], 'aggregate'),
	Object.assign(new Error('to string'), { name: 'toString' }),
	42,
	'text',
	null
];
/** @type {unknown} */
let throwing;
Object.defineProperty(Object.prototype, Symbol.asyncIterator, {
	configurable: true,
	set(value) {
		if (throwing !== undefined) throw throwing;
		Object.defineProperty(this, Symbol.asyncIterator, {
			value,
			writable: true,
			configurable: true
		});
	}
});
/** @type {Array<boolean>} */
const same = [];
/** @type {Array<string>} */
const caught = [];
for (const value of values) {
	throwing = value;
	try {
		new ReadableStream();
		caught.push('no throw');
	} catch (error) {
		same.push(error === value);
		caught.push(
			error instanceof Error
				? `${error.constructor.name} ${error.name}: ${error.message}`
				: `${typeof error} ${String(error)}`
		);
	}
}
// values whose every read runs the program's code, counted: only `===` reads them here
let reads = 0;
const getters = new Error('getters');
for (const key of ['stack', 'name', 'message', 'cause', 'constructor']) {
	Object.defineProperty(getters, key, {
		configurable: true,
		get() {
			reads++;
			return 'read';
		}
	});
}
const primitive = {
	[Symbol.toPrimitive]() {
		reads++;
		return 'primitive';
	}
};
const trapping = new Proxy(
	new Error('proxy'),
	new Proxy(
		{},
		{
			get() {
				reads++;
				return undefined;
			}
		}
	)
);
const revocable = Proxy.revocable(new Error('revoked'), {});
revocable.revoke();
/** @type {Array<boolean>} */
const quiet = [];
for (const value of [getters, primitive, trapping, revocable.proxy]) {
	throwing = value;
	try {
		new ReadableStream();
		quiet.push(false);
	} catch (error) {
		quiet.push(error === value);
	}
}
throwing = undefined;
const later = typeof new ReadableStream().getReader;
delete (/** @type {any} */ (Object.prototype)[Symbol.asyncIterator]);
console.log(
	JSON.stringify({
		same,
		caught,
		mine: [mine instanceof MyError, mine.code],
		quiet,
		reads,
		later,
		loaded: typeof Object.getOwnPropertyDescriptor(globalThis, 'ReadableStream')?.value
	})
);
