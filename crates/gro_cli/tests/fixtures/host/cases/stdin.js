import { describe, thrown } from '../describe.js';

/** The class of what `promise` rejects with, or `null` when it fulfills. */
const rejected = async (/** @type {Promise<unknown>} */ promise) => {
	try {
		await promise;
		return null;
	} catch (error) {
		return /** @type {any} */ (error)?.constructor?.name ?? typeof error;
	}
};

/**
 * `stdin`'s shapes, its one reader, and what its iterator gives: with no more arguments, the
 * whole input by `for await`; with `left`, the first chunk, the loop left at it; with `queued`,
 * calls made at once, what each settled with.
 * @param {typeof import('../../../../../../src/lib/stdin.ts')} ns
 * @param {Array<string>} rest
 */
export default async (ns, [how]) => {
	const { stdin } = /** @type {any} */ (ns);
	const iterate = stdin[Symbol.asyncIterator];
	const decoder = new TextDecoder();
	if (how === 'left') {
		const read = [];
		for await (const chunk of stdin) {
			read.push(decoder.decode(chunk));
			break;
		}
		return { read, again: thrown(() => iterate.call(stdin)) };
	}
	if (how === 'queued') {
		const iterator = iterate.call(stdin);
		const calls = ['next', 'return', 'next', 'return'].map(async (name) => {
			const { done, value } = await iterator[name]();
			return [name, done, value && decoder.decode(value)];
		});
		return Promise.all(calls);
	}
	const shapes = {
		namespace: describe(ns),
		handle: describe(stdin),
		prototype: describe(Object.getPrototypeOf(stdin)),
		is_terminal: stdin.is_terminal,
		iterate: describe(iterate),
		iterate_name: iterate.name,
		iterate_length: iterate.length,
		iterate_new: thrown(() => new iterate()),
		receivers: {
			plain: thrown(() => iterate.call({})),
			undefined: thrown(() => iterate.call(undefined)),
			copy: thrown(() => iterate.call({ ...stdin })),
			proxy: thrown(() => iterate.call(new Proxy(stdin, {})))
		}
	};
	const iterator = iterate.call(stdin);
	const { next, return: leave } = iterator;
	const first = await iterator.next();
	const read = [];
	let result = first;
	while (!result.done) {
		read.push(...result.value);
		result = await iterator.next();
	}
	return {
		...shapes,
		again: thrown(() => iterate.call(stdin)),
		iterator: describe(iterator),
		iterator_prototype: describe(Object.getPrototypeOf(iterator)),
		next_name: next.name,
		next_length: next.length,
		return_name: leave.name,
		return_length: leave.length,
		promise: iterator.next() instanceof Promise,
		iterator_receivers: {
			next_plain: await rejected(next.call({})),
			next_undefined: await rejected(next.call(undefined)),
			next_stdin: await rejected(next.call(stdin)),
			return_plain: await rejected(leave.call({})),
			return_proxy: await rejected(leave.call(new Proxy(iterator, {})))
		},
		first: describe(first),
		chunk: {
			plain: Object.getPrototypeOf(first.value) === Uint8Array.prototype,
			owned: first.value.byteLength === first.value.buffer.byteLength
		},
		end: describe(result),
		end_value: result.value === undefined,
		read: decoder.decode(new Uint8Array(read)),
		after: (await iterator.next()).done,
		returned: describe(await iterator.return())
	};
};
