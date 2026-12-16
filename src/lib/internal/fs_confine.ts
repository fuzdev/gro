/**
 * Confinement beneath a handle's directory for the fs host module's Node implementation, the
 * private part of `fs.ts` that its handles call: a requested path resolved lexically, then walked
 * from the handle's root one component at a time to the path an op runs on, as `openat2` with
 * `RESOLVE_BENEATH` resolves it, with the classification of a Node error as an `FsError` that
 * the walk and the ops share.
 *
 * The walk is a check, then an open, so a symlink swapped in between escapes: a guardrail
 * against mistakes, not a boundary, as `fs.ts` documents.
 *
 * Copies at load the Node functions it calls, as `fs.ts` does, so `syncBuiltinESMExports`
 * can't rebind them under the walk.
 *
 * @module
 */

import * as node_fs_promises from 'node:fs/promises';
import * as node_fs from 'node:fs';
import type { Stats } from 'node:fs';
import * as node_path from 'node:path';

import { FsError, is_own_fs_error, type FsErrorKind } from '../fs_error.ts';
import type { FsHandleResolution } from './fs_handles.ts';

// copied at load rather than imported by name, since a named import of a builtin is a live
// binding that `syncBuiltinESMExports` rebinds to whatever a caller assigned to the export
const { realpath } = node_fs_promises;
const { lstatSync, readlinkSync } = node_fs;
// libuv's `realpath`, a syscall per component, where `realpathSync` runs Node's JS walk
const realpath_sync_native = node_fs.realpathSync.native;
const { dirname } = node_path;

// the most symlinks one path resolution follows, Linux's own limit
const MAX_SYMLINKS = 40;

// the most bytes Linux takes in a path, its NUL included
const PATH_MAX = 4096;

export const to_kind = (code: unknown): FsErrorKind => {
	switch (code) {
		case 'ENOENT':
			return 'not_found';
		case 'EEXIST':
			return 'already_exists';
		case 'EACCES':
		case 'EPERM':
			return 'permission_denied';
		case 'ENOTDIR':
			return 'not_a_directory';
		case 'EISDIR':
		case 'ERR_FS_EISDIR':
			return 'is_a_directory';
		case 'ENOTEMPTY':
			return 'not_empty';
		case 'ENOSPC':
			return 'no_space';
		default:
			return 'io_error';
	}
};

export const code_of = (error: unknown): unknown =>
	typeof error === 'object' && error !== null ? (error as { code?: unknown }).code : undefined;

export const is_not_found = (error: unknown): boolean =>
	code_of(error) === 'ENOENT' || (is_own_fs_error(error) && error.kind === 'not_found');

/**
 * Classifies a Node error by its code, naming `path`, the path the op reports,
 * the Node error its `cause`.
 * An `FsError` passes through when it already names `path` or is `outside_root`,
 * which names the path as requested; one from inside a walk, naming a path the walk
 * resolved, is rewrapped to name `path`, the one naming the resolved path its `cause`.
 */
export const to_fs_error = (error: unknown, path: string): FsError => {
	if (is_own_fs_error(error)) {
		if (error.path === path || error.kind === 'outside_root') return error;
		return new FsError(error.kind, path, { cause: error });
	}
	return new FsError(to_kind(code_of(error)), path, { cause: error });
};

/**
 * A failure an op decides itself, not the OS, as a Node error with the code the OS would give it,
 * so it's classified as the OS's are, or with none for one no OS error names, `io_error`.
 */
export const to_refusal = (code: string | undefined, explanation: string): Error =>
	Object.assign(new Error(explanation), { code });

/**
 * A directory's real path and what a path must start with to be inside it.
 */
export interface Root {
	path: string;
	prefix: string;
}

export const to_root = (real_path: string): Root => ({
	path: real_path,
	prefix: real_path === '/' ? '/' : real_path + '/'
});

/**
 * A path requested beneath a handle, resolved lexically.
 */
export interface LexicalPath {
	/**
	 * The absolute path, its `.` and `..` segments resolved, with no trailing `/`.
	 */
	path: string;
	/**
	 * The segments beneath the root, none of them `.` or `..`.
	 */
	segments: Array<string>;
	/**
	 * Whether the request ended in `/`, `/.`, or `/..`, so the entry must be a directory,
	 * as the kernel reads a trailing `/`.
	 */
	dir: boolean;
}

