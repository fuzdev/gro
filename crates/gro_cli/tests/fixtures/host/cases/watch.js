import { describe, thrown } from '../describe.js';

/** How `call` fails: whether it threw or its promise rejected, and with what class. */
const failed = async (/** @type {() => Promise<unknown>} */ call) => {
	let promise;
	try {
		promise = call();
	} catch (error) {
		return `threw ${/** @type {any} */ (error)?.constructor?.name}`;
	}
	try {
		await promise;
		return null;
	} catch (error) {
		return `rejected ${/** @type {any} */ (error)?.constructor?.name}`;
	}
};

/**
 * What `promise` rejects with, or null: an `FsError`'s kind and message, or any other error's
 * class and message, `base` in the message shortened.
 */
const refusal = async (/** @type {Promise<unknown>} */ promise, /** @type {string} */ base) => {
	try {
		await promise;
		return null;
	} catch (/** @type {any} */ error) {
		const short = (/** @type {unknown} */ text) => String(text).replaceAll(base, '{base}');
		if (error?.kind) return [error.name, error.kind, short(error.message)];
		return [error?.constructor?.name ?? typeof error, short(error?.message ?? error)];
	}
};

const line = (/** @type {any} */ event) =>
	`${event.kind} ${event.path}${event.is_directory ? '/' : ''}`;

/**
 * Reads `iterator` until each of `expected` came, and returns what did, sorted, since across
 * directories there's no order. An `update` no one expected is left out, one more of a file just
 * written, and so is what `may` lists, the events the contract leaves open.
 * @param {AsyncIterator<any>} iterator
 * @param {Array<string>} expected
 * @param {Array<string>} [may]
 */
const until = async (iterator, expected, may = []) => {
	const waited = new Set(expected);
	const read = [];
	while (waited.size > 0) {
		const { done, value } = await iterator.next();
		if (done) return [...read, 'done'];
		const told = line(value);
		if (waited.delete(told) || !(value.kind === 'update' || may.includes(told))) read.push(told);
	}
	return read.sort();
};

const shape = async (/** @type {any} */ ns, /** @type {any} */ dir) => {
	const { watch } = ns;
	const watcher = await watch.dir(dir);
	const iterate = watcher[Symbol.asyncIterator];
	const { close } = watcher;
	const dispose = watcher[Symbol.asyncDispose];
	const iterator = watcher[Symbol.asyncIterator]();
	const { next, return: leave } = iterator;
	const pending = iterator.next();
	await dir.write('made.txt', 'x');
	const first = await pending;
	const shapes = {
		namespace: describe(ns),
		watch: describe(watch),
		dir: describe(watch.dir),
		dir_name: watch.dir.name,
		dir_length: watch.dir.length,
		dir_new: thrown(() => new watch.dir(dir)),
		watcher: describe(watcher),
		prototype: describe(Object.getPrototypeOf(watcher)),
		iterator: describe(iterator),
		iterator_prototype: describe(Object.getPrototypeOf(iterator)),
		names: [close, dispose, iterate, next, leave].map((method) => method.name),
		lengths: [close, dispose, iterate, next, leave].map((method) => method.length),
		promise: pending instanceof Promise,
		first: describe(first),
		event: describe(first.value),
		event_line: line(first.value),
		receivers: {
			iterate_plain: thrown(() => iterate.call({})),
			iterate_undefined: thrown(() => iterate.call(undefined)),
			iterate_proxy: thrown(() => iterate.call(new Proxy(watcher, {}))),
			iterate_iterator: thrown(() => iterate.call(iterator)),
			close_plain: await failed(() => close.call({})),
			close_iterator: await failed(() => close.call(iterator)),
			dispose_plain: await failed(() => dispose.call({})),
			next_plain: await failed(() => next.call({})),
			next_watcher: await failed(() => next.call(watcher)),
			return_plain: await failed(() => leave.call({})),
			return_proxy: await failed(() => leave.call(new Proxy(iterator, {})))
		}
	};
	const closed = await watcher.close();
	return {
		...shapes,
		closed: closed === undefined,
		closed_again: (await watcher.close()) === undefined,
		end: describe(await iterator.next()),
		returned: describe(await iterator.return())
	};
};

