// the shape of `Intl.DateTimeFormat`'s formatters, which eval replaces with stand-ins that refuse
// a call with no date: each function's name, length, whether it has a `prototype`, and whether
// it can be constructed
const shape = (/** @type {Function} */ f) => {
	let constructible = true;
	try {
		Reflect.construct(String, [], f);
	} catch {
		constructible = false;
	}
	return {
		name: f.name,
		length: f.length,
		prototype: Object.hasOwn(f, 'prototype'),
		constructible
	};
};
const prototype = Intl.DateTimeFormat.prototype;
const get = /** @type {() => Function} */ (
	Object.getOwnPropertyDescriptor(prototype, 'format')?.get
);
const formatter = new Intl.DateTimeFormat('en-US', { timeZone: 'UTC' });
export default {
	get_format: shape(get),
	format: shape(formatter.format),
	format_to_parts: shape(prototype.formatToParts),
	formatted: [formatter.format(0), formatter.formatToParts(0).length]
};