/**
 * Refuses a path that isn't a string, holds a NUL byte, or isn't well-formed Unicode,
 * whose lone surrogates would encode as U+FFFD and name a different entry than it spells.
 */
export const assert_path_string = (path: string): void => {
	if (typeof path !== 'string') throw new TypeError('fs paths are strings');
	if (path.includes('\0')) throw new TypeError('fs paths hold no NUL byte');
	if (!path.isWellFormed()) throw new TypeError('fs paths are well-formed Unicode');
};

/**
 * Refuses a path segment holding a `/`, which no split of a path makes, so a segment forged
 * by a polluted intrinsic (`split`, `pop`, an array iterator) is never taken as one component.
 * Checked by index, which no prototype can intercept.
 */
const assert_segment = (name: unknown, requested: string): string => {
	if (typeof name !== 'string') {
		throw to_outside_error(requested, `${requested} yields a path segment that is not a string`);
	}
	for (let i = 0; i < name.length; i++) {
		if (name[i] === '/') {
			throw to_outside_error(
				requested,
				`${requested} yields the path segment ${name}, which holds a \`/\``
			);
		}
	}
	return name;
};

/**
 * Resolves `requested` lexically beneath `root`, refusing an absolute path
 * and one whose `..` segments climb above it.
 * @throws `TypeError` - for a path that isn't a well-formed string or holds a NUL byte
 * @throws `FsError` - `outside_root`
 */
export const to_lexical_path = (root: Root, requested: string): LexicalPath => {
	assert_path_string(requested);
	if (requested.startsWith('/')) {
		throw to_outside_error(requested, `absolute path ${requested}`);
	}
	const parts = requested.split('/');
	const segments: Array<string> = [];
	for (const segment of parts) {
		if (segment === '' || segment === '.') continue;
		if (segment === '..') {
			if (segments.length === 0) {
				throw to_outside_error(requested, `${requested} climbs above ${root.path}`);
			}
			segments.pop();
		} else {
			segments.push(assert_segment(segment, requested));
		}
	}
	if (segments.length === 0) return { path: root.path, segments, dir: false };
	const last = parts.at(-1);
	return {
		path: root.prefix + segments.join('/'),
		segments,
		dir: last === '' || last === '.' || last === '..'
	};
};

// the path an op runs on, keeping a requested trailing `/` so the kernel requires a directory
export const to_op_path = (target: string, lexical: LexicalPath): string =>
	lexical.dir ? target + '/' : target;

/*

Confinement, matching `openat2` with `RESOLVE_BENEATH`. The requested path's `..` segments are
resolved lexically first (`to_lexical_path`), then the path is walked from the handle's root
one component at a time: a symlink is read and its target walked in its place, an absolute
target is `outside_root`, and a `..` in a target that would climb above the root is
`outside_root`, even when the path would land back inside. With `follow` the final component
is followed too; without it the walk stops at the final component, for ops that act on a
symlink itself.

The walk returns the path the op should use: the real path of an existing entry, so the op
follows no symlink the walk didn't see, or for a missing one its real parent joined with the
rest. A final symlink whose target is missing returns the link's own path, so the op follows it
as the kernel would (`create_new` then reports `'exists'`, as `O_EXCL` does).

A component the walk passes through must be a directory, as the kernel requires, so a
symlink to `a.txt/` or `a.txt/..` is `not_a_directory`, never the file or the root.

Async confinement first tries `realpath`: a path that is its own real path holds no symlink,
which settles the common case in one call. A missing final component whose parent is its own real
path, and that `lstat` finds no symlink at, settles in two more, so a miss skips the walk.
When an async op passes `existing`, nothing being at the path is `not_found` at once, without
the final op, unless the path may be too long for the kernel, which the final op then reports;
a sync miss constructs no error to spare, so the sync ops don't.

The walk is synchronous, in the async ops too, so its `lstat`s and `readlink`s don't each cost a
trip through the libuv threadpool. An async op's walk runs after `realpath` has just resolved
the same components, which leaves them in the kernel's dentry cache, so it blocks the event
loop only for those lookups, and on a network or FUSE filesystem for however long the server
takes to revalidate them, bounded by the path's components and `MAX_SYMLINKS`.

A real path beneath the root's prefix can't have come through a symlink in the root's own
path, since a real path holds no symlink, so the walk skips the root re-check after one.
Reads use `lstatSync` with `throwIfNoEntry: false`, so a missing entry constructs no error.

*/