const options = async (/** @type {any} */ { watch }, /** @type {any} */ dir) => {
	const refused = (/** @type {any[]} */ ...args) => refusal(watch.dir(...args), dir.path);
	const taken = async (/** @type {any} */ value) => {
		const watcher = await watch.dir(dir, value);
		await watcher.close();
		return true;
	};
	return {
		options: [await refused(dir, null), await refused(dir, 1), await refused(dir, 'x')],
		recursive: [
			await refused(dir, { recursive: 1 }),
			await refused(dir, { recursive: 'true' }),
			await taken({ recursive: null }),
			await taken({ recursive: undefined })
		],
		signal: [
			await refused(dir, { signal: null }),
			await refused(dir, { signal: {} }),
			await refused(dir, { signal: new EventTarget() }),
			await taken({ signal: undefined })
		],
		// objects that only inherit, from the prototype and from a signal
		signal_inherits: {
			prototype: await refused(dir, { signal: Object.create(AbortSignal.prototype) }),
			signal: await refusal(
				taken({ signal: Object.create(new AbortController().signal) }),
				dir.path
			)
		},
		max_pending: [
			await refused(dir, { max_pending: 0 }),
			await refused(dir, { max_pending: -1 }),
			await refused(dir, { max_pending: 1.5 }),
			await refused(dir, { max_pending: NaN }),
			await refused(dir, { max_pending: Infinity }),
			await refused(dir, { max_pending: 2 ** 53 }),
			await refused(dir, { max_pending: '1' }),
			await refused(dir, { max_pending: 1n }),
			await taken({ max_pending: null }),
			await taken({ max_pending: 2 ** 53 - 1 })
		],
		// read by own property alone, and a key it has none of ignored
		inherited: await taken(Object.create({ recursive: 1, max_pending: 0 })),
		unknown: await taken({ depth: 1 })
	};
};

const handles = async (/** @type {any} */ { watch }, /** @type {any} */ dir) => {
	await dir.mkdir('filed');
	await dir.mkdir('locked');
	await dir.mkdir('gone');
	await dir.mkdir('swapped');
	const filed = dir.dir('filed');
	const gone = dir.dir('gone');
	const swapped = dir.dir('swapped');
	const locked = dir.dir('locked');
	await dir.remove('filed');
	await dir.write('filed', 'x');
	await dir.remove('gone');
	await dir.remove('swapped');
	await dir.symlink('swapped', 'locked');
	await dir.set_mode('locked', 0o000);
	const refused = (/** @type {any} */ handle) => refusal(watch.dir(handle), dir.path);
	const result = {
		forged: [
			await refused(undefined),
			await refused(null),
			await refused(dir.path),
			await refused({}),
			await refused({ ...dir }),
			await refused(new Proxy(dir, {}))
		],
		gone: await refused(gone),
		file: await refused(filed),
		swapped: await refused(swapped),
		locked: await refused(locked)
	};
	await dir.set_mode('locked', 0o755);
	return result;
};

