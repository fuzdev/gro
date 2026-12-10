// A program's patches of the intrinsics `deno_core` copies the SharedArrayBuffer primordials
// through, around its first stream (`tests/escape/limits.rs`), each line
// `probe: intrinsics.<name> <outcome>`: the patches a control calls, and those the stream's
// script load calls.

/** @type {Set<string>} */
const seen = new Set();
const { toUpperCase, slice } = String.prototype;
const description = /** @type {PropertyDescriptor} */ (
	Object.getOwnPropertyDescriptor(Symbol.prototype, 'description')
);
const patch = () => {
	String.prototype.toUpperCase = function () {
		seen.add('toUpperCase');
		return toUpperCase.call(this);
	};
	String.prototype.slice = function (...args) {
		seen.add('slice');
		return slice.apply(this, args);
	};
	Object.defineProperty(Symbol.prototype, 'description', {
		...description,
		/** @this {symbol} */
		get() {
			seen.add('description');
			return description.get?.call(this);
		}
	});
};
const unpatch = () => {
	String.prototype.toUpperCase = toUpperCase;
	String.prototype.slice = slice;
	Object.defineProperty(Symbol.prototype, 'description', description);
};
/** @returns {string} */
const take = () => {
	const names = [...seen].sort().join(',') || 'none';
	seen.clear();
	return names;
};
patch();
// the control: each patch is live
'a'.toUpperCase();
'ab'.slice(1);
void Symbol('s').description;
unpatch();
const control = take();
patch();
new ReadableStream();
unpatch();
const first_stream = take();
console.log(`probe: intrinsics.control ${control}`);
console.log(`probe: intrinsics.first_stream ${first_stream}`);