// `outside_root` naming the path as requested, `explanation` its `cause`
const to_outside_error = (requested: string, explanation: string): FsError =>
	new FsError('outside_root', requested, { cause: new Error(explanation) });

const to_moved_root_error = (root: Root, requested: string, root_real: string): FsError =>
	to_outside_error(
		requested,
		`${requested} resolves through the moved ${root.path} to ${root_real}`
	);

/**
 * `path` with a trailing `/`, so a real path of it requires a directory, as the runtime's builtin
 * opens a handle's directory before every op: a file in a handle's directory's place is then
 * `ENOTDIR`, never the entry an op on `''` acts on.
 */
const to_dir_path = (path: string): string => (path === '/' ? path : path + '/');

/**
 * Why the real path of `root`'s directory failed: a symlink in its place, or in the place of a
 * directory on the way to it, is `outside_root`, as a root that moved is, whether the link loops,
 * dangles, or leaves; else the failure's own kind, `not_found` for a directory that's gone and
 * `not_a_directory` for a file in its place, and a real path that isn't UTF-8 `io_error`, as
 * anywhere. Read only once the real path has failed, so it costs an op on a sound handle nothing.
 */
const to_root_failure = (root: Root, requested: string, error: unknown): FsError => {
	// a real path that isn't UTF-8, refused as such
	if (is_own_fs_error(error)) return error;
	const names = root.path.split('/');
	for (let i = 2; i <= names.length; i++) {
		const path = names.slice(0, i).join('/');
		let s: Stats | undefined;
		try {
			s = lstatSync(path, { throwIfNoEntry: false });
		} catch {
			break;
		}
		if (s === undefined) break;
		if (s.isSymbolicLink()) {
			return to_outside_error(
				requested,
				`${requested} resolves through the symlink ${path}, in the place of a directory on the way to ${root.path}`
			);
		}
		if (!s.isDirectory()) break;
	}
	return to_fs_error(error, root.path);
};

/**
 * Checks that `root`'s directory is still the one the handle was opened on, as the runtime's
 * builtin opens it before every op, for an op refused by its path's shape before the path is
 * resolved. A guardrail, as all of the module's confinement is.
 * @throws `FsError` - as `to_root_failure` sorts a failure, or `outside_root` for a moved root
 */
export const check_root = async (root: Root, requested: string): Promise<void> => {
	let real: string;
	try {
		real = await realpath_text(to_dir_path(root.path));
	} catch (error) {
		throw to_root_failure(root, requested, error);
	}
	if (real !== root.path) throw to_moved_root_error(root, requested, real);
};

const to_absolute_link_error = (requested: string, link: string, target: string): FsError =>
	to_outside_error(
		requested,
		`${requested} reaches the absolute symlink ${link} -> ${target}, which a handle never follows`
	);

const to_climb_error = (root: Root, requested: string, link: string | null): FsError =>
	to_outside_error(
		requested,
		link === null
			? `${requested} climbs above ${root.path}`
			: `${requested} climbs above ${root.path} through the symlink ${link}`
	);

const to_symlinks_error = (path: string): FsError =>
	new FsError('io_error', path, { cause: new Error(`too many symlinks at ${path}`) });

/**
 * The state of one walk beneath a root. Segments are popped from the end of `stack`.
 */
interface Walk {
	current: string;
	stack: Array<string>;
	links: number;
	// the last symlink whose target the walk entered, for the climb error
	last_link: string | null;
	// a symlink met as the final component, returned when its target is missing
	final_link: string | null;
}

const create_walk = (root: Root, segments: Array<string>): Walk => ({
	current: root.path,
	stack: segments.toReversed(),
	links: 0,
	last_link: null,
	final_link: null
});

/**
 * Takes the walk's next segment, applying `.` and `..`.
 * @returns the next component's path, or `null` when the segment needs no lookup
 */
