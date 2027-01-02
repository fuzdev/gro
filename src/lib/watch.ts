/**
 * The watch host module: changes beneath an fs handle, as an async iterator of events.
 *
 * `watch.dir(dir, options?)` watches the directory a handle is on. The handle is the grant: a
 * read-only one is enough, and nothing outside it is reported. An event's `path` is relative to the
 * handle, so it goes straight back to the handle's ops.
 *
 * Events are hints to act on, not a log to replay:
 *
 * - A symlink is an entry like a file, `is_directory: false`, and never followed. A change to what
 *   it points at reports nothing, and replacing the link reports the link itself.
 * - A rename is a `delete` of the old path and an `add` of the new, unpaired,
 *   and a file replaced by a rename over it (an atomic save) may be an `update` or a
 *   `delete` then an `add`.
 * - Events for one directory arrive in the order they happened, but for the Node gap below. Across
 *   directories there's no order.
 * - With `recursive`, a directory created or moved in is an `add`, then an `add` for each entry
 *   found in it once its own watch is in place. An entry created and removed before then is never
 *   seen, and one created as the watch lands may be reported twice.
 * - A directory removed or moved out is a `delete`, and its entries may or may not have
 *   `delete`s of their own.
 * - On gro, an entry's consecutive `update`s not yet read arrive as one, and so do a directory's
 *   consecutive `rescan`s, with the first `error` among them.
 * - Debouncing is the caller's.
 *
 * This is the Node implementation, over chokidar, and on gro the import is a builtin module with the
 * same members. The Node one misses or misreports some changes without an error or a `rescan`:
 *
 * - One directory's events can arrive out of order when they happen close together: creating one
 *   file and then deleting another can report the `delete` first.
 * - An entry replaced at once by one of another type can go unreported. A file or symlink replaced by
 *   a directory brings neither its own `delete` nor an `add` for the directory, and what's made in the
 *   directory later isn't reported. A directory replaced by a symlink, or without `recursive` by a
 *   file, brings only an `update` of the new entry, and nothing for the entries it held.
 * - Chokidar gives the watcher's check a path with each `\` made a `/`, so a directory with a `\` in
 *   its name can go unreported and unwatched, and so can a file `a\b` beside a symlink `a`.
 * - A watched directory that's removed, with another made at its path at once, can get the same inode,
 *   and the watch then goes on in the new one.
 * - A name that isn't UTF-8 may go unreported, or arrive with `U+FFFD` in place of its bytes, naming
 *   no entry the handle reaches.
 * - Node doesn't say when the kernel's event queue overflowed, so changes lost to that bring no
 *   `rescan`.
 *
 * Here a handle is a guardrail against mistakes, not a boundary, since any module can import
 * `node:fs`. The rest is in `src/docs/host_modules.md` §watch's invariants and §The Node
 * implementation's gaps.
 *
 * @module
 */

import * as node_fs from 'node:fs';
import type { BigIntStats } from 'node:fs';
import type { FSWatcher } from 'chokidar';

import type { FsReadDir } from './fs.ts';
import { FsError } from './fs_error.ts';
import { dispose_abort_listener, listen_for_abort } from './internal/abort_listener.ts';
import { code_of, to_fs_error } from './internal/fs_confine.ts';
import { to_fs_handle_resolve } from './internal/fs_handles.ts';
import { create_record, freeze_methods, read_own } from './internal/records.ts';

const { lstatSync } = node_fs;
const { AbortSignal: AbortSignalClass } = globalThis;
const { isSafeInteger } = Number;
const { freeze, setPrototypeOf } = Object;

/** A change to an entry beneath a watched directory. */
export interface WatchChange {
	/**
	 * `add` for an entry that appeared, `update` for a non-directory whose contents or
	 * metadata changed, `delete` for one that's gone.
	 */
	readonly kind: 'add' | 'update' | 'delete';
	/** The entry's path relative to the watched handle, `/`-separated. */
	readonly path: string;
	/** Whether the entry is a directory; a symlink is not, whatever it points at. */
	readonly is_directory: boolean;
}