const events = async (/** @type {any} */ { watch }, /** @type {any} */ dir) => {
	await dir.write('before.txt', 'x');
	const watcher = await watch.dir(dir.readonly(), { recursive: true });
	const iterator = watcher[Symbol.asyncIterator]();
	/** @type {Record<string, Array<string>>} */
	const told = {};
	// the entries' own events of a directory moved or removed, which may come later too
	/** @type {Array<string>} */
	const may = [];
	await dir.write('a.txt', 'x');
	told.created = await until(iterator, ['add a.txt']);
	await dir.write('before.txt', 'xy');
	told.written = await until(iterator, ['update before.txt']);
	await dir.mkdir('d');
	told.made_dir = await until(iterator, ['add d/']);
	await dir.write('d/b.txt', 'x');
	told.created_beneath = await until(iterator, ['add d/b.txt']);
	await dir.mkdir('e/f/g', { recursive: true });
	told.made_deep = await until(iterator, ['add e/', 'add e/f/', 'add e/f/g/']);
	await dir.write('e/f/g/c.txt', 'x');
	told.created_deep = await until(iterator, ['add e/f/g/c.txt']);
	await dir.rename('d', 'e/moved');
	may.push('delete d/b.txt');
	told.moved = await until(iterator, ['delete d/', 'add e/moved/', 'add e/moved/b.txt'], may);
	await dir.write('e/moved/b.txt', 'xy');
	told.written_moved = await until(iterator, ['update e/moved/b.txt'], may);
	await dir.rename('a.txt', 'renamed.txt');
	told.renamed = await until(iterator, ['delete a.txt', 'add renamed.txt'], may);
	await dir.symlink('link', 'before.txt');
	told.linked = await until(iterator, ['add link'], may);
	// what a link points at isn't watched through it
	await dir.symlink('out', '../outside');
	told.linked_out = await until(iterator, ['add out'], may);
	await dir.remove('link');
	told.unlinked = await until(iterator, ['delete link'], may);
	await dir.remove('e', { recursive: true });
	may.push(...['f/', 'f/g/', 'f/g/c.txt', 'moved/', 'moved/b.txt'].map((at) => `delete e/${at}`));
	told.removed = await until(iterator, ['delete e/'], may);
	await watcher.close();
	return told;
};

const flat = async (/** @type {any} */ { watch }, /** @type {any} */ dir) => {
	await dir.mkdir('old');
	const watcher = await watch.dir(dir);
	const iterator = watcher[Symbol.asyncIterator]();
	await dir.mkdir('new');
	const made = await until(iterator, ['add new/']);
	await dir.write('old/a.txt', 'x');
	await dir.write('new/a.txt', 'x');
	await dir.write('mark.txt', 'x');
	const beneath = await until(iterator, ['add mark.txt']);
	await dir.remove('old', { recursive: true });
	const removed = await until(iterator, ['delete old/']);
	await watcher.close();
	return { made, beneath, removed };
};

/**
 * Directories that can't be watched: one alone, and two whose `rescan`s `max_pending` makes one,
 * which keeps an error, where one of events alone has none.
 * @param {any} ns
 * @param {any} dir
 * @param {(value: unknown, kind?: string) => boolean} is_fs_error
 */
const unwatched = async ({ watch }, dir, is_fs_error) => {
	for (const name of ['locked', 'pair/a', 'pair/b', 'many']) {
		await dir.mkdir(name, { recursive: true });
	}
	const locked = ['locked', 'pair/a', 'pair/b'];
	for (const name of locked) await dir.set_mode(name, 0o000);
	/** The first `rescan` `iterator` gives. */
	const rescan = async (/** @type {AsyncIterator<any>} */ iterator) => {
		for (;;) {
			const { value } = await iterator.next();
			if (value.kind === 'rescan') return value;
		}
	};
	const told = (/** @type {any} */ event) => ({
		event: describe(event),
		path: event.path,
		is_fs_error: is_fs_error(event.error, 'permission_denied'),
		message: event.error.message.replaceAll(dir.path, '{base}').replace(/pair\/[ab]$/, 'pair/_'),
		has_cause: event.error.cause instanceof Error
	});
	const one = await watch.dir(dir, { recursive: true });
	const iterator = one[Symbol.asyncIterator]();
	/** @type {Array<any>} */
	const alone = [];
	while (!alone.some((event) => event.path === 'locked')) alone.push(await rescan(iterator));
	// the watch goes on for everything else
	await dir.write('beside.txt', 'x');
	while ((await iterator.next()).value.path !== 'beside.txt');
	await one.close();
	const two = await watch.dir(dir.dir('pair'), { recursive: true, max_pending: 1 });
	const collapsed = await rescan(two[Symbol.asyncIterator]());
	await two.close();
	for (const name of locked) await dir.set_mode(name, 0o755);
	// each round leaves more unread than the bound, once the watcher has caught up with it
	const many = dir.dir('many');
	const witness = await watch.dir(many);
	const witnessed = witness[Symbol.asyncIterator]();
	const bounded = await watch.dir(many, { max_pending: 1 });
	const bounded_events = bounded[Symbol.asyncIterator]();
	let overflowed;
	for (let round = 0; overflowed?.kind !== 'rescan'; round++) {
		for (const name of ['a', 'b', 'c']) await many.write(`${name}${round}`, '');
		while ((await witnessed.next()).value.path !== `c${round}`);
		overflowed = (await bounded_events.next()).value;
	}
	await bounded.close();
	await witness.close();
	return {
		alone: told(alone.find((event) => event.path === 'locked')),
		collapsed: told(collapsed),
		overflowed: describe(overflowed),
		overflowed_path: overflowed.path
	};
};