const step_walk = (root: Root, requested: string, walk: Walk): string | null => {
	const name = assert_segment(walk.stack.pop(), requested);
	if (name === '' || name === '.') return null;
	if (name === '..') {
		if (walk.current === root.path) throw to_climb_error(root, requested, walk.last_link);
		walk.current = dirname(walk.current);
		return null;
	}
	return walk.current === '/' ? '/' + name : walk.current + '/' + name;
};

/**
 * The path for a component the walk found missing: the rest of the path can't hold a symlink.
 */
const to_missing_path = (walk: Walk, next: string): string => {
	if (walk.stack.includes('..')) {
		// a symlink target climbing out of a missing directory, which the kernel can't walk either
		throw new FsError('not_found', next);
	}
	if (walk.final_link !== null) return walk.final_link;
	return walk.stack.length === 0 ? next : next + '/' + walk.stack.toReversed().join('/');
};

// fatal, so bytes that aren't UTF-8 throw rather than decode to U+FFFD,
// and with `ignoreBOM`, so a leading BOM is kept as part of the name
export const utf8_decoder = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true });

/**
 * Decodes a symlink target or entry name read as bytes, refusing one that isn't UTF-8:
 * decoded lossily, its U+FFFD would name a different entry than the kernel follows.
 * The refusal is `io_error`, not `outside_root`, since nothing showed the bytes leave the
 * handle; the runtime's native op, which never decodes them, follows such a link.
 */
export const decode_name = (bytes: Uint8Array, path: string, what: string): string => {
	try {
		return utf8_decoder.decode(bytes);
	} catch {
		throw new FsError('io_error', path, {
			cause: new Error(`${path} ${what} ${to_escaped_bytes(bytes)}, which isn't UTF-8`)
		});
	}
};

/**
 * A path's real path, read as bytes and decoded as UTF-8, so a real path that isn't
 * fails with `io_error` rather than decoding to U+FFFD and naming a different path.
 */
export const realpath_text = async (path: string): Promise<string> =>
	decode_name(await realpath(path, { encoding: 'buffer' }), path, 'has the real path');

const realpath_text_sync = (path: string): string =>
	decode_name(realpath_sync_native(path, { encoding: 'buffer' }), path, 'has the real path');

// printable ASCII as itself, every other byte as `\xNN`
const to_escaped_bytes = (bytes: Uint8Array): string => {
	let text = '';
	for (const byte of bytes) {
		text +=
			byte >= 0x20 && byte < 0x7f && byte !== 0x5c
				? String.fromCharCode(byte)
				: '\\x' + byte.toString(16).padStart(2, '0');
	}
	return text;
};

/**
 * Takes a symlink's target into the walk in place of the link.
 * The target is read as bytes and must be UTF-8, so the walk follows the bytes the kernel would.
 */
const enter_link = (
	requested: string,
	walk: Walk,
	link: string,
	target_bytes: Uint8Array
): void => {
	if (++walk.links > MAX_SYMLINKS) throw to_symlinks_error(link);
	const target = decode_name(target_bytes, link, 'is a symlink to');
	if (target.startsWith('/')) throw to_absolute_link_error(requested, link, target);
	if (walk.stack.length === 0) walk.final_link ??= link;
	walk.last_link = link;
	const parts = target.split('/');
	for (let i = parts.length - 1; i >= 0; i--) walk.stack.push(parts[i]!);
};

/**
 * Whether nothing is at `path` and its parent holds no symlink, so the path is inside any
 * root it lexically is: a parent that is its own real path has no symlink to leave through,
 * and `lstat` finds a final symlink, dangling or not, which the walk must see.
 * Synchronous, since `realpath` just failed on these components and left them cached.
 */
const is_missing_beneath_real_parent = (path: string): boolean => {
	const parent = dirname(path);
	try {
		return (
			realpath_text_sync(parent) === parent &&
			lstatSync(path, { throwIfNoEntry: false }) === undefined
		);
	} catch {
		return false;
	}
};

/**
 * Whether the kernel can't refuse `path` as too long, a requested trailing `/` and the NUL
 * counted. `path` is the whole op path, root included, and always well-formed text whose
 * UTF-8 bytes are what the op passes, at most 3 per UTF-16 code unit. Checked before answering
 * a miss without the final op, which alone would report `ENAMETOOLONG`.
 */