/**
 * Changes beneath `path` may have been missed, so its state is to be read again.
 *
 * Without an `error`, reading it once is enough: the events not yet read overflowed `max_pending`,
 * or on gro the kernel dropped some, a name wasn't UTF-8, or a directory was unmounted.
 */
export interface WatchRescan {
	readonly kind: 'rescan';
	/** The directory to read again, relative to the watched handle, `''` for all of it. */
	readonly path: string;
	/**
	 * Why a directory isn't being watched, such as one this user can't read or one past the system's
	 * watch limit, absent when none failed. The rest of the watch goes on, but later changes beneath
	 * that directory may go unreported until the watch ends, so a program that ignores this may miss
	 * them. An entry already in it may arrive as an `add`.
	 *
	 * The error's own `path` is that directory's, absolute as in the handle's other errors, or on gro
	 * the one holding it when its name isn't UTF-8. When `max_pending` collapses several into one `rescan` of `''`, this is the first's.
	 */
	readonly error?: FsError;
}

export type WatchEvent = WatchChange | WatchRescan;

export interface WatchDirOptions {
	/**
	 * Whether the directories beneath are watched too. Without it only the directory's own entries are
	 * reported, a subdirectory's `add` and `delete` included.
	 * @default false
	 */
	recursive?: boolean;
	/**
	 * Ends the watch when it aborts. One already aborted rejects the call with its reason, and on
	 * Node so does one that aborts before `watch.dir` resolves. On gro a later abort only ends the
	 * iteration.
	 */
	signal?: AbortSignal;
	/**
	 * How many events not yet read are buffered, a positive safe integer. Past it they're dropped for
	 * one `rescan` of `''`, and so are the events after it until that `rescan` is read, but for the
	 * first `error` among them, which it keeps.
	 * @default 4096
	 */
	max_pending?: number;
}

/**
 * A running watch: an async iterable of its events, read once, a second iteration a `TypeError`.
 *
 * It ends when it's closed (`close`, `await using`, or leaving its `for await`) or its `signal`
 * aborts, which ends the iteration and drops the events not yet read. It also ends when the watched
 * directory is removed, moved, or replaced: the iteration delivers what was queued, then throws
 * `FsError` `not_found`. On gro it can end for a failed read of the kernel's events too, thrown as
 * `FsError` `io_error` with the failure as its `cause`.
 *
 * It keeps the process alive until it ends.
 */
export interface Watcher extends AsyncIterable<WatchEvent>, AsyncDisposable {
	/** Ends the watch, dropping the events not yet read. Resolves once nothing of it is left running. */
	close(): Promise<void>;
}

/** The watch host module's root. */
export interface Watch {
	/**
	 * Watches the directory a handle is on, resolving once the watch is in place. What was already
	 * there brings no event, but for a directory that can't be watched (`WatchRescan`).
	 * @param dir - the handle to watch, read-only or not
	 * @throws `FsError` - `not_found`, `not_a_directory`, `permission_denied`, `outside_root`, or
	 * `io_error`, as listing the handle's directory throws, and for a directory removed or replaced
	 * before the watch is in place, and on Node `io_error` for a path that holds a `\`
	 * @throws `TypeError` - for a `dir` that isn't a handle this copy of `fs` made, a forged
	 * object or another copy's handle, or an invalid option
	 * @throws {unknown} the `signal`'s reason, when it aborts before the watch is in place
	 */
	dir(dir: FsReadDir, options?: WatchDirOptions): Promise<Watcher>;
}

/** The key only this module holds, so a watcher's `constructor` can't make another. */
const WATCHER_KEY = Symbol('watcher');

const check_watcher_key = (key: symbol): void => {
	if (key !== WATCHER_KEY) throw new TypeError('watchers come from `watch.dir`, not a constructor');
};

const DEFAULT_MAX_PENDING = 4096;

const to_change = (kind: WatchChange['kind'], path: string, is_directory: boolean): WatchChange =>
	freeze(create_record<WatchChange>({ kind, path, is_directory }));

