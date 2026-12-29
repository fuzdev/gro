import { describe, thrown } from '../describe.js';
import { replay, walk } from './fs_walk.js';
import { FOUND } from './fs_walks_found.js';

// The fs host module over the tree under `fs/`, a directory of the project: files (an empty
// one, a large one, one whose bytes aren't all UTF-8), a subdirectory, a directory of names
// whose UTF-8 order isn't their UTF-16 order, and symlinks that stay inside, climb out, are
// absolute, and dangle; and a unix socket at `fs/socket` for the case that names it, which
// the case's runner makes, since git holds none. Each path a value or an error names is shown
// with the project's path as `{project}`, since the path the cases run in is the machine's.

/** @type {string} */
let project = '';

/** `text` with the project's path as `{project}`. */
const relative = (/** @type {string} */ text) => text.split(project).join('{project}');

/** The last name of `path`, an absolute path. */
const name_of = (/** @type {string} */ path) => path.slice(path.lastIndexOf('/') + 1);

/** What an op's error is to a program, as data. */
const show_error = (/** @type {any} */ error) => {
	if (!(error instanceof Error)) return { not_an_error: typeof error };
	const { constructor, message, kind, path } = error;
	return {
		class: constructor?.name,
		message: relative(message),
		kind,
		path: typeof path === 'string' ? relative(path) : path
	};
};

/** A sum of `units`, each a byte or a UTF-16 code unit, times its place, to tell contents apart. */
const sum_of = (/** @type {ArrayLike<number>} */ units) => {
	let sum = 0;
	for (let i = 0; i < units.length; i++) sum = (sum + (i + 1) * units[i]) % 1_000_000_007;
	return sum;
};

/** The UTF-16 code units of `text`. */
const units_of = (/** @type {string} */ text) => Array.from(text, (_, i) => text.charCodeAt(i));

/** What an op returned or settled to, as data. */
const show_value = (/** @type {any} */ value) => {
	if (typeof value === 'string') {
		// the project's path swapped out first, so how a value shows doesn't depend on its length
		const text = relative(value);
		if (text.length <= 100) return text;
		return { text: text.length, sum: sum_of(units_of(text)), start: text.slice(0, 11) };
	}
	if (value === null || typeof value !== 'object') return value;
	if (value instanceof Uint8Array) {
		return {
			bytes: value.length,
			plain: Object.getPrototypeOf(value) === Uint8Array.prototype,
			sum: sum_of(value),
			start: Array.from(value.subarray(0, 4))
		};
	}
	if ('done' in value) return { done: value.done, value: show_value(value.value) };
	if (typeof value.name === 'string') return { name: value.name, kind: value.kind };
	if (typeof value.next === 'function') return 'a listing';
	if (typeof value.path === 'string') {
		return { handle: relative(value.path), writes: typeof value.write === 'function' };
	}
	const { kind, size, mtime_ms, mode } = value;
	return {
		kind,
		// a directory's size is its filesystem's
		size: kind === 'file' ? size : typeof size,
		mtime_ms: typeof mtime_ms,
		mode: typeof mode
	};
};

/**
 * How `call` ended: it threw, returned, or returned a promise that settled, each shown, so a
 * refusal that throws at the call is told from one that rejects.
 */
const outcome = async (/** @type {() => unknown} */ call) => {
	let value;
	try {
		value = call();
	} catch (error) {
		return { threw: show_error(error) };
	}
	if (!(value instanceof Promise)) return { returned: show_value(value) };
	try {
		return { resolved: show_value(await value) };
	} catch (error) {
		return { rejected: show_error(error) };
	}
};

/**
 * How `call` ended, an error shown by its class alone: a refused receiver's message is the
 * engine's on Node, where a private field's read refuses it, and the host's on gro.
 */
const class_outcome = async (/** @type {() => unknown} */ call) => {
	const ended = /** @type {Record<string, any>} */ (await outcome(call));
	const [how, shown] = Object.entries(ended)[0] ?? [];
	return { [String(how)]: shown?.class ?? shown };
};

/** Each of `calls`, by its label, as it ended. */
const outcomes = async (
	/** @type {Record<string, () => unknown>} */ calls,
	/** @type {typeof outcome} */ end = outcome
) => {
	/** @type {Record<string, unknown>} */
	const ended = {};
	for (const [label, call] of Object.entries(calls)) ended[label] = await end(call);
	return ended;
};

/**
 * How a listing ended, iterated by hand: each entry, then how it ended, `done` or the
 * rejection, and what one more `next()` settles to.
 */
const drain = async (/** @type {AsyncIterator<unknown>} */ listing) => {
	/** @type {Array<unknown>} */
	const entries = [];
	for (let i = 0; i < 100; i++) {
		let result;
		try {
			result = await listing.next();
		} catch (error) {
			return { entries, rejected: show_error(error), after: show_value(await listing.next()) };
		}
		if (result.done) {
			return { entries, done: show_value(result.value), after: show_value(await listing.next()) };
		}
		entries.push(show_value(result.value));
	}
	return { entries, unfinished: true };
};

/** How a listing `call` made ended: whether the call returned, then how it drained. */
const listed = async (/** @type {() => any} */ call) => {
	let listing;
	try {
		listing = call();
	} catch (error) {
		return { threw: show_error(error) };
	}
	return { returned: typeof listing, ...(await drain(listing)) };
};

/** The paths beneath the tree each read is asked for. */
const PATHS = [
	'a.txt',
	'sub',
	'sub/b.txt',
	'link_file',
	'link_dir',
	'link_dir/b.txt',
	'link_up',
	'escape',
	'absolute',
	'dangling',
	'missing',
	'missing/x',
	'a.txt/',
	'a.txt/x',
	'sub/',
	'sub/.',
	'sub/..',
	'sub/../a.txt',
	'link_dir/..',
	'.',
	'',
	'..',
	'../fs/a.txt',
	'sub/../../x',
	'/etc/hostname',
	'./a.txt',
	'sub//b.txt',
	'empty.txt',
	'large.txt',
	'mixed.bin',
	'order',
	'order/link'
];

/** The symlinks the case's runner makes in `scratch/`. */
const LINKS = ['dangling', 'to_sub', 'to_file', 'escape', 'absolute'];

/**
 * A handle on `scratch/`, which the case's runner made empty but for its symlinks and the run
 * may write, holding `a.txt` and `sub/b.txt`, made through the handle.
 * @param {typeof import('../../../../../../src/lib/fs.ts')} ns
 */
const open_scratch = async (ns) => {
	const dir = await ns.fs.open_dir(`${project}/scratch`);
	await dir.mkdir('sub');
	await dir.write('a.txt', 'a');
	await dir.write('sub/b.txt', 'b');
	return dir;
};

/**
 * The tree beneath `dir`, each entry's path, kind, and a file's text, a symlink not followed,
 * so what an op left is shown with how it ended.
 * @param {import('../../../../../../src/lib/fs.ts').FsDir} dir
 * @param {string} [at]
 * @returns {Promise<Array<string>>}
 */
const tree = async (dir, at = '') => {
	/** @type {Array<string>} */
	const shown = [];
	for await (const entry of dir.list(at)) {
		const path = at === '' ? entry.name : `${at}/${entry.name}`;
		if (entry.kind === 'directory') {
			shown.push(`${path}/`, ...(await tree(dir, path)));
		} else if (entry.kind === 'file') {
			shown.push(`${path}: ${await dir.read_text(path)}`);
		} else {
			shown.push(`${path} (${entry.kind})`);
		}
	}
	return shown;
};

/** What a step prints as its tree when it's the tree before the step. */
const UNCHANGED = 'unchanged';

/**
 * The tree beneath `dir` before `calls`, as `before`, then each of `calls` through `dir`, by its
 * label, in order, as it ended, and the tree after it, or `UNCHANGED` when it's the tree before
 * the call, so a row spells out only a change. A difference `cases.json` names at a row whose
 * tree isn't Node's carries into each later `UNCHANGED`, so it sits on its scenario's last row.
 * @param {import('../../../../../../src/lib/fs.ts').FsDir} dir
 * @param {Record<string, () => unknown>} calls
 */
const steps = async (dir, calls) => {
	if (Object.hasOwn(calls, 'before'))
		throw new Error('`before` is the tree before the steps, not a label');
	let before = await tree(dir);
	/** @type {Record<string, unknown>} */
	const ended = { before };
	for (const [label, call] of Object.entries(calls)) {
		const ending = await outcome(call);
		const after = await tree(dir);
		const unchanged =
			after.length === before.length && after.every((line, i) => line === before[i]);
		ended[label] = { ...ending, tree: unchanged ? UNCHANGED : after };
		before = after;
	}
	return ended;
};

/** A name longer than Linux's `NAME_MAX`, which no path may hold. */
const LONG_NAME = 'n'.repeat(256);

/**
 * `call` with `dir`'s `shut/` given `mode`, then given back its bits, so the tree after it lists.
 * Its rows come last in their scenario, so an outcome the user's permissions decide can't move an
 * earlier row's tree. The modes refuse only a user they bind, which the differential and the
 * oracle check before any case runs.
 * @param {import('../../../../../../src/lib/fs.ts').FsDir} dir
 * @param {number} mode
 * @param {() => Promise<unknown>} call
 */
const shut = (dir, mode, call) => async () => {
	await dir.set_mode('shut', mode);
	try {
		return await call();
	} finally {
		await dir.set_mode('shut', 0o755);
	}
};

/**
 * The scenarios of the fs module, by name, each run in the project the fixtures are, whose
 * `fs/` directory holds the tree.
 * @type {Record<string, (ns: typeof import('../../../../../../src/lib/fs.ts'), rest: Array<string>, print: (value: unknown) => void) => Promise<unknown> | unknown>}
 */
