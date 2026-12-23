/**
 * The null-prototype records the host modules build their values from, and the own-property
 * read of the options they're given.
 *
 * Copies the functions of `Object` and `Reflect` it calls when it loads, so a later patch of one
 * can't change what a record is, which options are read, or what's frozen. Imports nothing, so every
 * host module can share it without linking another.
 *
 * @module
 */

const { assign, create, freeze, getOwnPropertyDescriptor, hasOwn } = Object;
const { ownKeys } = Reflect;

/**
 * A null-prototype record of `fields`, so no name resolves through `Object.prototype`
 * and awaiting one adopts no polluted `Object.prototype.then`.
 */
export const create_record = <T extends object>(fields: T): T => assign(create(null) as T, fields);

/**
 * A byte stream's iterator result, a null-prototype record, so a polluted `then` isn't
 * consulted when a reader's `next()` resolves with one.
 * @param chunk - the next chunk, or `null` when the stream is done
 */
export const to_chunk_result = (
	chunk: Uint8Array<ArrayBuffer> | null
): IteratorResult<Uint8Array<ArrayBuffer>> =>
	chunk === null
		? create_record<IteratorResult<Uint8Array<ArrayBuffer>>>({ done: true, value: undefined })
		: create_record<IteratorResult<Uint8Array<ArrayBuffer>>>({ done: false, value: chunk });

/** An option's value, read as an own property so a polluted `Object.prototype` can't set one. */
export const read_own = (options: object | null | undefined, key: string): unknown =>
	options !== null && options !== undefined && hasOwn(options, key)
		? (options as Record<string, unknown>)[key]
		: undefined;

/**
 * Freezes each function `object` holds as an own property, a method or an accessor, then `object`,
 * a handle's prototype or a root record. Every holder of a handle shares those functions, so none
 * can leave a value on one for another to find. A generator method's own `prototype` is frozen too,
 * as every iterator it makes shares it.
 * @returns `object`, frozen
 */
export const freeze_methods = <T extends object>(object: T): T => {
	const keys = ownKeys(object);
	for (let i = 0; i < keys.length; i++) {
		const { value, get, set } = getOwnPropertyDescriptor(object, keys[i]!)!;
		if (typeof value === 'function') {
			// a generator method's, or the `constructor`'s, which is the object being frozen here
			const prototype = getOwnPropertyDescriptor(value, 'prototype');
			if (prototype !== undefined && typeof prototype.value === 'object') freeze(prototype.value);
			freeze(value);
		}
		if (get !== undefined) freeze(get);
		if (set !== undefined) freeze(set);
	}
	return freeze(object);
};
