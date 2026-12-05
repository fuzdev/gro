// What the fixtures beside this one print of a property.

/**
 * The kind of `owner`'s own `name`: `absent`, `accessor` and whether it's configurable, or `data`,
 * the type of its value, and whether it's writable and configurable.
 * @param {any} owner
 * @param {string | symbol} name
 */
export const kind = (owner, name) => {
	const descriptor = Object.getOwnPropertyDescriptor(owner, name);
	if (descriptor === undefined) return 'absent';
	return 'get' in descriptor
		? `accessor ${descriptor.configurable}`
		: `data ${typeof descriptor.value} ${descriptor.writable} ${descriptor.configurable}`;
};

/** The statics `Blob`'s script puts on `URL`, and a program's own, in `URL`'s key order. */
export const url_keys = () =>
	Object.getOwnPropertyNames(URL).filter((name) =>
		['createObjectURL', 'revokeObjectURL', 'mine'].includes(name)
	);