const SCENARIOS = {
	// the namespace, the root, its functions, a handle, and the handles' prototypes
	shape: async (ns) => {
		const { fs } = ns;
		const dir = fs.project;
		const read_only = dir.readonly();
		const dir_prototype = Object.getPrototypeOf(dir);
		const read_prototype = Object.getPrototypeOf(read_only);
		const info = await dir.stat('fs/a.txt');
		const listing = dir.list('fs/sub');
		const result = /** @type {any} */ (await listing.next());
		const bytes = await dir.read('fs/a.txt');
		return {
			namespace: describe(ns),
			fs: describe(fs),
			fs_prototype: Object.getPrototypeOf(fs),
			functions: ['open_dir', 'real_path', 'temp_dir'].map((name) => {
				const fn = /** @type {any} */ (fs)[name];
				return { name, shape: describe(fn), length: fn.length, name_of: fn.name };
			}),
			project_is_the_cwd: relative(dir.path),
			dir: describe(dir),
			read_only: describe(read_only),
			extends: Object.getPrototypeOf(dir_prototype) === read_prototype,
			read_prototype_prototype: Object.getPrototypeOf(read_prototype),
			methods: [
				['stat', read_prototype],
				['stat_sync', read_prototype],
				['exists', read_prototype],
				['exists_sync', read_prototype],
				['dir', read_prototype],
				['read', read_prototype],
				['read_text', read_prototype],
				['read_if_exists', read_prototype],
				['read_text_if_exists', read_prototype],
				['read_text_sync', read_prototype],
				['read_link', read_prototype],
				['list', read_prototype],
				['dir', dir_prototype],
				['readonly', dir_prototype]
			].map(([name, prototype]) => {
				const method = /** @type {any} */ (prototype)[/** @type {string} */ (name)];
				return {
					name,
					length: method.length,
					name_of: method.name,
					frozen: Object.isFrozen(method)
				};
			}),
			same_root: fs.project === fs.project,
			thenable: 'then' in dir || 'then' in fs,
			info_keys: Object.keys(info ?? {}),
			info_null_prototype: Object.getPrototypeOf(info) === null,
			listing: describe(listing),
			listing_methods: ['next', 'return', 'throw'].map((name) => {
				const method = /** @type {any} */ (listing)[name];
				return { name, length: method.length, name_of: method.name };
			}),
			listing_iterates_itself: listing[Symbol.asyncIterator]() === listing,
			listing_iterator_name: listing[Symbol.asyncIterator].name,
			result_keys: Object.keys(result),
			result_null_prototype: Object.getPrototypeOf(result) === null,
			entry: describe(result.value),
			entry_object_prototype: Object.getPrototypeOf(result.value) === Object.prototype,
			bytes: describe(bytes),
			property_write: thrown(() => {
				/** @type {any} */ (dir).path = '/';
			}),
			fs_write: thrown(() => {
				/** @type {any} */ (fs).project = null;
			}),
			method_write: thrown(() => {
				/** @type {any} */ (read_prototype).stat = null;
			}),
			new_stat: thrown(() => new /** @type {any} */ (dir.stat)('fs/a.txt')),
			read_only_writes: 'write' in read_only
		};
	},
	// `stat`, `stat_sync`, `exists`, and `exists_sync` of each path beneath the tree's handle,
	// and `stat` without following a final symlink
	stat: async (ns) => {
		const tree = ns.fs.project.dir('fs');
		/** @type {Record<string, unknown>} */
		const ended = {};
		for (const path of PATHS) {
			ended[path] = await outcomes({
				stat: () => tree.stat(path),
				stat_sync: () => tree.stat_sync(path),
				exists: () => tree.exists(path),
				exists_sync: () => tree.exists_sync(path),
				keep: () => tree.stat(path, { follow: false })
			});
		}
		return ended;
	},
	// each whole-file read and `read_link` of each path beneath the tree's handle
	read: async (ns) => {
		const tree = ns.fs.project.dir('fs');
		/** @type {Record<string, unknown>} */
		const ended = {};
		for (const path of PATHS) {
			ended[path] = await outcomes({
				read: () => tree.read(path),
				read_text: () => tree.read_text(path),
				read_if_exists: () => tree.read_if_exists(path),
				read_text_if_exists: () => tree.read_text_if_exists(path),
				read_text_sync: () => tree.read_text_sync(path),
				read_link: () => tree.read_link(path)
			});
		}
		// a final symlink named with a trailing `/` is followed, so no symlink is left to read
		ended.links_followed = await outcomes({
			to_a_directory: () => tree.read_link('link_dir/'),
			out: () => tree.read_link('escape/'),
			to_a_file: () => tree.read_link('link_file/')
		});
		// the bytes are the program's own: each read a buffer of its own
		const first = await tree.read('a.txt');
		const second = await tree.read('a.txt');
		first[0] = 0;
		ended.own_bytes = {
			distinct: first.buffer !== second.buffer,
			// a plain `ArrayBuffer`, never a shared one, as the module's types say
			buffer_kind: Object.prototype.toString.call(first.buffer),
			whole_buffer: first.byteOffset === 0 && first.buffer.byteLength === first.length,
			second: Array.from(second)
		};
		return ended;
	},
	// listings of each directory beneath the tree's handle, each failure at the first `next()`
	list: async (ns) => {
		const tree = ns.fs.project.dir('fs');
		/** @type {Record<string, unknown>} */
		const ended = {};
		for (const path of PATHS) ended[path] = await listed(() => tree.list(path));
		ended.no_path = await listed(() => tree.list());
		ended.undefined_path = await listed(() => tree.list(undefined));
		// a listing of the handle's own directory, by `for await`
		/** @type {Array<unknown>} */
		const iterated = [];
		for await (const entry of tree.list('order')) iterated.push(show_value(entry));
		ended.for_await = iterated;
		return ended;
	},
	// the iterator `list` returns, used every way: its work waits for its first `next()`, a
	// `return` or a `throw` ends it, as an async generator's does
	listing: async (ns) => {
		const tree = ns.fs.project.dir('fs');
		/** @type {Record<string, unknown>} */
		const ended = {};
		const returned_first = tree.list('missing');
		ended.returned_first = {
			returned: show_value(await returned_first.return(5)),
			after: show_value(await returned_first.next())
		};
		const thrown_first = tree.list('missing');
		const thrown = new Error('thrown in');
		ended.thrown_first = {
			thrown: await thrown_first.throw(thrown).then(show_value, (error) => error === thrown),
			after: show_value(await thrown_first.next())
		};
		const midway = tree.list('sub');
		ended.returned_midway = {
			first: show_value(await midway.next()),
			returned: show_value(await midway.return(undefined)),
			after: show_value(await midway.next())
		};
		const thrown_midway = tree.list('order');
		await thrown_midway.next();
		ended.thrown_midway = {
			thrown: await thrown_midway.throw(thrown).then(show_value, (error) => error === thrown),
			after: show_value(await thrown_midway.next())
		};
		// a `break` and a throw out of `for await` end the listing through its `return`
		const broken = tree.list('order');
		/** @type {Array<unknown>} */
		const before_break = [];
		for await (const entry of broken) {
			before_break.push(show_value(entry));
			if (before_break.length === 2) break;
		}
		ended.broken = { before_break, after: show_value(await broken.next()) };
		const thrown_out = tree.list('order');
		try {
			for await (const entry of thrown_out) {
				void entry;
				throw thrown;
			}
		} catch (error) {
			ended.thrown_out = { caught: error === thrown, after: show_value(await thrown_out.next()) };
		}
		// calls made before any settles settle in order
		const raced = tree.list('sub');
		ended.raced = (await Promise.all([raced.next(), raced.next(), raced.next()])).map(show_value);
		// two listings of one directory are two iterations
		const one = tree.list('sub');
		const two = tree.list('sub');
		ended.two = [show_value(await one.next()), show_value(await two.next())];
		return ended;
	},
	// a unix socket, the case's runner's: no read reads it, `stat` and a listing show it
	special: async (ns) => {
		const tree = ns.fs.project.dir('fs');
		return {
			reads: await outcomes({
				read: () => tree.read('socket'),
				read_text: () => tree.read_text('socket'),
				read_if_exists: () => tree.read_if_exists('socket'),
				read_text_if_exists: () => tree.read_text_if_exists('socket'),
				read_text_sync: () => tree.read_text_sync('socket'),
				read_link: () => tree.read_link('socket'),
				stat: () => tree.stat('socket'),
				directory: () => tree.read('sub'),
				directory_text_sync: () => tree.read_text_sync('sub/')
			}),
			listed: await listed(() => tree.list())
		};
	},
	// handles narrowed from the project's and from each other, and what each reads
	dir: async (ns) => {
		const { fs } = ns;
		const tree = fs.project.dir('fs');
		const read_only = tree.readonly();
		/** @type {Record<string, unknown>} */
		const ended = {};
		for (const path of PATHS) {
			ended[path] = await outcomes({
				dir: () => tree.dir(path),
				read_only: () => read_only.dir(path)
			});
		}
		const sub = tree.dir('link_dir');
		ended.through_a_link = await outcomes({
			path: () => sub.path,
			read: () => sub.stat('b.txt'),
			up: () => sub.stat('..'),
			narrower: () => sub.dir('.').stat('b.txt')
		});
		ended.read_only_of_read_only = await outcome(() => read_only.dir('sub').dir('.'));
		return ended;
	},
	// directories opened by absolute path inside the project
	open_dir: async (ns) => {
		const { fs } = ns;
		const root = fs.project.path;
		return outcomes({
			project: () => fs.open_dir(root),
			tree: () => fs.open_dir(`${root}/fs`),
			sub: () => fs.open_dir(`${root}/fs/sub/`),
			dotted: () => fs.open_dir(`${root}/fs/sub/../sub/.`),
			// a `..` resolves after the name before it, as `realpath` resolves it
			up_from_missing: () => fs.open_dir(`${root}/fs/missing/..`),
			up_from_a_file: () => fs.open_dir(`${root}/fs/a.txt/..`),
			// a `..` above the project, back into it
			reentering: () => fs.open_dir(`${root}/fs/../../${name_of(root)}/fs/sub`),
			through_a_link: () => fs.open_dir(`${root}/fs/link_dir`),
			then_read: async () => (await fs.open_dir(`${root}/fs`)).stat('sub/b.txt'),
			file: () => fs.open_dir(`${root}/fs/a.txt`),
			link_to_a_file: () => fs.open_dir(`${root}/fs/link_file`),
			missing: () => fs.open_dir(`${root}/fs/missing`),
			dangling: () => fs.open_dir(`${root}/fs/dangling`),
			relative: () => fs.open_dir('fs'),
			empty: () => fs.open_dir(''),
			not_a_string: () => fs.open_dir(/** @type {any} */ (1)),
			nul: () => fs.open_dir(`${root}/a\0b`),
			lone_surrogate: () => fs.open_dir(`${root}/\uD800`)
		});
	},
	// a directory outside every root the run reads: refused on gro, also when nothing is
	// there, where Node opens what's there
	open_dir_outside: async (ns) => {
		const { fs } = ns;
		return outcomes({
			missing: () => fs.open_dir('/no_such_directory_of_the_fixtures')
		});
	},
	// real paths inside the project
	real_path: async (ns) => {
		const { fs } = ns;
		const root = fs.project.path;
		return outcomes({
			file: () => fs.real_path(`${root}/fs/a.txt`),
			link: () => fs.real_path(`${root}/fs/link_file`),
			through_a_link: () => fs.real_path(`${root}/fs/link_dir/b.txt`),
			climbing_link: () => fs.real_path(`${root}/fs/link_up`),
			dir: () => fs.real_path(`${root}/fs/sub/`),
			dangling: () => fs.real_path(`${root}/fs/dangling`),
			up_from_missing: () => fs.real_path(`${root}/fs/missing/..`),
			up_from_a_file: () => fs.real_path(`${root}/fs/a.txt/..`),
			// a symlink to a file, so the `..` after it finds no directory
			up_from_a_link_to_a_file: () => fs.real_path(`${root}/fs/link_up/..`),
			reentering: () => fs.real_path(`${root}/../${name_of(root)}/fs/a.txt`),
			missing: () => fs.real_path(`${root}/fs/missing`),
			through_a_file: () => fs.real_path(`${root}/fs/a.txt/x`),
			relative: () => fs.real_path('fs/a.txt'),
			not_a_string: () => fs.real_path(/** @type {any} */ (null))
		});
	},
	// paths that are none, each a `TypeError`, thrown by a sync op and rejected by an async one
	arguments: async (ns) => {
		const tree = ns.fs.project.dir('fs');
		/** @type {Array<[string, unknown]>} */
		const paths = [
			['a number', 1],
			['undefined', undefined],
			['null', null],
			['a boxed string', new String('a.txt')],
			['a symbol', Symbol('a.txt')],
			['a NUL', 'a\0.txt'],
			['a lone surrogate', 'a\uD800.txt']
		];
		/** @type {Record<string, unknown>} */
		const ended = {};
		for (const [what, path] of paths) {
			const given = /** @type {any} */ (path);
			ended[what] = await outcomes({
				stat: () => tree.stat(given),
				stat_sync: () => tree.stat_sync(given),
				exists: () => tree.exists(given),
				exists_sync: () => tree.exists_sync(given),
				dir: () => tree.dir(given),
				read: () => tree.read(given),
				read_text_sync: () => tree.read_text_sync(given),
				read_link: () => tree.read_link(given),
				list: () => tree.list(given).next()
			});
		}
		return ended;
	},
	// a method called on what isn't a handle of its kind
	receiver: async (ns) => {
		const { fs } = ns;
		const dir = fs.project;
		const read_only = dir.readonly();
		const read_prototype = /** @type {any} */ (Object.getPrototypeOf(read_only));
		const dir_prototype = /** @type {any} */ (Object.getPrototypeOf(dir));
		const listing_prototype = /** @type {any} */ (Object.getPrototypeOf(dir.list()));
		/** @type {Array<[string, unknown]>} */
		const receivers = [
			['undefined', undefined],
			['an object', {}],
			['a look-alike', Object.create(dir_prototype)],
			['a proxy', new Proxy(dir, {})],
			['the prototype', read_prototype]
		];
		/** @type {Record<string, unknown>} */
		const ended = {};
		for (const [what, receiver] of receivers) {
			ended[what] = await outcomes(
				{
					stat: () => Reflect.apply(read_prototype.stat, receiver, ['fs']),
					stat_sync: () => Reflect.apply(read_prototype.stat_sync, receiver, ['fs']),
					dir: () => Reflect.apply(read_prototype.dir, receiver, ['fs']),
					readonly: () => Reflect.apply(dir_prototype.readonly, receiver, []),
					read: () => Reflect.apply(read_prototype.read, receiver, ['fs/a.txt']),
					read_text_sync: () =>
						Reflect.apply(read_prototype.read_text_sync, receiver, ['fs/a.txt']),
					read_link: () => Reflect.apply(read_prototype.read_link, receiver, ['fs/link_file']),
					// the receiver is read at the first `next()`, as the Node module's is
					list: () => Reflect.apply(read_prototype.list, receiver, ['fs']).next(),
					next: () => Reflect.apply(listing_prototype.next, receiver, []),
					return: () => Reflect.apply(listing_prototype.return, receiver, [1]),
					throw: () => Reflect.apply(listing_prototype.throw, receiver, [1])
				},
				class_outcome
			);
		}
		// the write ops' own `dir` and `readonly` refuse a read-only handle
		ended.read_only = await outcomes(
			{
				dir: () => Reflect.apply(dir_prototype.dir, read_only, ['fs']),
				readonly: () => Reflect.apply(dir_prototype.readonly, read_only, [])
			},
			class_outcome
		);
		// the root's functions take no receiver
		const { open_dir } = fs;
		ended.detached = await outcome(() => open_dir(dir.path));
		return ended;
	},
	// `write` of each kind of path, data, and option, through a handle on `scratch/`
	write: async (ns) => {
		const dir = await open_scratch(ns);
		return steps(dir, {
			new: () => dir.write('new.txt', 'new'),
			replaces: () => dir.write('a.txt', 'replaced'),
			create_new: () => dir.write('made.txt', 'made', { create_new: true }),
			create_new_again: () => dir.write('made.txt', 'again', { create_new: true }),
			create_new_truthy: () =>
				dir.write('made.txt', 'again', /** @type {any} */ ({ create_new: 1 })),
			create_new_falsy: () =>
				dir.write('made.txt', 'falsy', /** @type {any} */ ({ create_new: 0 })),
			create_new_on_a_directory: () => dir.write('sub', 'x', { create_new: true }),
			create_new_on_its_own_directory: () => dir.write('', 'x', { create_new: true }),
			create_new_on_a_dangling_link: () => dir.write('dangling', 'x', { create_new: true }),
			a_directory: () => dir.write('sub', 'x'),
			a_directory_slashed: () => dir.write('sub/', 'x'),
			its_own_directory: () => dir.write('', 'x'),
			dot: () => dir.write('.', 'x'),
			a_trailing_slash: () => dir.write('slashed.txt/', 'x'),
			a_missing_parent: () => dir.write('missing/x.txt', 'x'),
			through_a_file: () => dir.write('a.txt/x', 'x'),
			a_link_to_a_file_by_default: () => dir.write('to_file', 'x'),
			through_a_link_to_a_file: () => dir.write('to_file', 'linked', { follow: true }),
			through_a_link_to_a_directory: () => dir.write('to_sub/c.txt', 'c'),
			up_and_back: () => dir.write('sub/../up.txt', 'up'),
			a_link_out_by_default: () => dir.write('escape', 'x'),
			a_link_out: () => dir.write('escape', 'x', { follow: true }),
			an_absolute_link: () => dir.write('absolute', 'x', { follow: true }),
			above: () => dir.write('../x.txt', 'x'),
			absolute: () => dir.write('/x.txt', 'x'),
			bytes: () => dir.write('bytes.bin', new Uint8Array([104, 105])),
			part_of_a_buffer: () =>
				dir.write('part.bin', new Uint8Array([0, 104, 105, 0]).subarray(1, 3)),
			empty: () => dir.write('empty.txt', ''),
			lone_surrogate: async () => {
				await dir.write('surrogate.txt', 'a\uD800b');
				return Array.from(await dir.read('surrogate.txt')).join(' ');
			},
			mode: async () => {
				await dir.write('mode.txt', 'x', { mode: 0o640 });
				return (await dir.stat('mode.txt'))?.mode;
			},
			// the sticky bit, which a write leaves, where it clears a setuid or setgid bit itself
			mode_masked: async () => {
				await dir.write('masked.txt', 'x', { mode: 0o1640 });
				return (await dir.stat('masked.txt'))?.mode;
			},
			mode_undefined: () => dir.write('undefined_mode.txt', 'x', { mode: undefined }),
			// a final link is refused by default, a dangling one's target left unmade
			a_dangling_link_by_default: () => dir.write('dangling', 'x'),
			// the dangling link's target, made beneath the handle
			a_dangling_link: () => dir.write('dangling', 'through the link', { follow: true }),
			// `create_new` follows none, whatever `follow` says
			create_new_on_a_link_follow: () =>
				dir.write('to_file', 'x', { create_new: true, follow: true }),
			...Object.fromEntries(
				/** @type {Array<[string, unknown]>} */ ([
					['a number', 1],
					['null', null],
					['an array', [104]],
					['a Uint16Array', new Uint16Array([104])],
					['a DataView', new DataView(new ArrayBuffer(1))],
					['an ArrayBuffer', new ArrayBuffer(1)],
					['a boxed string', new String('x')]
				]).map(([what, data]) => [
					`data ${what}`,
					() => dir.write('data.txt', /** @type {any} */ (data))
				])
			),
			...Object.fromEntries(
				/** @type {Array<[string, unknown]>} */ ([
					['a string', '755'],
					['a fraction', 1.5],
					['negative', -1],
					['too large', 0o10000],
					['NaN', NaN],
					['null', null]
				]).map(([what, mode]) => [
					`mode ${what}`,
					() => dir.write('mode_refused.txt', 'x', /** @type {any} */ ({ mode }))
				])
			)
		});
	},
	// `write` with `atomic` of each kind of path and option, through a handle on `scratch/`, the
	// tree after each, where it changed, showing no fresh file left beside what it replaced
	write_atomic: async (ns) => {
		const dir = await open_scratch(ns);
		const atomic = { atomic: true };
		const long = 'l'.repeat(120) + '\u00e9'.repeat(60);
		return steps(dir, {
			new: () => dir.write('new.txt', 'new', atomic),
			replaces: () => dir.write('a.txt', 'replaced', atomic),
			keeps_the_mode: async () => {
				await dir.set_mode('a.txt', 0o600);
				await dir.write('a.txt', 'kept', atomic);
				return (await dir.stat('a.txt'))?.mode;
			},
			// as they are, where a mode given or the default is less the umask
			keeps_the_mode_as_it_is: async () => {
				await dir.set_mode('a.txt', 0o777);
				await dir.write('a.txt', 'kept wide', atomic);
				return (await dir.stat('a.txt'))?.mode;
			},
			a_given_mode: async () => {
				await dir.write('a.txt', 'given', { atomic: true, mode: 0o640 });
				return (await dir.stat('a.txt'))?.mode;
			},
			a_new_file_s_mode: async () => {
				await dir.write('mode.txt', 'x', { atomic: true, mode: 0o640 });
				return (await dir.stat('mode.txt'))?.mode;
			},
			in_a_subdirectory: () => dir.write('sub/b.txt', 'sub', atomic),
			through_a_link_to_a_directory: () => dir.write('to_sub/c.txt', 'c', atomic),
			bytes: () => dir.write('bytes.bin', new Uint8Array([104, 105]), atomic),
			empty: () => dir.write('a.txt', '', atomic),
			truthy: () => dir.write('a.txt', 'truthy', /** @type {any} */ ({ atomic: 1 })),
			// the fresh file's name is cut to fit beside a long name
			a_long_name: async () => {
				await dir.write(long, 'long', atomic);
				await dir.write(long, 'longer', atomic);
				return dir.read_text(long);
			},
			a_link_to_a_file: () => dir.write('to_file', 'x', atomic),
			a_link_to_a_file_follow: () => dir.write('to_file', 'x', { ...atomic, follow: true }),
			a_dangling_link: () => dir.write('dangling', 'x', atomic),
			a_link_out: () => dir.write('escape', 'x', atomic),
			a_directory: () => dir.write('sub', 'x', atomic),
			a_directory_slashed: () => dir.write('sub/', 'x', atomic),
			its_own_directory: () => dir.write('', 'x', atomic),
			dot: () => dir.write('.', 'x', atomic),
			a_trailing_slash: () => dir.write('slashed.txt/', 'x', atomic),
			a_missing_parent: () => dir.write('missing/x.txt', 'x', atomic),
			through_a_file: () => dir.write('a.txt/x', 'x', atomic),
			above: () => dir.write('../x.txt', 'x', atomic),
			with_create_new: () => dir.write('a.txt', 'x', { atomic: true, create_new: true }),
			with_create_new_and_a_bad_mode: () =>
				dir.write('a.txt', 'x', /** @type {any} */ ({ atomic: true, create_new: true, mode: '7' })),
			with_a_bad_mode: () =>
				dir.write('a.txt', 'x', /** @type {any} */ ({ atomic: true, mode: '7' })),
			bad_data: () => dir.write('a.txt', /** @type {any} */ (1), atomic)
		});
	},
	// `mkdir` of each kind of path and option, through a handle on `scratch/`
	mkdir: async (ns) => {
		const dir = await open_scratch(ns);
		return steps(dir, {
			new: () => dir.mkdir('d'),
			again: () => dir.mkdir('d'),
			exists_ok: () => dir.mkdir('d', { exists_ok: true }),
			recursive_existing: () => dir.mkdir('d', { recursive: true }),
			recursive: () => dir.mkdir('r/s/t', { recursive: true }),
			recursive_again: () => dir.mkdir('r/s/t', { recursive: true }),
			recursive_truthy: () => dir.mkdir('n/o', /** @type {any} */ ({ recursive: 1 })),
			recursive_falsy: () => dir.mkdir('m/o', /** @type {any} */ ({ recursive: 0 })),
			mode: async () => {
				await dir.mkdir('mode_d', { mode: 0o750 });
				return (await dir.stat('mode_d'))?.mode;
			},
			// each directory a recursive `mkdir` makes gets the mode
			mode_recursive: async () => {
				await dir.mkdir('mode_r/s', { recursive: true, mode: 0o710 });
				return `${(await dir.stat('mode_r'))?.mode} ${(await dir.stat('mode_r/s'))?.mode}`;
			},
			// a directory already there keeps its own
			mode_exists_ok: async () => {
				await dir.mkdir('mode_d', { exists_ok: true, mode: 0o700 });
				return (await dir.stat('mode_d'))?.mode;
			},
			// the sticky bit, which a directory would take, masked off
			mode_masked: async () => {
				await dir.mkdir('mode_masked', { mode: 0o1750 });
				return (await dir.stat('mode_masked'))?.mode;
			},
			mode_undefined: () => dir.mkdir('mode_undefined', { mode: undefined }),
			// a mode refused before anything is looked up, an existing directory with `exists_ok` included
			mode_refused_exists_ok: () =>
				dir.mkdir('mode_d', /** @type {any} */ ({ exists_ok: true, mode: 1.5 })),
			mode_negative_zero: async () => {
				await dir.mkdir('mode_z', { mode: -0 });
				const mode = (await dir.stat('mode_z'))?.mode;
				await dir.set_mode('mode_z', 0o700);
				return mode;
			},
			...Object.fromEntries(
				/** @type {Array<[string, unknown]>} */ ([
					['a string', '755'],
					['a fraction', 1.5],
					['negative', -1],
					['too large', 0o10000],
					['NaN', NaN],
					['null', null],
					['a boxed number', new Number(0o700)]
				]).map(([what, mode]) => [
					`mode ${what}`,
					() => dir.mkdir('mode_refused', /** @type {any} */ ({ mode }))
				])
			),
			slashed: () => dir.mkdir('slashed/'),
			a_missing_parent: () => dir.mkdir('missing/x'),
			a_file: () => dir.mkdir('a.txt'),
			a_file_exists_ok: () => dir.mkdir('a.txt', { exists_ok: true }),
			a_file_recursive: () => dir.mkdir('a.txt', { recursive: true }),
			through_a_file: () => dir.mkdir('a.txt/x'),
			through_a_file_recursive: () => dir.mkdir('a.txt/x/y', { recursive: true }),
			its_own_directory: () => dir.mkdir(''),
			its_own_directory_exists_ok: () => dir.mkdir('', { exists_ok: true }),
			its_own_directory_recursive: () => dir.mkdir('.', { recursive: true }),
			a_dangling_link: () => dir.mkdir('dangling'),
			a_dangling_link_exists_ok: () => dir.mkdir('dangling', { exists_ok: true }),
			a_link_to_a_directory: () => dir.mkdir('to_sub'),
			a_link_to_a_directory_exists_ok: () => dir.mkdir('to_sub', { exists_ok: true }),
			a_link_to_a_directory_recursive: () => dir.mkdir('to_sub', { recursive: true }),
			a_link_to_a_file_exists_ok: () => dir.mkdir('to_file', { exists_ok: true }),
			// Node's recursive `mkdir` fails with what its `stat` of the path finds
			a_dangling_link_recursive: () => dir.mkdir('dangling', { recursive: true }),
			// the Node module's `exists_ok` check stats the path as given, its `/` kept
			a_file_slashed_exists_ok: () => dir.mkdir('a.txt/', { exists_ok: true }),
			a_file_slashed_dot_exists_ok: () => dir.mkdir('a.txt/.', { exists_ok: true }),
			a_link_to_a_file_slashed_exists_ok: () => dir.mkdir('to_file/', { exists_ok: true }),
			a_dangling_link_slashed_exists_ok: () => dir.mkdir('dangling/', { exists_ok: true }),
			a_file_slashed_recursive_exists_ok: () =>
				dir.mkdir('a.txt/', { recursive: true, exists_ok: true }),
			// Node's recursive `mkdir` makes the path without its `/`, an entry there no directory
			a_file_slashed_recursive: () => dir.mkdir('a.txt/', { recursive: true }),
			// the Node module's confinement follows a final symlink first, failing as it does
			a_looping_link: () => dir.mkdir('loop'),
			a_link_through_a_file: () => dir.mkdir('thru'),
			through_a_link: () => dir.mkdir('to_sub/new'),
			through_a_link_recursive: () => dir.mkdir('to_sub/x/y', { recursive: true }),
			a_link_out: () => dir.mkdir('escape'),
			a_link_out_exists_ok: () => dir.mkdir('escape', { exists_ok: true }),
			an_absolute_link_exists_ok: () => dir.mkdir('absolute', { exists_ok: true }),
			through_a_link_out: () => dir.mkdir('escape/x', { recursive: true }),
			above: () => dir.mkdir('../x'),
			above_recursive: () => dir.mkdir('sub/../../x', { recursive: true }),
			through_a_dangling_link: () => dir.mkdir('dangling/x'),
			// a mode without the owner's search bit: the first directory made shuts the second out,
			// and its mode is restored after, so the tree can be listed; late, as `shut` rows go, since
			// the user's permissions decide it, but before the row whose tree differs from Node's by design
			mode_recursive_unsearchable: async () => {
				try {
					return await dir.mkdir('mode_u/s', { recursive: true, mode: 0o600 });
				} finally {
					await dir.set_mode('mode_u', 0o700);
				}
			},
			// the Node module's confinement resolves the link to the path it names, and makes that
			through_a_dangling_link_recursive: () => dir.mkdir('dangling/x', { recursive: true })
		});
	},
	// `remove` of each kind of path and option, through a handle on `scratch/`, the links last
	remove: async (ns) => {
		const dir = await open_scratch(ns);
		return steps(dir, {
			a_file: () => dir.remove('a.txt'),
			missing: () => dir.remove('a.txt'),
			missing_ok: () => dir.remove('a.txt', { missing_ok: true }),
			missing_ok_truthy: () => dir.remove('a.txt', /** @type {any} */ ({ missing_ok: 1 })),
			a_missing_parent_missing_ok: () => dir.remove('missing/x', { missing_ok: true }),
			a_full_directory: () => dir.remove('sub'),
			through_a_file: () => dir.write('f', 'f').then(() => dir.remove('f/x')),
			through_a_file_missing_ok: () => dir.remove('f/x', { missing_ok: true }),
			a_file_slashed: () => dir.remove('f/'),
			a_file_slashed_missing_ok: () => dir.remove('f/', { missing_ok: true }),
			a_file_recursive: () => dir.remove('f', { recursive: true }),
			an_empty_directory: () => dir.mkdir('e').then(() => dir.remove('e')),
			an_empty_directory_slashed: () => dir.mkdir('e').then(() => dir.remove('e/')),
			its_own_directory: () => dir.remove(''),
			its_own_directory_dotted: () => dir.remove('sub/..'),
			its_own_directory_missing_ok: () => dir.remove('.', { missing_ok: true }),
			above: () => dir.remove('../x'),
			absolute: () => dir.remove('/x'),
			missing_recursive: () => dir.remove('nothing', { recursive: true }),
			missing_recursive_missing_ok: () =>
				dir.remove('nothing', { recursive: true, missing_ok: true }),
			a_link_to_a_directory_slashed: () => dir.remove('to_sub/'),
			a_link_to_a_directory_slashed_recursive: () => dir.remove('to_sub/', { recursive: true }),
			through_a_link: () => dir.remove('to_sub/b.txt'),
			a_tree: async () => {
				await dir.mkdir('t/u/v', { recursive: true });
				await dir.write('t/f', 'f');
				await dir.write('t/u/v/g', 'g');
				return dir.remove('t/', { recursive: true });
			},
			a_tree_truthy: async () => {
				await dir.mkdir('t/u', { recursive: true });
				return dir.remove('t', /** @type {any} */ ({ recursive: 'yes' }));
			},
			// each link removed, never its target
			a_link_to_a_directory: () => dir.remove('to_sub'),
			a_link_to_a_file: () => dir.remove('to_file', { recursive: true }),
			a_dangling_link: () => dir.remove('dangling'),
			a_link_out: () => dir.remove('escape'),
			an_absolute_link: () => dir.remove('absolute'),
			// a target that's there, so a remove following the link would change the tree
			a_link_to_a_full_directory_recursive: async () => {
				await dir.write('sub/c.txt', 'c');
				await dir.symlink('to_full', 'sub');
				return dir.remove('to_full', { recursive: true });
			},
			a_link_to_a_present_file: async () => {
				await dir.write('a.txt', 'a');
				await dir.symlink('to_a', 'a.txt');
				return dir.remove('to_a');
			}
		});
	},
	// `rename` of each kind of path, through a handle on `scratch/`, the links last
	rename: async (ns) => {
		const dir = await open_scratch(ns);
		return steps(dir, {
			a_file: () => dir.rename('a.txt', 'b.txt'),
			over_a_file: () => dir.write('c.txt', 'c').then(() => dir.rename('b.txt', 'c.txt')),
			into_a_directory: () => dir.rename('c.txt', 'sub/c.txt'),
			back_up: () => dir.rename('sub/c.txt', 'sub/../c.txt'),
			missing: () => dir.rename('missing', 'x'),
			a_missing_destination_parent: () => dir.rename('c.txt', 'missing/x'),
			both_missing: () => dir.rename('missing', 'missing/x'),
			through_a_file_from: () => dir.rename('c.txt/x', 'x'),
			through_a_file_to: () => dir.rename('sub', 'c.txt/x'),
			missing_through_a_file_to: () => dir.rename('missing', 'c.txt/x'),
			a_file_slashed: () => dir.rename('c.txt/', 'x'),
			a_file_over_a_directory: () => dir.mkdir('e').then(() => dir.rename('c.txt', 'e')),
			a_directory_over_a_file: () => dir.rename('e', 'c.txt'),
			a_directory_over_a_full_one: () => dir.rename('e', 'sub'),
			a_directory_over_an_empty_one: () => dir.mkdir('e2').then(() => dir.rename('e', 'e2')),
			a_directory_into_itself: () => dir.rename('sub', 'sub/inner'),
			a_directory_slashed: () => dir.rename('e2/', 'e3'),
			its_own_directory_from: () => dir.rename('', 'x'),
			its_own_directory_to: () => dir.rename('c.txt', '.'),
			its_own_directory_dotted: () => dir.rename('sub/..', 'x'),
			above_from: () => dir.rename('../x', 'y'),
			above_to: () => dir.rename('c.txt', '../y'),
			absolute_to: () => dir.rename('c.txt', '/y'),
			through_a_link_out_from: () => dir.rename('escape/x', 'y'),
			through_a_link_out_to: () => dir.rename('c.txt', 'escape/x'),
			the_same: () => dir.rename('c.txt', 'c.txt'),
			// a symlink named with a trailing `/`: the kernel refuses it, naming its destination
			// since `lstat` with the slash finds the directory it leads to
			a_link_slashed: () => dir.rename('to_sub/', 'moved'),
			through_a_link: () => dir.rename('to_sub/b.txt', 'b.txt'),
			// each link moved, never its target
			a_link_to_a_directory: () => dir.rename('to_sub', 'moved_to_sub'),
			a_dangling_link: () => dir.rename('dangling', 'moved_dangling'),
			a_link_out: () => dir.rename('escape', 'moved_escape'),
			an_absolute_link: () => dir.rename('absolute', 'sub/moved_absolute'),
			// a source in a directory the run can't search: the kernel's rename walks it first, so
			// it's refused `permission_denied` naming `from` when the destination's directory is
			// missing, a directory, or a file named with no symlink on the way; a file reached
			// through a symlink, or a non-directory before it, is `not_a_directory` naming `from`,
			// and any other failure on the way to it, a loop among them, names `to`, as Node's
			// confinement of the destination refuses first. Listing the directory doesn't help;
			// with search alone the source is there.
			a_shut_directory: async () => {
				await dir.mkdir('shut');
				await dir.write('shut/x', 'x');
				await dir.write('plain', 'p');
				await dir.symlink('to_plain', 'plain');
				return dir.symlink('loop', 'loop');
			},
			from_a_shut_directory: shut(dir, 0o000, () => dir.rename('shut/x', 'moved_x')),
			from_a_shut_directory_to_a_missing_parent: shut(dir, 0o000, () =>
				dir.rename('shut/x', 'missing/x')
			),
			from_a_shut_directory_to_a_file_s_child: shut(dir, 0o000, () =>
				dir.rename('shut/x', 'plain/x')
			),
			from_a_shut_directory_through_a_file_to: shut(dir, 0o000, () =>
				dir.rename('shut/x', 'plain/a/x')
			),
			from_a_shut_directory_through_a_link_to_a_file_to: shut(dir, 0o000, () =>
				dir.rename('shut/x', 'to_plain/x')
			),
			from_a_shut_directory_through_a_loop_to: shut(dir, 0o000, () =>
				dir.rename('shut/x', 'loop/x')
			),
			from_a_readable_shut_directory_to_a_missing_parent: shut(dir, 0o600, () =>
				dir.rename('shut/x', 'missing/x')
			),
			from_a_searchable_directory_to_a_missing_parent: shut(dir, 0o100, () =>
				dir.rename('shut/x', 'missing/x')
			)
		});
	},
	// `set_times` of each kind of path, time, and option, through a handle on `scratch/`, each
	// shown by the modification time `stat` reads after it, of the link itself without `follow`
	set_times: async (ns) => {
		const dir = await open_scratch(ns);
		const at = 1_700_000_000_123;
		/** @type {(path: string, times: any, options?: any, read?: string) => () => Promise<unknown>} */
		const set =
			(path, times, options = undefined, read = path) =>
			async () => {
				await dir.set_times(path, times, options);
				const info = await dir.stat(read, { follow: options?.follow ?? true });
				return info?.mtime_ms;
			};
		const ended = await outcomes({
			a_file: set('a.txt', { mtime_ms: at }),
			an_access_time: set('a.txt', { mtime_ms: at + 1, atime_ms: 5 }),
			a_fraction: set('a.txt', { mtime_ms: at + 0.5 }),
			zero: set('a.txt', { mtime_ms: 0 }),
			negative_zero: set('a.txt', { mtime_ms: -0 }),
			a_directory: set('sub', { mtime_ms: at }),
			its_own_directory: set('', { mtime_ms: at }),
			its_own_directory_kept: set('.', { mtime_ms: at + 2 }, { follow: false }),
			a_link_followed: set('to_file', { mtime_ms: at + 3 }, undefined, 'a.txt'),
			a_link_kept: set('to_file', { mtime_ms: at + 4 }, { follow: false }),
			a_link_kept_falsy: set('to_file', { mtime_ms: at + 5 }, { follow: 0 }),
			a_link_null_follow: set('to_file', { mtime_ms: at + 6 }, { follow: null }, 'a.txt'),
			a_link_slashed_kept: set('to_sub/', { mtime_ms: at + 7 }, { follow: false }, 'sub'),
			a_dangling_link: set('dangling', { mtime_ms: at }),
			a_dangling_link_kept: set('dangling', { mtime_ms: at + 8 }, { follow: false }),
			a_link_out: set('escape', { mtime_ms: at }),
			a_link_out_kept: set('escape', { mtime_ms: at + 9 }, { follow: false }),
			an_absolute_link: set('absolute', { mtime_ms: at }),
			an_absolute_link_kept: set('absolute', { mtime_ms: at + 10 }, { follow: false }),
			missing: set('missing', { mtime_ms: at }),
			through_a_file: set('a.txt/x', { mtime_ms: at }),
			through_a_link: set('to_sub/b.txt', { mtime_ms: at + 11 }),
			above: set('../x', { mtime_ms: at }),
			absolute: set('/x', { mtime_ms: at }),
			negative: set('a.txt', { mtime_ms: -1 }),
			past_a_date: set('a.txt', { mtime_ms: 8.64e15 + 1 }),
			not_a_number: set('a.txt', { mtime_ms: NaN }),
			infinite: set('a.txt', { mtime_ms: Infinity }),
			a_string: set('a.txt', { mtime_ms: '5' }),
			a_boxed_number: set('a.txt', { mtime_ms: new Number(5) }),
			no_time: set('a.txt', {}),
			a_primitive: set('a.txt', 5),
			a_null_access_time: set('a.txt', { mtime_ms: at, atime_ms: null }),
			a_bad_access_time: set('a.txt', { mtime_ms: at, atime_ms: -1 }),
			an_inherited_time: set('a.txt', Object.create({ mtime_ms: at + 12 })),
			path_then_times: set('../x', {}),
			a_path_that_is_none: set(/** @type {any} */ (1), {}),
			// a filesystem holds a time past its range as its latest, ext4's in 2446 and tmpfs's
			// later, so the time read back is shown capped at ext4's
			the_latest: async () => {
				await dir.set_times('a.txt', { mtime_ms: 8.64e15 });
				return Math.min((await dir.stat('a.txt'))?.mtime_ms ?? 0, 15_032_385_535_000);
			}
		});
		return { ...ended, tree: await tree(dir) };
	},
	// `set_mode` of each kind of path and mode, through a handle on `scratch/`, each shown by the
	// permission bits `stat` reads after it
	set_mode: async (ns) => {
		const dir = await open_scratch(ns);
		await dir.write('zero.txt', '');
		/** @type {(path: string, mode: any, read?: string) => () => Promise<unknown>} */
		const set =
			(path, mode, read = path) =>
			async () => {
				await dir.set_mode(path, mode);
				return (await dir.stat(read))?.mode;
			};
		const ended = await outcomes({
			a_file: set('a.txt', 0o600),
			a_directory: set('sub', 0o700),
			its_own_directory: set('', 0o750),
			a_link: set('to_file', 0o640, 'a.txt'),
			a_slashed_link: set('to_sub/', 0o750, 'sub'),
			negative_zero: set('zero.txt', -0),
			a_dangling_link: set('dangling', 0o600),
			a_link_out: set('escape', 0o600),
			an_absolute_link: set('absolute', 0o600),
			missing: set('missing', 0o600),
			through_a_file: set('a.txt/x', 0o600),
			above: set('../x', 0o600),
			a_setuid_bit: set('a.txt', 0o4755),
			past_the_bits: set('a.txt', 0o1000),
			negative: set('a.txt', -1),
			a_fraction: set('a.txt', 1.5),
			an_octal_string: set('a.txt', '644'),
			a_boxed_number: set('a.txt', new Number(0o644)),
			not_a_number: set('a.txt', NaN),
			undefined: set('a.txt', undefined),
			path_then_mode: set('../x', 'x'),
			restored: set('', 0o755)
		});
		await dir.set_mode('zero.txt', 0o644);
		return { ...ended, tree: await tree(dir) };
	},
	// `sync` of a handle on `scratch/`, one beneath it, and handles whose directory is gone,
	// replaced by a file, or replaced by a link inside the handle's root or out of it
	sync: async (ns) => {
		const dir = await open_scratch(ns);
		/** @type {(make: (name: string) => Promise<unknown>) => () => Promise<unknown>} */
		const replaced = (make) => async () => {
			await dir.mkdir('replaced');
			const handle = dir.dir('replaced');
			await dir.remove('replaced');
			await make('replaced');
			try {
				return await handle.sync();
			} finally {
				await dir.remove('replaced', { missing_ok: true });
			}
		};
		const ended = await outcomes({
			its_own_directory: () => dir.sync(),
			a_subdirectory: () => dir.dir('sub').sync(),
			through_a_link: () => dir.dir('to_sub').sync(),
			gone: replaced(async () => {}),
			by_a_file: replaced((name) => dir.write(name, '')),
			by_a_link_inside: replaced((name) => dir.symlink(name, 'sub')),
			by_a_link_out: replaced((name) => dir.symlink(name, '..'))
		});
		return { ...ended, tree: await tree(dir) };
	},
	// `open_read` and `open_write` of each kind of path and option, through a handle on
	// `scratch/`, each file opened read, written, and closed, its info shown without its time
	files: async (ns) => {
		const dir = await open_scratch(ns);
		await dir.write('digits.txt', '0123456789');
		// the mode only where the case sets one, since a default is the umask's
		/** @type {(info: any, mode?: boolean) => unknown} */
		const shown = (info, mode = false) =>
			`${info.kind} size ${info.size} nlink ${info.nlink}` +
			(mode ? ` mode ${info.mode.toString(8)}` : '');
		const text = (/** @type {Uint8Array} */ bytes) => new TextDecoder().decode(bytes);
		/** @type {(path: any, options?: any) => () => Promise<unknown>} */
		const read = (path, options) => async () => {
			const file = await dir.open_read(path, options);
			try {
				const head = new Uint8Array(3);
				const count = await file.read(head);
				return `${count}: ${text(head.subarray(0, count))} | ${text(await file.read_all())}`;
			} finally {
				await file.close();
			}
		};
		/** @type {(path: any, options?: any, data?: any) => () => Promise<unknown>} */
		const write =
			(path, options, data = 'w') =>
			async () => {
				const file = await dir.open_write(path, options);
				try {
					await file.write(data);
					await file.sync();
					return shown(await file.stat(), options?.mode !== undefined);
				} finally {
					await file.close();
				}
			};
		const ended = await outcomes({
			read_a_file: read('digits.txt'),
			read_through_a_link: read('to_file'),
			read_a_link_kept: read('to_file', { follow: false }),
			read_a_directory: read('sub'),
			read_the_handle_itself: read(''),
			read_past_a_file: read('a.txt/'),
			read_missing: read('missing'),
			read_through_a_file: read('a.txt/x'),
			read_a_link_out: read('escape'),
			read_an_absolute_link: read('absolute'),
			read_above: read('../x'),
			read_a_dangling_link: read('dangling'),
			read_not_a_path: read(1),
			read_all_refused_reads_nothing: async () => {
				await using file = await dir.open_read('digits.txt');
				const refused = await outcome(() => file.read_all({ max_bytes: 0 }));
				return `${Object.keys(refused)[0]}, then ${text(await file.read_all())}`;
			},
			read_all_capped_after_a_read: async () => {
				await using file = await dir.open_read('digits.txt');
				await file.read(new Uint8Array(1));
				return text(await file.read_all({ max_bytes: 9 }));
			},
			read_all_bad_max: async () => {
				await using file = await dir.open_read('digits.txt');
				return await file.read_all({ max_bytes: -1 });
			},
			read_into_nothing: async () => {
				await using file = await dir.open_read('digits.txt');
				return await file.read(/** @type {any} */ ('x'));
			},
			read_stat: async () => {
				await using file = await dir.open_read('digits.txt');
				return shown(await file.stat());
			},
			// the file opened, wherever its name moves
			read_after_its_name_moved: async () => {
				await dir.write('held.txt', 'held');
				await using file = await dir.open_read('held.txt');
				await dir.rename('held.txt', 'moved.txt');
				await dir.write('held.txt', 'swapped in');
				return `${shown(await file.stat())} | ${text(await file.read_all())}`;
			},
			write_after_its_name_moved: async () => {
				await using file = await dir.open_write('kept.txt');
				await dir.rename('kept.txt', 'went.txt');
				await dir.write('kept.txt', 'swapped in');
				await file.write('written');
				return `${shown(await file.stat())} | ${await dir.read_text('went.txt')} | ${await dir.read_text('kept.txt')}`;
			},
			write_made: write('made.txt', { mode: 0o600 }),
			write_emptied: write('digits.txt'),
			write_appended: write('a.txt', { append: true }, new Uint8Array([98])),
			write_existing_only: write('a.txt', { create: false, append: true }),
			write_missing_only: write('nothing.txt', { create: false }),
			write_new: write('new.txt', { create: 'new' }),
			write_new_there: write('a.txt', { create: 'new' }),
			write_new_dangling: write('dangling', { create: 'new' }),
			write_a_dangling_link_kept: write('dangling', { follow: false }),
			write_a_dangling_link_existing_only: write('dangling', { create: false, follow: true }),
			write_through_a_dangling_link: write('dangling', { follow: true }),
			write_through_a_link: write('to_file', { append: true, follow: true }),
			write_a_link_kept: write('to_file', { follow: false }),
			write_a_link_by_default: write('to_file'),
			write_a_directory: write('sub'),
			write_the_handle_itself: write('.'),
			write_past_a_file: write('a.txt/', { append: true }),
			write_a_link_out: write('escape', { follow: true }),
			write_a_link_out_by_default: write('escape'),
			write_above: write('../x'),
			write_bad_create: write('x.txt', { create: 'yes' }),
			write_bad_mode: write('x.txt', { mode: 0o10000 }),
			write_bad_data: write('x.txt', undefined, 1),
			closed: async () => {
				const file = await dir.open_read('a.txt');
				await file.close();
				await file.close();
				return await file.read_all();
			},
			// calls made without awaiting the one before, each write more than one of Node's own
			write_unawaited: async () => {
				const file = await dir.open_write('unawaited.txt', { append: true });
				const size = 700_000;
				const called = [
					file.write('a'.repeat(size)),
					file.stat(),
					file.write('b'.repeat(size)),
					file.close(),
					file.write('c')
				];
				const [, info, , , late] = await Promise.allSettled(called);
				const written = await dir.read_text('unawaited.txt');
				await dir.remove('unawaited.txt');
				return (
					`${written.replace(/(.)\1*/g, '$1')} ${written.length} of ${size} each, ` +
					`size after the first ${/** @type {any} */ (info).value.size}, ` +
					`after close ${/** @type {any} */ (late).reason?.kind}`
				);
			},
			read_unawaited: async () => {
				await dir.write('order.txt', '0123456789');
				const file = await dir.open_read('order.txt');
				const buffers = Array.from({ length: 5 }, () => new Uint8Array(1));
				const reads = buffers.map((buffer) => file.read(buffer));
				const rest = file.read_all();
				await Promise.all([...reads, file.close()]);
				return `${buffers.map(text).join('')} | ${text(await rest)}`;
			},
			// a `/` follows a final symlink, `follow: false` or not
			read_a_link_out_slashed_kept: async () => {
				await dir.symlink('up', '..');
				return await dir.open_read('up/', { follow: false });
			},
			read_a_link_slashed_kept: read('to_sub/', { follow: false }),
			write_a_link_out_slashed_kept: write('up/', { follow: false, create: false }),
			write_a_link_slashed_kept: write('to_sub/', { follow: false, create: false }),
			closed_written: async () => {
				const file = await dir.open_write('closed.txt');
				await file[Symbol.asyncDispose]();
				return await file.write('x');
			},
			path: async () => {
				await using file = await dir.open_read('sub/../a.txt');
				return file.path;
			}
		});
		return { ...ended, tree: await tree(dir) };
	},
	// `symlink` of each kind of path and target, through a handle on `scratch/`, each link made
	// shown by the target `read_link` reads back
	symlink: async (ns) => {
		const dir = await open_scratch(ns);
		/** @type {(make: (name: string) => Promise<unknown>) => () => Promise<unknown>} */
		const own_replaced = (make) => async () => {
			await dir.mkdir('replaced');
			const handle = dir.dir('replaced');
			await dir.remove('replaced');
			await make('replaced');
			try {
				return await handle.symlink('', 'x');
			} finally {
				await dir.remove('replaced', { missing_ok: true });
			}
		};
		/** @type {(path: any, target: any, read?: string) => () => Promise<unknown>} */
		const link =
			(path, target, read = path) =>
			async () => {
				const made = await dir.symlink(path, target);
				const stored = await dir.read_link(read).catch(show_error);
				return `${made} ${relative(JSON.stringify(stored))}`;
			};
		return steps(dir, {
			new: link('l', 'a.txt'),
			again: link('l', 'sub'),
			over_a_file: link('a.txt', 'x'),
			over_a_directory: link('sub', 'x'),
			over_a_dangling_link: link('dangling', 'x'),
			an_absolute_target: link('abs', '/etc/hostname'),
			a_climbing_target: link('up', '../outside.txt'),
			a_dangling_target: link('nowhere', 'missing'),
			a_unicode_target: link('u', 'é/ü'),
			in_a_directory: link('sub/l', '../a.txt'),
			through_a_link: link('to_sub/l2', 'b.txt', 'sub/l2'),
			a_missing_parent: link('missing/l', 'x'),
			through_a_file: link('a.txt/l', 'x'),
			through_a_link_out: link('escape/l', 'x'),
			through_an_absolute_link: link('absolute/l', 'x'),
			above: link('../l', 'x'),
			absolute: link('/l', 'x'),
			slashed: link('s/', 'x'),
			slashed_dot: link('s/.', 'x'),
			slashed_dot_dot: link('sub/s/..', 'x'),
			its_own_directory: link('', 'x'),
			its_own_directory_dotted: link('.', 'x'),
			its_own_directory_climbed: link('sub/..', 'x'),
			// a handle's own directory once it's gone, or replaced by a file or by a link
			its_own_directory_gone: own_replaced(async () => {}),
			its_own_directory_by_a_file: own_replaced((name) => dir.write(name, '')),
			its_own_directory_by_a_link_inside: own_replaced((name) => dir.symlink(name, 'sub')),
			its_own_directory_by_a_link_out: own_replaced((name) => dir.symlink(name, '..')),
			its_own_directory_by_a_dangling_link: own_replaced((name) => dir.symlink(name, 'none')),
			an_empty_target: link('t', ''),
			a_target_that_is_none: link('t', 1),
			a_boxed_target: link('t', new String('x')),
			a_nul_target: link('t', 'a\0b'),
			a_lone_surrogate_target: link('t', 'a\uD800'),
			path_then_target: link('../t', ''),
			a_path_that_is_none: link(1, ''),
			target_then_slash: link('t/', '')
		});
	},
	// `copy` of each kind of path and option, through a handle on `scratch/`: a file, then a
	// tree with `recursive`, its symlinks copied as links
	copy: async (ns) => {
		const dir = await open_scratch(ns);
		/** @type {(path: string) => () => Promise<unknown>} */
		const mode_of = (path) => async () => (await dir.stat(path))?.mode;
		/** @type {(path: string) => () => Promise<unknown>} */
		const link_of = (path) => async () => dir.read_link(path);
		return steps(dir, {
			a_file: () => dir.copy('a.txt', 'c.txt'),
			over_a_file: () => dir.write('c.txt', 'old').then(() => dir.copy('sub/b.txt', 'c.txt')),
			the_same: () => dir.copy('a.txt', 'a.txt'),
			its_mode: () => dir.set_mode('c.txt', 0o750).then(() => dir.copy('c.txt', 'm.txt')),
			its_mode_read: mode_of('m.txt'),
			its_mode_over_a_file: () => dir.copy('c.txt', 'a.txt').then(mode_of('a.txt')),
			a_file_into_a_directory: () => dir.copy('a.txt', 'sub'),
			a_directory: () => dir.copy('sub', 'd'),
			missing: () => dir.copy('missing', 'x'),
			a_missing_destination_parent: () => dir.copy('a.txt', 'missing/x'),
			both_missing: () => dir.copy('missing', 'missing/x'),
			through_a_file_from: () => dir.copy('a.txt/x', 'x'),
			through_a_file_to: () => dir.copy('a.txt', 'a.txt/x'),
			a_file_slashed_from: () => dir.copy('a.txt/', 'x'),
			a_file_slashed_to: () => dir.copy('a.txt', 'x/'),
			its_own_directory_from: () => dir.copy('', 'x'),
			its_own_directory_to: () => dir.copy('a.txt', '.'),
			above_from: () => dir.copy('../x', 'y'),
			above_to: () => dir.copy('a.txt', '../y'),
			absolute_to: () => dir.copy('a.txt', '/y'),
			a_link_from: () => dir.copy('to_file', 'from_link.txt'),
			a_link_to_by_default: () => dir.copy('sub/b.txt', 'to_file'),
			a_link_to: () => dir.copy('sub/b.txt', 'to_file', { follow: true }),
			// the source is opened before the link at `to` is refused
			an_unreadable_file_onto_a_link: async () => {
				await dir.write('shut.txt', 's');
				await dir.set_mode('shut.txt', 0o000);
				try {
					return await dir.copy('shut.txt', 'to_file');
				} finally {
					await dir.remove('shut.txt');
				}
			},
			a_dangling_link_from: () => dir.copy('dangling', 'x'),
			a_dangling_link_to_by_default: () => dir.copy('a.txt', 'dangling'),
			a_dangling_link_to: () => dir.copy('a.txt', 'dangling', { follow: true }),
			a_link_out_from: () => dir.copy('escape', 'x'),
			a_link_out_to_by_default: () => dir.copy('a.txt', 'escape'),
			a_link_out_to: () => dir.copy('a.txt', 'escape', { follow: true }),
			an_absolute_link_from: () => dir.copy('absolute', 'x'),
			through_a_link_out_to: () => dir.copy('a.txt', 'escape/x'),
			a_tree: async () => {
				await dir.mkdir('t/u', { recursive: true });
				await dir.write('t/f', 'f');
				await dir.write('t/u/g', 'g');
				await dir.symlink('t/l', '../a.txt');
				await dir.set_mode('t/u', 0o750);
				return dir.copy('t', 't2', { recursive: true });
			},
			a_tree_s_mode: mode_of('t2/u'),
			a_tree_s_link: link_of('t2/l'),
			// a link out of the handle, copied as the link, never followed
			a_link_out_in_a_tree: async () => {
				await dir.mkdir('o');
				await dir.symlink('o/out', '../../outside.txt');
				return dir.copy('o', 'o2', { recursive: true });
			},
			a_link_out_in_a_tree_s_link: link_of('o2/out'),
			a_tree_again: () =>
				dir.write('t2/f', 'changed').then(() => dir.copy('t', 't2', { recursive: true })),
			a_tree_into_a_directory: () => dir.copy('t', 'sub', { recursive: true }),
			a_tree_truthy: () => dir.copy('t/u', 'u2', /** @type {any} */ ({ recursive: 1 })),
			a_tree_falsy: () => dir.copy('t/u', 'u3', /** @type {any} */ ({ recursive: 0 })),
			a_tree_over_a_file: () => dir.copy('t', 'a.txt', { recursive: true }),
			a_tree_into_itself: () => dir.copy('t', 't/inner', { recursive: true }),
			a_tree_onto_itself: () => dir.copy('t', 't', { recursive: true }),
			a_tree_missing: () => dir.copy('nothing', 'x', { recursive: true }),
			a_tree_missing_parent: () => dir.copy('t', 'missing/x', { recursive: true }),
			a_file_recursive: () => dir.copy('a.txt', 'r.txt', { recursive: true }),
			a_file_over_a_directory_recursive: () => dir.copy('a.txt', 'sub', { recursive: true }),
			a_link_recursive: () => dir.copy('to_sub', 'from_link', { recursive: true }),
			// a final link at the destination, refused unless followed
			a_tree_onto_a_link: () => dir.copy('t', 'to_sub', { recursive: true }),
			a_file_onto_a_link_recursive: () => dir.copy('sub/b.txt', 'to_file', { recursive: true }),
			a_file_through_a_link_recursive: () =>
				dir.copy('sub/b.txt', 'to_file', { recursive: true, follow: true }),
			a_link_out_recursive: () => dir.copy('escape', 'x', { recursive: true }),
			a_dangling_link_recursive: () => dir.copy('dangling', 'dl', { recursive: true }),
			// a final link to nothing, copied as the link
			a_link_to_nothing_recursive: () =>
				dir.symlink('dang', 'none').then(() => dir.copy('dang', 'dang2', { recursive: true })),
			a_link_to_nothing_s_copy: link_of('dang2'),
			a_file_recursive_into_a_missing_parent: () =>
				dir.copy('a.txt', 'new/r.txt', { recursive: true }),
			// a destination whose parents are there: a directory, two deep, through a link to one,
			// or a file, which is no directory to make, for a file, a tree, and a link to nothing
			a_file_recursive_into_a_directory: () => dir.copy('a.txt', 'sub/r.txt', { recursive: true }),
			a_file_recursive_two_deep: () => dir.copy('a.txt', 't/u/r.txt', { recursive: true }),
			a_file_recursive_through_a_link: () =>
				dir.copy('a.txt', 'to_sub/r2.txt', { recursive: true }),
			a_tree_recursive_into_a_directory: () => dir.copy('t/u', 'sub/u', { recursive: true }),
			a_dangling_link_recursive_into_a_directory: () =>
				dir.copy('dang', 'sub/dl', { recursive: true }),
			a_dangling_link_recursive_through_a_file: () =>
				dir.copy('dang', 'a.txt/dl', { recursive: true }),
			a_dangling_link_recursive_to_a_file_slashed: () =>
				dir.copy('dang', 'a.txt/', { recursive: true }),
			a_dangling_link_recursive_through_a_link_out: () =>
				dir.copy('dang', 'escape/dl', { recursive: true }),
			// one entry in each tree below, so what a failure leaves is in no listing's order
			a_link_over_a_link: async () => {
				await dir.mkdir('ll/w', { recursive: true });
				await dir.symlink('ll/w/l', 'b.txt');
				await dir.mkdir('lk/w', { recursive: true });
				await dir.symlink('lk/w/l', 'nowhere');
				return dir.copy('ll', 'lk', { recursive: true });
			},
			a_link_over_a_link_s_target: link_of('lk/w/l'),
			a_link_over_a_file: async () => {
				await dir.mkdir('v');
				await dir.write('v/l', 'a file where the tree has a link');
				return dir.copy('ll/w', 'v', { recursive: true });
			},
			a_link_over_a_directory: async () => {
				await dir.mkdir('y/l', { recursive: true });
				return dir.copy('ll/w', 'y', { recursive: true });
			},
			a_file_over_a_link: async () => {
				await dir.mkdir('f1');
				await dir.write('f1/f', 'f');
				await dir.mkdir('k');
				await dir.symlink('k/f', 'nowhere');
				return dir.copy('f1', 'k', { recursive: true });
			},
			a_file_over_a_file: async () => {
				await dir.mkdir('k2');
				await dir.write('k2/f', 'old');
				return dir.copy('f1', 'k2', { recursive: true });
			},
			a_file_over_a_directory: async () => {
				await dir.mkdir('k3/f', { recursive: true });
				return dir.copy('f1', 'k3', { recursive: true });
			},
			a_directory_over_a_file: async () => {
				await dir.mkdir('d1/u', { recursive: true });
				await dir.mkdir('z');
				await dir.write('z/u', 'a file where the tree has a directory');
				return dir.copy('d1', 'z', { recursive: true });
			},
			// which end a failure names: `to` for one on the way to it, a loop, a name too long, or
			// a directory it can't search, but `from` for a refusal once there, plain and recursive
			through_a_loop_to: () => dir.copy('a.txt', 'loop/x'),
			through_a_loop_to_recursive: () => dir.copy('a.txt', 'loop/x', { recursive: true }),
			a_tree_through_a_loop_to: () => dir.copy('t', 'loop/x', { recursive: true }),
			a_dangling_link_through_a_loop_to: () => dir.copy('dang', 'loop/x', { recursive: true }),
			a_loop_to: () => dir.copy('a.txt', 'loop'),
			a_loop_to_recursive: () => dir.copy('a.txt', 'loop', { recursive: true }),
			through_a_long_name_to: () => dir.copy('a.txt', `${LONG_NAME}/x`),
			through_a_long_name_to_recursive: () =>
				dir.copy('a.txt', `${LONG_NAME}/x`, { recursive: true }),
			a_long_name_to: () => dir.copy('a.txt', LONG_NAME),
			// a link copied as the link, never followed, so its name is met making it
			a_dangling_link_to_a_long_name: () => dir.copy('dang', LONG_NAME, { recursive: true }),
			// the parent made first, so the name too long is met making it, as on Node
			a_long_name_after_a_missing_parent_recursive: () =>
				dir.copy('a.txt', `made/${LONG_NAME}`, { recursive: true }),
			through_a_file_to_recursive: () => dir.copy('a.txt', 'a.txt/x', { recursive: true }),
			both_missing_recursive: () => dir.copy('nothing', 'missing/x', { recursive: true }),
			a_shut_directory: () => dir.mkdir('shut/in', { recursive: true }),
			through_a_shut_directory_to: shut(dir, 0o000, () => dir.copy('a.txt', 'shut/in/x')),
			through_a_shut_directory_to_recursive: shut(dir, 0o000, () =>
				dir.copy('a.txt', 'shut/in/x', { recursive: true })
			),
			a_dangling_link_through_a_shut_directory_to: shut(dir, 0o000, () =>
				dir.copy('dang', 'shut/in/x', { recursive: true })
			),
			a_dangling_link_through_a_shut_directory_slashed: shut(dir, 0o000, () =>
				dir.copy('dang', 'shut/x/', { recursive: true })
			),
			// a `/` after `to` leaves its last name to the open, which the kernel refuses as a
			// directory's to make, so only the way to `shut` is taken
			into_a_shut_directory_slashed: shut(dir, 0o000, () => dir.copy('a.txt', 'shut/x/')),
			into_a_directory_it_cant_write: shut(dir, 0o555, () => dir.copy('a.txt', 'shut/x')),
			into_a_directory_it_cant_write_recursive: shut(dir, 0o555, () =>
				dir.copy('a.txt', 'shut/x', { recursive: true })
			),
			a_dangling_link_into_a_directory_it_cant_write: shut(dir, 0o555, () =>
				dir.copy('dang', 'shut/x', { recursive: true })
			),
			// what a copy leaves when an entry can't be read: each directory still being copied, with
			// its source's bits and the owner's
			a_private_tree_it_cant_finish: async () => {
				await dir.mkdir('p/q', { recursive: true });
				await dir.write('p/q/f', 'f');
				await dir.set_mode('p/q/f', 0);
				await dir.set_mode('p/q', 0o500);
				await dir.set_mode('p', 0o700);
				try {
					return await dir.copy('p', 'p2', { recursive: true });
				} finally {
					await dir.set_mode('p/q', 0o700);
					await dir.set_mode('p/q/f', 0o600);
				}
			},
			a_private_tree_s_mode: mode_of('p2'),
			a_private_tree_s_mode_inside: mode_of('p2/q'),
			// what's there stays when the source's file can't be read
			a_tree_it_cant_read_over_a_file: async () => {
				await dir.mkdir('r');
				await dir.write('r/f', 'new');
				await dir.set_mode('r/f', 0);
				await dir.mkdir('r2');
				await dir.write('r2/f', 'kept');
				try {
					return await dir.copy('r', 'r2', { recursive: true });
				} finally {
					await dir.set_mode('r/f', 0o600);
				}
			}
		});
	},
	// `temp_dir` under the temporary directory the case names, `scratch/`: each directory's path
	// shown by its name's prefix and the form of the six letters after it, never the letters,
	// which are random; the handle's shape; what it reads and writes; and its disposal, by
	// `await using` and by hand, twice
	temp_dir: async (ns) => {
		const { fs } = ns;
		/** @type {(dir: {path: string}) => unknown} */
		const named = (dir) => {
			const path = relative(dir.path);
			const letters = path.slice(-6);
			return `${path.slice(0, -6)} then ${/^[A-Za-z0-9]{6}$/.test(letters) ? 'six letters' : letters}`;
		};
		/** @type {(dir: {path: string}) => Promise<boolean>} */
		const left = (dir) => fs.project.exists(relative(dir.path).slice('{project}/'.length));
		const dir = await fs.temp_dir();
		const prototype = Object.getPrototypeOf(dir);
		const dispose = /** @type {any} */ (dir)[Symbol.asyncDispose];
		await dir.write('a.txt', 'a');
		await dir.mkdir('sub');
		const sub = dir.dir('sub');
		const shown = {
			named: named(dir),
			mode: (await dir.stat(''))?.mode,
			frozen: Object.isFrozen(dir),
			extends: Object.getPrototypeOf(prototype) === Object.getPrototypeOf(fs.project),
			own_dispose: Object.getOwnPropertySymbols(prototype).map(String),
			dispose: { type: typeof dispose, length: dispose.length, name: dispose.name },
			read: await dir.read_text('a.txt'),
			listed: await tree(dir),
			sub_disposes: Symbol.asyncDispose in sub,
			read_only_disposes: Symbol.asyncDispose in dir.readonly(),
			real: relative(await fs.real_path(dir.path)) === relative(dir.path),
			refused: await (async () => {
				await dir.mkdir('shut');
				await dir.write('shut/f', 'f');
				await dir.set_mode('shut', 0);
				try {
					await dispose.call(dir);
					return 'disposed';
				} catch (/** @type {any} */ error) {
					return `${error.name} ${error.kind} naming ${error.path === dir.path ? 'it' : 'another path'}`;
				} finally {
					await dir.set_mode('shut', 0o700);
				}
			})(),
			disposed: await outcome(() => dispose.call(dir)),
			left: await left(dir),
			again: await outcome(() => dispose.call(dir)),
			not_a_temp_dir: await class_outcome(() => dispose.call(fs.project)),
			prefixes: await outcomes({
				dots: async () => named(await fs.temp_dir('..')),
				empty: async () => named(await fs.temp_dir('')),
				a_slash: () => fs.temp_dir('a/b'),
				a_number: () => fs.temp_dir(/** @type {any} */ (1)),
				null: () => fs.temp_dir(/** @type {any} */ (null)),
				a_boxed_string: () => fs.temp_dir(/** @type {any} */ (new String('x'))),
				a_nul: () => fs.temp_dir('a\0'),
				a_lone_surrogate: () => fs.temp_dir('a\uD800')
			})
		};
		let used = '';
		{
			await using using_dir = await fs.temp_dir('using-');
			used = using_dir.path;
			await using_dir.write('f', 'f');
		}
		return { ...shown, using_left: await left({ path: used }) };
	},
	// paths and options that are none for each op that writes, each a `TypeError`
	write_arguments: async (ns) => {
		const dir = await open_scratch(ns);
		/** @type {Array<[string, unknown]>} */
		const paths = [
			['a number', 1],
			['undefined', undefined],
			['a boxed string', new String('a.txt')],
			['a NUL', 'a\0.txt'],
			['a lone surrogate', 'a\uD800.txt']
		];
		/** @type {Record<string, unknown>} */
		const ended = {};
		for (const [what, path] of paths) {
			const given = /** @type {any} */ (path);
			ended[what] = await outcomes({
				write: () => dir.write(given, 'x'),
				mkdir: () => dir.mkdir(given),
				remove: () => dir.remove(given),
				rename_from: () => dir.rename(given, 'x'),
				rename_to: () => dir.rename('a.txt', given)
			});
		}
		// a path checked before the data, and the data before the options
		ended.order = await outcomes({
			path_then_data: () => dir.write(/** @type {any} */ (1), /** @type {any} */ (1)),
			data_then_mode: () =>
				dir.write('x', /** @type {any} */ (1), /** @type {any} */ ({ mode: 'x' })),
			from_then_to: () => dir.rename('../x', /** @type {any} */ (1)),
			own_then_options: () => dir.remove('', { recursive: true })
		});
		// a mode that isn't a number is refused by its type, its conversions never run
		let converted = false;
		ended.mode_object = await outcome(() =>
			dir.write('x', 'x', {
				mode: /** @type {any} */ ({
					valueOf() {
						converted = true;
						return 0o600;
					}
				})
			})
		);
		ended.mode_converted = converted;
		ended.getter = await outcome(() =>
			dir.mkdir('sub', {
				get exists_ok() {
					return true;
				}
			})
		);
		ended.tree = await tree(dir);
		return ended;
	},
	// seeded walks of ops (`fs_walk.js`): their number of steps, then each seed
	walk: async (ns, [steps, ...seeds]) => {
		const walks = [];
		for (const seed of seeds) walks.push(await walk(ns, Number(seed), Number(steps)));
		return walks;
	},
	// the walks the explorer found, each replayed from the ops it kept (`fs_walks_found.js`)
	found: async (ns) => {
		const walks = [];
		for (const found of FOUND) walks.push(await replay(ns, found));
		return walks;
	},
	// the explorer's walks, each printed as its own line: the first seed, how many, and the steps
	walks: async (ns, [from, count, steps], print) => {
		for (let seed = Number(from); seed < Number(from) + Number(count); seed++) {
			print(await walk(ns, seed, Number(steps)));
		}
	},
	// a subdirectory reached through a link inside the handle, whose real name isn't UTF-8, so no
	// handle's `path` names it: a failure, not a path that leaves the handle
	unnamed_dir: async (ns) => {
		const scratch = ns.fs.project.dir('scratch');
		return outcomes({
			dir: () => scratch.dir('to_unnamed'),
			read_only: () => scratch.readonly().dir('to_unnamed'),
			from_above: () => ns.fs.project.dir('scratch/to_unnamed')
		});
	},
	// what an op runs no code of: options given through a getter or a proxy
	options: async (ns) => {
		const tree = ns.fs.project.dir('fs');
		return outcomes({
			plain: () => tree.stat('link_file', { follow: false }),
			truthy: () => tree.stat('link_file', /** @type {any} */ ({ follow: 1 })),
			falsy: () => tree.stat('link_file', /** @type {any} */ ({ follow: 0 })),
			nullish: () => tree.stat('link_file', /** @type {any} */ ({ follow: null })),
			inherited: () => tree.stat('link_file', Object.create({ follow: false })),
			primitive: () => tree.stat('link_file', /** @type {any} */ (5)),
			trailing_slash: () => tree.stat('link_dir/', { follow: false }),
			getter: () =>
				tree.stat('link_file', {
					get follow() {
						return false;
					}
				}),
			proxy: () => tree.stat('link_file', new Proxy({ follow: false }, {}))
		});
	}
};

/**
 * @param {typeof import('../../../../../../src/lib/fs.ts')} ns
 * @param {Array<string>} rest - the scenario's name, then its arguments
 * @param {(value: unknown) => void} print - prints a line, for a scenario that prints more than one
 */
export default (ns, [name, ...rest], print) => {
	const scenario = SCENARIOS[/** @type {string} */ (name)];
	if (scenario === undefined) throw new Error(`no scenario ${name}`);
	project = ns.fs.project.path;
	return scenario(ns, rest, print);
};