const to_rescan = (path: string, error?: FsError): WatchRescan =>
	freeze(
		create_record<WatchRescan>(
			error === undefined ? { kind: 'rescan', path } : { kind: 'rescan', path, error }
		)
	);

const to_rescan_error = (event: WatchEvent): FsError | undefined =>
	event.kind === 'rescan' ? event.error : undefined;

/**
 * The error of a directory chokidar couldn't watch. Linux's `ENOSPC` reads as a full disk, and from
 * a watch it's the user's limit, which the error names. An `EMFILE` stays Node's, since nothing in it
 * says whether the limit is the user's inotify instances or the process's open files.
 */
const to_unwatched_error = (error: unknown, path: string): FsError =>
	code_of(error) === 'ENOSPC'
		? new FsError('io_error', path, {
				cause: new Error(
					"the user's limit of inotify watches, `fs.inotify.max_user_watches`, is reached"
				)
			})
		: to_fs_error(error, path);

const DONE: IteratorResult<WatchEvent> = freeze(
	create_record<IteratorResult<WatchEvent>>({ done: true, value: undefined })
);

const to_result = (value: WatchEvent): IteratorResult<WatchEvent> =>
	freeze(create_record<IteratorResult<WatchEvent>>({ done: false, value }));

/**
 * `lstat`s a path, never throwing.
 * @returns the stats, `undefined` for a missing entry, or `null` for any other failure
 */
const lstat_quietly = (path: string): BigIntStats | undefined | null => {
	try {
		return lstatSync(path, { bigint: true, throwIfNoEntry: false });
	} catch {
		return null;
	}
};

/**
 * Reads the identity of the directory a watch starts on, so another directory or a symlink
 * at its path later is told apart.
 * @throws `FsError` - `not_found`, `not_a_directory`, `outside_root` for a symlink, or `io_error`
 */
const read_root_stats = (root: string): BigIntStats => {
	const stats = lstat_quietly(root);
	if (stats === undefined) throw new FsError('not_found', root);
	if (stats === null) {
		throw new FsError('io_error', root, { cause: new Error(`can't lstat ${root}`) });
	}
	if (stats.isSymbolicLink()) {
		throw new FsError('outside_root', root, {
			cause: new Error(`the watched ${root} is a symlink`)
		});
	}
	if (!stats.isDirectory()) throw new FsError('not_a_directory', root);
	return stats;
};

/**
 * Reads a handle once, for its path.
 * @throws `TypeError` - for anything but a handle this copy of `fs` made, checked through the
 * registry as `spawn` checks a `cwd`
 */
const read_dir_path = (dir: unknown): string => {
	try {
		to_fs_handle_resolve(dir);
	} catch (error) {
		throw new TypeError(
			"`watch.dir`'s `dir` must be an fs directory handle from this copy of Gro",
			{ cause: error }
		);
	}
	// a registered handle is frozen, its `path` its own absolute real path
	return (dir as FsReadDir).path;
};

const read_options = (
	raw: unknown
): { recursive: boolean; signal: AbortSignal | null; max_pending: number } => {
	if (raw !== undefined && (typeof raw !== 'object' || raw === null)) {
		throw new TypeError('`watch.dir` options are an object');
	}
	const options = raw;
	const recursive = read_own(options, 'recursive') ?? false;
	if (typeof recursive !== 'boolean') throw new TypeError('`recursive` is a boolean');
	const signal = read_own(options, 'signal');
	if (signal !== undefined && !(signal instanceof AbortSignalClass)) {
		throw new TypeError('`signal` is an `AbortSignal`');
	}
	const max_pending = read_own(options, 'max_pending') ?? DEFAULT_MAX_PENDING;
	if (typeof max_pending !== 'number' || !isSafeInteger(max_pending) || max_pending < 1) {
		throw new TypeError('`max_pending` is a positive safe integer');
	}
	return { recursive, signal: signal ?? null, max_pending };
};

interface Waiter {
	resolve: (result: IteratorResult<WatchEvent>) => void;
	reject: (error: unknown) => void;
}