const ends = async (/** @type {any} */ { watch }, /** @type {any} */ dir) => {
	/** What is left to read of a watch that ended. */
	const rest = async (/** @type {AsyncIterator<any>} */ iterator) => {
		const { done, value } = await iterator.next();
		return [done, value === undefined];
	};
	const closed = await (async () => {
		const watcher = await watch.dir(dir);
		const iterator = watcher[Symbol.asyncIterator]();
		const again = thrown(() => watcher[Symbol.asyncIterator]());
		const pending = iterator.next();
		await watcher.close();
		return { again, pending: (await pending).done, rest: await rest(iterator) };
	})();
	const left = await (async () => {
		const watcher = await watch.dir(dir);
		await dir.write('left.txt', 'x');
		for await (const event of watcher) if (event.path === 'left.txt') break;
		return thrown(() => watcher[Symbol.asyncIterator]());
	})();
	const reason = new RangeError('told to');
	const aborted_before = await watch
		.dir(dir, { signal: AbortSignal.abort(reason) })
		.catch((/** @type {unknown} */ error) => error === reason);
	const aborted = await (async () => {
		const controller = new AbortController();
		const watcher = await watch.dir(dir, { signal: controller.signal });
		const iterator = watcher[Symbol.asyncIterator]();
		const pending = iterator.next();
		controller.abort(reason);
		const result = { pending: (await pending).done, rest: await rest(iterator) };
		await watcher.close();
		return result;
	})();
	const gone = async (/** @type {() => Promise<unknown>} */ act) => {
		await dir.mkdir('root');
		const watcher = await watch.dir(dir.dir('root'));
		const iterator = watcher[Symbol.asyncIterator]();
		await dir.write('root/a.txt', 'x');
		const first = await until(iterator, ['add a.txt']);
		await act();
		/** @type {any} */
		let error;
		try {
			while (!(await iterator.next()).done);
		} catch (caught) {
			error = caught;
		}
		return {
			first,
			kind: error?.kind,
			message: error?.message.replaceAll(dir.path, '{base}'),
			cause: error?.cause?.message.replaceAll(dir.path, '{base}'),
			rest: await rest(iterator),
			closed: (await watcher.close()) === undefined
		};
	};
	return {
		closed,
		left,
		aborted_before,
		aborted,
		removed: await gone(() => dir.remove('root', { recursive: true })),
		moved: await gone(() => dir.rename('root', 'elsewhere')),
		replaced: await gone(async () => {
			await dir.rename('root', 'aside');
			await dir.symlink('root', 'aside');
			// a change in the one moved, which Node's watch can need to notice the link
			await dir.write('aside/b.txt', 'x');
		})
	};
};

/** @type {Record<string, (ns: any, dir: any, is_fs_error: any) => Promise<unknown>>} */
const SCENARIOS = { shape, options, handles, events, flat, unwatched, ends };

/**
 * `watch`'s shapes, options, handles, events, and endings, each scenario named by its argument
 * and run in `scratch`, which starts empty. Every step waits for the events it names.
 * @param {typeof import('../../../../../../src/lib/watch.ts')} ns
 * @param {Array<string>} rest
 * @param {(value: unknown) => void} _print
 * @param {(module: string) => Promise<any>} load
 */
export default async (ns, [name], _print, load) => {
	const { fs } = await load('fs');
	const { is_fs_error } = await load('fs_error');
	return SCENARIOS[name](ns, await fs.open_dir(`${fs.project.path}/scratch`), is_fs_error);
};