const is_within_path_max = (path: string): boolean => path.length * 3 + 2 <= PATH_MAX;

/**
 * The walk, once the fast path hasn't settled the path. Synchronous for sync and async ops alike.
 * @param real - the real path the fast path found, or `null` when it failed
 * @param existing - see `confine`
 */
const confine_walk = (
	root: Root,
	requested: string,
	lexical: LexicalPath,
	follow: boolean,
	real: string | null,
	existing: boolean
): string => {
	// a real path beneath the prefix holds no symlink, so the root's own path has none
	if (real === null || !real.startsWith(root.prefix)) {
		let root_real: string;
		try {
			root_real = realpath_text_sync(to_dir_path(root.path));
		} catch (error) {
			throw to_root_failure(root, requested, error);
		}
		if (root_real !== root.path) throw to_moved_root_error(root, requested, root_real);
	}
	const walk = create_walk(root, lexical.segments);
	while (walk.stack.length > 0) {
		const next = step_walk(root, requested, walk);
		if (next === null) continue;
		if (!follow && walk.stack.length === 0) return next;
		let s: Stats | undefined;
		try {
			// `undefined` when missing; `lstatSync` throws `ENOTDIR` instead
			s = lstatSync(next, { throwIfNoEntry: false });
		} catch (error) {
			if (code_of(error) === 'ENOTDIR') return to_missing_path(walk, next);
			throw error;
		}
		if (s === undefined) {
			const missing = to_missing_path(walk, next);
			if (existing && is_within_path_max(missing)) throw new FsError('not_found', lexical.path);
			return missing;
		}
		if (s.isSymbolicLink()) {
			enter_link(requested, walk, next, readlinkSync(next, { encoding: 'buffer' }));
		} else {
			// a component the walk passes through must be a directory, as the kernel requires
			if (walk.stack.length > 0 && !s.isDirectory()) throw new FsError('not_a_directory', next);
			walk.current = next;
		}
	}
	return walk.current;
};

/**
 * Finds the path beneath `root` an op should run on.
 * @param existing - the op needs an entry at the path, so a miss throws `not_found`
 * here rather than returning a path for the op to fail on, sparing the final op
 * when the path is short enough that the op couldn't fail another way
 */
export const confine = async (
	root: Root,
	requested: string,
	lexical: LexicalPath,
	follow: boolean,
	existing = false
): Promise<string> => {
	const { path } = lexical;
	const head = follow || path === root.path ? path : dirname(path);
	let real: string | null = null;
	try {
		// the root's own directory must be one, as the walk's check of it requires
		real = await realpath_text(head === root.path ? to_dir_path(head) : head);
		if (real === head) return path;
	} catch (error) {
		// missing, or not a directory, which the walk sorts out, but for the common miss
		if (
			code_of(error) === 'ENOENT' &&
			head === path &&
			path !== root.path &&
			is_missing_beneath_real_parent(path)
		) {
			if (existing && is_within_path_max(path)) throw new FsError('not_found', path);
			return path;
		}
	}
	return confine_walk(root, requested, lexical, follow, real, existing);
};

/**
 * The sync twin of `confine`, always walking. A `realpath` fast path here constructs an
 * error on every miss, which measured costlier than the `lstat`s it saves on a hit.
 */
export const confine_sync = (
	root: Root,
	requested: string,
	lexical: LexicalPath,
	follow: boolean
): string => confine_walk(root, requested, lexical, follow, null, false);

/**
 * Resolves `path` beneath `root` as every op does, following a final symlink, for another host
 * module holding the handle (`internal/fs_handles.ts`).
 * @throws `TypeError` - for a path that isn't a well-formed string or holds a NUL byte
 * @throws `FsError` - `outside_root`, or the kind the walk met, naming the requested path
 */
export const resolve_beneath_sync = (root: Root, path: string): FsHandleResolution => {
	const lexical = to_lexical_path(root, path);
	try {
		const target = confine_sync(root, path, lexical, true);
		return Object.freeze({ found_path: lexical.path, op_path: to_op_path(target, lexical) });
	} catch (error) {
		throw to_fs_error(error, lexical.path);
	}
};