/** The buffer between chokidar's listeners and the reader, and how the watch ended. */
class WatchQueue {
	readonly #max_pending: number;
	#events: Array<WatchEvent> = [];
	/** Whether a queued `rescan` of `''` stands for every event dropped since. */
	#overflowed = false;
	#waiters: Array<Waiter> = [];
	#ended = false;
	/** The error the iteration throws once the queue is read, thrown once. */
	#failure: FsError | null = null;

	constructor(max_pending: number) {
		this.#max_pending = max_pending;
	}

	get ended(): boolean {
		return this.#ended;
	}

	push(event: WatchEvent): void {
		if (this.#ended) return;
		const waiter = this.#waiters.shift();
		if (waiter !== undefined) {
			waiter.resolve(to_result(event));
			return;
		}
		if (this.#overflowed) {
			// the `rescan` held stands for this one too, and says why if nothing before it did
			const error = to_rescan_error(event);
			const held = this.#events[0];
			if (error !== undefined && held !== undefined && to_rescan_error(held) === undefined) {
				this.#events[0] = to_rescan('', error);
			}
			return;
		}
		if (this.#events.length >= this.#max_pending) {
			let error: FsError | undefined;
			for (const held of this.#events) error ??= to_rescan_error(held);
			this.#events = [to_rescan('', error ?? to_rescan_error(event))];
			this.#overflowed = true;
			return;
		}
		this.#events.push(event);
	}

	next(): Promise<IteratorResult<WatchEvent>> {
		const event = this.#events.shift();
		if (event !== undefined) {
			if (this.#events.length === 0) this.#overflowed = false;
			return Promise.resolve(to_result(event));
		}
		if (this.#ended) return this.#settle_ended();
		return new Promise((resolve, reject) => {
			this.#waiters.push({ resolve, reject });
		});
	}

	/**
	 * Ends the queue. With `failure` the queued events are still read, then it's thrown;
	 * without, they're dropped, and so is the failure of a queue that had ended.
	 */
	end(failure?: FsError): void {
		if (failure === undefined) {
			this.#events = [];
			this.#failure = null;
		}
		if (this.#ended) return;
		this.#ended = true;
		if (failure !== undefined) this.#failure = failure;
		// waiters exist only while the queue is empty
		const waiters = this.#waiters;
		this.#waiters = [];
		for (const waiter of waiters) {
			this.#settle_ended().then(waiter.resolve, waiter.reject);
		}
	}

	#settle_ended(): Promise<IteratorResult<WatchEvent>> {
		const failure = this.#failure;
		if (failure === null) return Promise.resolve(DONE);
		this.#failure = null;
		return Promise.reject(failure);
	}
}

/** Set in `NodeWatcher`'s static block, where its private fields are in scope. */
let to_queue: (watcher: NodeWatcher) => WatchQueue;

class WatchIterator implements AsyncIterator<WatchEvent> {
	readonly #watcher: NodeWatcher;

	constructor(key: symbol, watcher: NodeWatcher) {
		check_watcher_key(key);
		this.#watcher = watcher;
	}

	next(): Promise<IteratorResult<WatchEvent>> {
		return to_queue(this.#watcher).next();
	}

	async return(): Promise<IteratorResult<WatchEvent>> {
		await this.#watcher.close();
		return DONE;
	}
}

class NodeWatcher implements Watcher {
	readonly #queue: WatchQueue;
	readonly #stop: () => Promise<void>;
	#iterated = false;
	#closing: Promise<void> | null = null;

	static {
		to_queue = (watcher) => watcher.#queue;
	}

	constructor(key: symbol, queue: WatchQueue, stop: () => Promise<void>) {
		check_watcher_key(key);
		this.#queue = queue;
		this.#stop = stop;
	}

	[Symbol.asyncIterator](): AsyncIterator<WatchEvent> {
		if (this.#iterated) throw new TypeError('a watcher is read once');
		this.#iterated = true;
		return freeze(new WatchIterator(WATCHER_KEY, this));
	}

	close(): Promise<void> {
		this.#queue.end();
		return (this.#closing ??= this.#stop());
	}

	[Symbol.asyncDispose](): Promise<void> {
		return this.close();
	}
}

// frozen, null-prototype, so a polluted `Object.prototype.then` can't make `await` adopt a forged value
for (const watcher_class of [WatchIterator, NodeWatcher]) {
	setPrototypeOf(watcher_class.prototype, null);
	freeze_methods(watcher_class.prototype);
	freeze(watcher_class);
}

/**
 * Lists the directory through the handle, so a path it couldn't read is refused before anything watches it.
 */
const check_listable = async (dir: FsReadDir): Promise<void> => {
	// eslint-disable-next-line no-unreachable-loop -- one entry, or none, shows the listing opens
	for await (const _entry of dir.list('')) break;
};

const watch_dir = async (dir: FsReadDir, raw_options?: WatchDirOptions): Promise<Watcher> => {
	const root = read_dir_path(dir);
	const { recursive, signal, max_pending } = read_options(raw_options);
	// the reason is the caller's, any value
	if (signal?.aborted) throw signal.reason;
	await check_listable(dir);
	if (signal?.aborted) throw signal.reason;
	const root_stats = read_root_stats(root);
	if (root.includes('\\')) {
		throw new FsError('io_error', root, {
			cause: new Error('chokidar reads each `\\` in a path as `/`, so it would watch another path')
		});
	}

	const prefix = root === '/' ? '/' : root + '/';
	/** A path beneath the root relative to it, `''` for the root, and `null` for any other. */
	const to_relative = (path: string): string | null =>
		path === root ? '' : path.startsWith(prefix) ? path.slice(prefix.length) : null;

	// Chokidar decides on an `lstat` and then watches and reads by path, which the kernel resolves
	// through a symlink swapped in between, so every path it reports or descends into is checked
	// against the tree as it is now: the root still the directory the watch started on, and each
	// directory between it and the entry still a directory, not a symlink. A check then a use,
	// as fs's walk is, so a swap between the two still escapes, the Node gap the docs state.

	/**
	 * Whether the root's path still names the directory the watch started on. A missing root passes
	 * with `missing_ok`, since a removed root's last events arrive before its own removal ends the
	 * watch.
	 */
	const is_root_kept = (missing_ok: boolean): boolean => {
		const stats = lstat_quietly(root);
		if (stats === undefined) return missing_ok;
		return (
			stats !== null &&
			stats.isDirectory() &&
			stats.ino === root_stats.ino &&
			stats.dev === root_stats.dev
		);
	};
	/**
	 * Whether each directory between the root and an entry is still a directory. One missing fails
	 * too, since a removed directory's entries need no events of their own.
	 */
	const passes_through_directories = (relative: string): boolean => {
		for (let i = relative.indexOf('/'); i !== -1; i = relative.indexOf('/', i + 1)) {
			if (!lstat_quietly(prefix + relative.slice(0, i))?.isDirectory()) return false;
		}
		return true;
	};
	const passes_through_symlink = (relative: string): boolean => {
		for (let i = relative.indexOf('/'); i !== -1; i = relative.indexOf('/', i + 1)) {
			if (lstat_quietly(prefix + relative.slice(0, i))?.isSymbolicLink()) return true;
		}
		return false;
	};
	/**
	 * The nearest directory at or above an error's path that `lstat` reaches, `''` for the root,
	 * since chokidar can name an entry beneath the directory it couldn't read.
	 */
	const to_rescan_path = (path: unknown): string => {
		let relative = typeof path === 'string' ? to_relative(path) : null;
		while (relative) {
			if (lstat_quietly(prefix + relative)?.isDirectory()) return relative;
			const slash = relative.lastIndexOf('/');
			relative = slash === -1 ? '' : relative.slice(0, slash);
		}
		return '';
	};

	const queue = new WatchQueue(max_pending);
	let abort_listener: Disposable | null = null;
	let stopping: Promise<void> | null = null;
	// reaches `watcher` only once it exists: chokidar's only synchronous call into `ignored`,
	// as it's created, is for the root, which returns before anything stops
	const stop = (): Promise<void> =>
		(stopping ??= (async () => {
			dispose_abort_listener(abort_listener);
			await watcher.close();
		})());
	// rejects `watch.dir` while it waits for chokidar's scan, which a root gone meanwhile never ends
	let reject_start: ((error: FsError) => void) | null = null;
	const to_root_gone_error = (): FsError =>
		new FsError('not_found', root, { cause: new Error(`the watched ${root} is gone`) });
	const end_root_gone = (): void => {
		const failure = to_root_gone_error();
		queue.end(failure);
		reject_start?.(failure);
		void stop();
	};
	/**
	 * Refuses a directory reached through anything but directories, before chokidar watches or reads it. A
	 * non-directory's report is checked when it arrives, so the scan `lstat`s no file.
	 *
	 * A call with no stats still checks the root, as a replacement with the same names brings no
	 * event that would end the watch. It refuses only a path through a symlink: chokidar gives the
	 * path with each `\` made a `/`, so a directory missing on the way may be part of a file's name.
	 */
	const ignored = (path: string, stats?: { isDirectory: () => boolean }): boolean => {
		if (stats !== undefined && !stats.isDirectory()) return false;
		const relative = to_relative(path);
		if (!relative) return false;
		if (!is_root_kept(true)) {
			end_root_gone();
			return true;
		}
		return stats === undefined
			? passes_through_symlink(relative)
			: !passes_through_directories(relative);
	};

	const { watch: chokidar_watch } = await import('chokidar');
	const watcher: FSWatcher = chokidar_watch(root, {
		ignoreInitial: true,
		followSymlinks: false,
		backend: 'native',
		// the raw events, a delete never held back to pair with an add
		atomic: false,
		ignored,
		...(recursive ? null : { depth: 0 })
	});

	const on_change =
		(kind: WatchChange['kind'], is_directory: boolean) =>
		(path: string): void => {
			const relative = to_relative(path);
			if (relative === null) return;
			if (relative === '') {
				// only the root's own removal names the root
				if (kind === 'delete') end_root_gone();
				return;
			}
			if (!is_root_kept(true)) {
				// another directory or a symlink at the root's path ends the watch, as its removal does
				end_root_gone();
				return;
			}
			if (!passes_through_directories(relative)) return;
			queue.push(to_change(kind, relative, is_directory));
		};
	watcher.on('add', on_change('add', false));
	watcher.on('addDir', on_change('add', true));
	// chokidar reports `change` for non-directories only
	watcher.on('change', on_change('update', false));
	watcher.on('unlink', on_change('delete', false));
	watcher.on('unlinkDir', on_change('delete', true));
	watcher.on('error', (error: unknown) => {
		// a directory chokidar couldn't watch or scan, like `EACCES` or the system's watch limit,
		// all of it when the error names no path beneath the root
		const relative = to_rescan_path((error as { path?: unknown } | null)?.path);
		const path = relative === '' ? root : prefix + relative;
		queue.push(to_rescan(relative, to_unwatched_error(error, path)));
	});

	try {
		await new Promise<void>((resolve, reject) => {
			watcher.once('ready', resolve);
			reject_start = reject;
			if (signal !== null) {
				abort_listener = listen_for_abort(signal, () => {
					// eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors -- a signal's reason is the caller's, any value
					reject(signal.reason);
				});
			}
		});
		// a root gone before chokidar watched it leaves chokidar waiting for it on its parent,
		// with no event to end the watch, so the root must still be the one it started on
		if (!is_root_kept(false)) throw to_root_gone_error();
	} catch (error) {
		queue.end();
		await stop();
		throw error;
	}
	reject_start = null;

	const handle = freeze(new NodeWatcher(WATCHER_KEY, queue, stop));
	if (signal !== null) {
		dispose_abort_listener(abort_listener);
		abort_listener = listen_for_abort(signal, () => void handle.close());
	}
	return handle;
};

/**
 * The watch host module's root. Import it where authority enters (a task, a script,
 * an entry module), with the fs handle it watches.
 */
export const watch: Watch = freeze_methods(create_record<Watch>({ dir: watch_dir }));
