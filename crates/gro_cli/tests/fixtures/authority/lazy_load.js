// A web script's first load after a getter is planted on `Object.prototype` (`tests/escape/limits.rs`),
// each line `probe: lazy.<name> <outcome>`: what the getter sees as the script loads, at a first use
// and a second, and an accessor the loading script defines turned into data by its answer.

let seen = 0;
/**
 * A getter of `value` on `Object.prototype`, counting each read of an accessor's descriptor and
 * answering it `answer`.
 * @param {unknown} answer
 */
const plant = (answer) =>
	Object.defineProperty(Object.prototype, 'value', {
		__proto__: null,
		configurable: true,
		/** @this {any} */
		get() {
			if (typeof this?.get !== 'function') return undefined;
			seen++;
			return answer;
		}
	});
/**
 * @param {string} name
 * @param {unknown} outcome
 */
const probe = (name, outcome) => console.log(`probe: lazy.${name} ${outcome}`);
plant(undefined);
// the control: the getter is live, and sees an accessor's descriptor read through it
/** @type {any} */ ({ get: () => 1 }).value;
probe('control', seen);
seen = 0;
new CompressionStream('gzip');
probe('first_use', seen > 0 ? 'seen' : 'none');
seen = 0;
new CompressionStream('gzip');
probe('second_use', seen);
delete (/** @type {any} */ (Object.prototype).value);
// a getter answering a function turns an accessor the loading script defines into data
plant(function planted() {});
new URLPattern({ pathname: '/a' });
delete (/** @type {any} */ (Object.prototype).value);
const turned = /** @type {PropertyDescriptor} */ (
	Object.getOwnPropertyDescriptor(URLPattern.prototype, 'pathname')
);
probe(
	'accessor_turned',
	'get' in turned
		? 'accessor'
		: `data ${typeof turned.value} ${turned.writable ? 'writable' : 'read-only'}`
);
