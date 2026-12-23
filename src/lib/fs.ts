/**
 * The fs host module: filesystem access through directory handles.
 *
 * Code reaches the filesystem only through an `FsDir` (or the read-only `FsReadDir`),
 * a handle on one directory that resolves relative paths beneath it, the shape of
 * cap-std and WASI preopens. The import is the capability, and handing a narrower
 * handle (`dir.dir('sub')`, `dir.readonly()`) down the call graph is how authority narrows.
 * `fs.project` is the project directory, `fs.open_dir` opens any other directory,
 * `fs.real_path` resolves any absolute path's symlinks, and `fs.temp_dir` makes a fresh
 * directory that removes itself on `await using`.
 * Only `fs` and other handles make handles, and handles and their prototypes are frozen,
 * so a handle's `constructor` makes nothing and no holder can patch another's ops.
 * They and `fs` are null-prototype, so awaiting one adopts no polluted `Object.prototype.then`.
 * Each op reads its handle's state from private fields, never `path`, so an op called
 * on any other object throws `TypeError`.
 *
 * Paths beneath a handle are relative and `/`-separated, and resolve as `openat2` with
 * `RESOLVE_BENEATH` does. An absolute path, or one whose `..` segments climb above the
 * handle, fails with `outside_root`. So does an absolute symlink, and a relative one
 * whose target climbs above the handle, even when it would land back inside
 * (`../root/real`). The path's own `..` segments resolve lexically, before any symlink,
 * so `link/..` is the handle's own directory whatever `link` points at; the runtime's
 * native op resolves them the same way before calling the kernel. A trailing `/`
 * means a directory, as in the kernel: `stat('a.txt/')` and `read('a.txt/')` fail with
 * `not_a_directory`, an op that makes a file, `write('new.txt/')`, `open_write`'s but with
 * `create: false`, or `copy`'s without `recursive`, fails `is_a_directory` whatever the name
 * holds, once the way to it resolves, a final symlink never followed, a recursive `copy` to
 * `link/` follows the link, its source's kind whatever it is, and `remove` and `rename` refuse a
 * symlink named with a trailing `/` (`not_a_directory`), never acting on its target.
 * `remove` and `rename` refuse the handle's own directory with `io_error`.
 * Through a handle whose directory is gone, an op meets `not_found`, as `stat` returning `null`
 * does; with a file in its place, `not_a_directory`, never acting on the file; and with a symlink
 * in its place, or in the place of a directory on the way to it, `outside_root`, as through a
 * handle whose directory moved.
 * Symlink targets, real paths, and listed names are read as bytes, and one that isn't UTF-8 fails
 * with `io_error`, since no string names what the kernel would reach.
 * A symlink's target is data: `symlink` stores any target verbatim and `read_link` returns it,
 * and following a link is what's confined, by whichever handle reaches it.
 *
 * Errors are typed: each op throws an `FsError` (`fs_error.ts`) whose `kind` names the
 * failure, and `is_fs_error` recognizes one from any copy of Gro. Each op's one expected failure
 * returns a value instead of throwing: `stat` returns `null` on `not_found`,
 * `exists` returns `false`, `read_if_exists` and `read_text_if_exists` return `null`,
 * `remove({missing_ok})` and `mkdir({exists_ok})` return normally,
 * and `write({create_new})` and `symlink` return `'exists'`. Every other kind still throws,
 * so a permission or I/O error is never mistaken for a missing file.
 *
 * This is the Node implementation, which runs on the Node gro. Its gaps against
 * the runtime's builtin, which it documents rather than the API weakening to match:
 *
 * - Confinement is a check, then an open: the path is walked beneath the handle's
 *   directory one component at a time, reading each symlink, then the op runs on the
 *   path the walk found, `read_link`, `set_times`, `set_mode`, and `symlink` included.
 *   A symlink swapped in between escapes, since Node has no `openat2`, and so does one swapped
 *   for an entry of a tree a recursive copy has read the kind of but not yet copied.
 *   The twin's confinement is a guardrail against mistakes, not a boundary.
 * - Intrinsics stay pollutable: code that patches `String.prototype`, `Array.prototype`,
 *   or `Promise` after this module loads runs inside its ops. The walk refuses a segment
 *   holding a `/`, so a forged segment can't climb out, and the Node functions it, its
 *   walk (`internal/fs_confine.ts`), and its recursive copy (`internal/fs_copy.ts`) call are
 *   copied at load, so `syncBuiltinESMExports` can't rebind them.
 * - A handle opened on `/proc` follows its magic links, which the kernel resolves
 *   without a path the walk can check.
 * - `fs.open_dir` and `fs.real_path` take any absolute path, checked against no grant.
 * - Any module can import `node:fs`, so a narrowed handle holds only code that
 *   uses the handles.
 * - `fs.project` is the working directory when this module loads, the same source
 *   as the cwd host module's `cwd`; `getcwd` returns a path with symlinks resolved. Importing
 *   the module throws when the working directory has been removed, or when its path
 *   isn't UTF-8, which Node would report lossily as a different path.
 *
 * @module
 */

import * as node_fs_promises from 'node:fs/promises';
import * as node_fs from 'node:fs';
import type { Dir, Dirent, Stats } from 'node:fs';
import type { FileHandle } from 'node:fs/promises';
import * as node_buffer from 'node:buffer';
import * as node_os from 'node:os';
import * as node_path from 'node:path';
import * as node_util from 'node:util';

import { FsError } from './fs_error.ts';
import { to_checked_cwd } from './internal/cwd.ts';
import {
	assert_path_string,
	check_root,
	code_of,
	confine,
	confine_sync,
	decode_name,
	is_not_found,
	realpath_text,
	resolve_beneath_sync,
	to_fs_error,
	to_kind,
	to_lexical_path,
	to_op_path,
	to_refusal,
	to_root,
	utf8_decoder,
	type LexicalPath,
	type Root
} from './internal/fs_confine.ts';
import { copy_file, copy_tree } from './internal/fs_copy.ts';
import { register_fs_handle } from './internal/fs_handles.ts';
import { compare_code_points } from './internal/code_points.ts';
import { create_record, freeze_methods } from './internal/records.ts';

// copied at load rather than imported by name, since a named import of a builtin is a live
// binding that `syncBuiltinESMExports` rebinds to whatever a caller assigned to the export
const {
	chmod,
	lstat,
	lutimes,
	mkdir,
	mkdtemp,
	open,
	opendir,
	readFile,
	readlink,
	rename,
	rm,
	rmdir,
	stat,
	symlink,
	unlink,
	utimes,
	writeFile
} = node_fs_promises;
const { closeSync, fstatSync, lstatSync, openSync, readFileSync, statSync } = node_fs;
const {
	O_APPEND,
	O_CREAT,
	O_DIRECTORY,
	O_EXCL,
	O_NOFOLLOW,
	O_NOCTTY,
	O_NONBLOCK,
	O_RDONLY,
	O_TRUNC,
	O_WRONLY
} = node_fs.constants;
const { tmpdir } = node_os;
const get_random_values = globalThis.crypto.getRandomValues.bind(globalThis.crypto);
const { versions } = globalThis.process;
const { basename, dirname, isAbsolute } = node_path;
const { compare: compare_bytes } = node_buffer.Buffer;
const { isSharedArrayBuffer: is_shared_array_buffer, isUint8Array: is_uint8_array } =
	node_util.types;

// the most bytes a whole-file read reads, `readFile`'s limit, as on the runtime
const MAX_READ_BYTES = 2 ** 31 - 1;

// TODO: `FsFile` and `dir.open(path)`, a file open to read and write, extending `FsReadFile` and
// `FsWriteFile`, once a caller needs one

/**
 * The kind of a filesystem entry. `stat` with `follow` (the default) never
 * returns `'symlink'`; `stat` without it and `list` do.
 */
export type FileKind = 'file' | 'directory' | 'symlink' | 'other';

/**
 * What `stat` reports about an entry.
 */
export interface FileInfo {
	kind: FileKind;
	/**
	 * Size in bytes.
	 */
	size: number;
	/**
	 * Last modification time in milliseconds since the epoch.
	 */
	mtime_ms: number;
	/**
	 * The permission bits, like `0o644`, without the file type bits.
	 */
	mode: number;
	/**
	 * The count of hard links, the names the entry has across the filesystem,
	 * so a check can refuse a file that another name could change.
	 */
	nlink: number;
}

/**
 * One entry of a directory listing, its kind read without following a symlink.
 */
export interface DirEntry {
	name: string;
	kind: FileKind;
}

export interface FsStatOptions {
	/**
	 * Whether a final symlink is followed to its target. Defaults to `true`.
	 */
	follow?: boolean;
}

/**
 * The times `set_times` gives an entry, in milliseconds since the epoch, as `FileInfo.mtime_ms`.
 * Each is a finite number from `0` to `8.64e15`, the range of a `Date`, else a `TypeError`,
 * and the filesystem may clamp a time beyond its own range.
 * The Node implementation passes seconds as a double that libuv truncates, to a microsecond
 * on libuv 1.51 (Node 24.14) and to a nanosecond on 1.52.1 (Node 26.13): on the microsecond step an integer is
 * stored exactly through 2242, and on the nanosecond step within half the double's spacing
 * (119ns from 2004 to 2038), so `stat` can show an integer one step of its own double off
 * where that spacing is the coarser, as from 2038-01-19 to 2039-09-07.
 */
export interface FsTimes {
	/**
	 * The last modification time.
	 */
	mtime_ms: number;
	/**
	 * The last access time. Defaults to `mtime_ms`.
	 */
	atime_ms?: number;
}

export interface FsWriteOptions {
	/**
	 * Fail with `'exists'` rather than replace an existing entry, any entry, a symlink never
	 * followed, so one that dangles, loops, or leaves the handle is `'exists'` too.
	 */
	create_new?: boolean;
	/**
	 * Replace the file whole or not at all: a fresh file beside it, named `.`, the name, `.`,
	 * six random letters or digits, and `.tmp`, is written, flushed to storage, and renamed over it,
	 * then the directory is flushed, so a reader, and the file after a crash, sees the old
	 * contents or the new, never part of either. Without `mode` the new file keeps the bits of
	 * the one it replaces. The path's entry is a regular file or nothing: a final symlink is
	 * refused with `io_error`, never followed nor replaced, a directory is `is_a_directory`, and a
	 * FIFO, a socket, or a device is `io_error`. A hard link's other names keep the old contents,
	 * and the new file is the process's, its owner and group, with none of the old one's ACLs
	 * or extended attributes.
	 * With `create_new`, a `TypeError`. On gro, in the run's box, a file at the project's top
	 * level fails `permission_denied`, since the box makes no entry there.
	 */
	atomic?: boolean;
	/**
	 * The permission bits of a newly created file, before the umask, masked to `0o777`,
	 * so no setuid, setgid, or sticky bit, and with `atomic`, of the file that replaces one.
	 * An integer from `0` to `0o7777`, else a `TypeError`.
	 */
	mode?: number;
}

export interface FsMkdirOptions {
	/**
	 * Create missing parents too; an existing directory is then not an error.
	 */
	recursive?: boolean;
	/**
	 * Return normally when the directory exists. An existing non-directory still throws.
	 */
	exists_ok?: boolean;
	/**
	 * The permission bits of each directory the call makes, before the umask, masked to `0o777`,
	 * so the mode asks for no setuid, setgid, or sticky bit (a directory made in a setgid directory
	 * still takes setgid from it, as Linux gives it); a directory already there keeps its own.
	 * An integer from `0` to `0o7777`, else a `TypeError`.
	 */
	mode?: number;
}

export interface FsRemoveOptions {
	/**
	 * Remove a directory and everything in it. Without it, only a file,
	 * a symlink, or an empty directory is removed.
	 */
	recursive?: boolean;
	/**
	 * Return normally when nothing is at the path.
	 */
	missing_ok?: boolean;
}

export interface FsCopyOptions {
	/**
	 * Copy a directory and everything in it, the missing parents of `to` made first: into `to`,
	 * made, or merged into a directory there, each entry by its name, never following a symlink,
	 * a symlink copied as the link, its target as stored, over nothing or a symlink, a file made
	 * anew over nothing, a file, or a symlink, and an entry over a directory, or a directory over
	 * anything else, refused. A file at `from` is copied as without `recursive`, and a dangling
	 * symlink as the link, over a symlink at `to`, never through it. What the copy makes gets its
	 * source's permission bits less setuid, setgid, and sticky, a directory once its entries are in.
	 */
	recursive?: boolean;
}

export interface FsOpenReadOptions {
	/**
	 * Whether a final symlink is followed to its target, confined as any path is.
	 * Defaults to `true`; `false` refuses one with `io_error`, so the file opened is the entry
	 * the path names.
	 */
	follow?: boolean;
}

export interface FsOpenWriteOptions {
	/**
	 * Whether the open makes the file: `true` (the default) when nothing is there,
	 * `false` never, so a missing file is `not_found`, and `'new'` only,
	 * so any entry there is `already_exists`, a symlink never followed.
	 */
	create?: boolean | 'new';
	/**
	 * Keep what the file holds and land each write at its end. Without it, the file is emptied
	 * as it opens.
	 */
	append?: boolean;
	/**
	 * The permission bits of a file the open makes, before the umask, masked to `0o777`,
	 * `0o666` by default; a file already there keeps its own.
	 * An integer from `0` to `0o7777`, else a `TypeError`.
	 */
	mode?: number;
	/**
	 * Whether a final symlink is followed to its target, confined as any path is.
	 * Defaults to `true`; `false` refuses one with `io_error`.
	 */
	follow?: boolean;
}

export interface FsReadAllOptions {
	/**
	 * The most bytes read, an integer from `0` to `2 ** 31 - 1`, which is the default.
	 * A file holding more past where it is fails with `io_error`, before a byte is read
	 * when its size says so.
	 */
	max_bytes?: number;
}

/**
 * A regular file open to read, from `open_read`.
 * It holds the file opened, wherever its names go, until `close` or `await using` closes it;
 * collecting an open one closes it too, as a backstop, never a way to rely on.
 * Reads are sequential, each from where the last ended.
 * Every method but `close` on a closed file is `io_error`.
 */
export interface FsReadFile {
	/**
	 * The absolute path the file was opened by, for display. It carries no authority.
	 */
	readonly path: string;
	/**
	 * Reads into `buffer` from where the file is, by one read of the kernel's.
	 * @returns how many bytes it read, `0` at the file's end or for an empty buffer
	 * @throws `TypeError` - for anything but a `Uint8Array`, and a view of a detached,
	 * shared, or resizable buffer
	 */
	read(buffer: Uint8Array): Promise<number>;
	/**
	 * Reads the rest of the file, from where it is to its end.
	 * @returns the bytes, spanning a plain `ArrayBuffer` of their own, as `FsReadDir.read`'s do
	 * @throws `TypeError` - for a `max_bytes` that isn't an integer from `0` to `2 ** 31 - 1`
	 * @throws `FsError` - `io_error` for a file holding more than `max_bytes` past where it is
	 */
	read_all(options?: FsReadAllOptions): Promise<Uint8Array<ArrayBuffer>>;
	/**
	 * @returns what the open file is now, read from the file opened, wherever its names went
	 */
	stat(): Promise<FileInfo>;
	/**
	 * Closes the file. A file closed already is left as it is. A failure the close reports
	 * rejects with `FsError` on Node and is dropped on the runtime.
	 */
	close(): Promise<void>;
	/**
	 * Closes the file, as `close` does.
	 */
	[Symbol.asyncDispose](): Promise<void>;
}

/**
 * A regular file open to write, from `open_write`.
 * It holds the file opened, wherever its names go, until `close` or `await using` closes it;
 * collecting an open one closes it too, as a backstop, never a way to rely on.
 * Writes are sequential, each after the last, or at the file's end when it was opened to append.
 * Every method but `close` on a closed file is `io_error`.
 */
export interface FsWriteFile {
	/**
	 * The absolute path the file was opened by, for display. It carries no authority.
	 */
	readonly path: string;
	/**
	 * Writes all of `data`, a string as UTF-8 or a `Uint8Array`'s bytes, copied first.
	 * A write that fails partway may leave part written.
	 * @throws `TypeError` - for anything else, and a view of a detached buffer
	 * @throws `FsError` - `no_space` when the filesystem has no room
	 */
	write(data: Uint8Array | string): Promise<void>;
	/**
	 * Flushes what was written, and the file's metadata, to storage (`fsync`),
	 * so it outlasts a crash. A new file's name outlasts one only once its directory is
	 * synced too (`FsDir.sync`).
	 */
	sync(): Promise<void>;
	/**
	 * @returns what the open file is now, read from the file opened, wherever its names went
	 */
	stat(): Promise<FileInfo>;
	/**
	 * Closes the file. A file closed already is left as it is. A failure the close reports
	 * rejects with `FsError` on Node and is dropped on the runtime, so what must be durable
	 * is synced first.
	 */
	close(): Promise<void>;
	/**
	 * Closes the file, as `close` does.
	 */
	[Symbol.asyncDispose](): Promise<void>;
}

/**
 * A read-only handle on a directory. Every path is relative to it.
 */
export interface FsReadDir {
	/**
	 * The directory's absolute real path, for display and as a spawned process's cwd.
	 * It carries no authority: ops take relative paths on the handle.
	 */
	readonly path: string;
	/**
	 * Narrows to a subdirectory, which must exist.
	 * @throws `FsError` - `not_found`, `not_a_directory`, `outside_root`
	 */
	dir(path: string): FsReadDir;
	/**
	 * @returns the entry's info, or `null` when nothing is at `path`
	 * (a path through a file throws `not_a_directory`)
	 */
	stat(path: string, options?: FsStatOptions): Promise<FileInfo | null>;
	/**
	 * Whether an entry is at `path`, following a final symlink.
	 */
	exists(path: string): Promise<boolean>;
	/**
	 * @returns the file's bytes, spanning a plain `ArrayBuffer` of their own, never a
	 * `SharedArrayBuffer`, so they pass where a `BufferSource` is taken, like Node's
	 * `crypto.subtle.digest`, and their `buffer` holds nothing else
	 */
	read(path: string): Promise<Uint8Array<ArrayBuffer>>;
	/**
	 * Reads a file as UTF-8.
	 */
	read_text(path: string): Promise<string>;
	/**
	 * @returns the file's bytes as `read` returns them, or `null` when nothing is at `path`
	 */
	read_if_exists(path: string): Promise<Uint8Array<ArrayBuffer> | null>;
	/**
	 * @returns the file's UTF-8 text, or `null` when nothing is at `path`
	 */
	read_text_if_exists(path: string): Promise<string | null>;
	/**
	 * Opens a regular file to read, held open until it's closed,
	 * for a check on the file opened and a read of it that no name swapped in between can stand in for,
	 * or reads of a file too large to hold at once.
	 * Anything else is refused before it's returned: a directory `is_a_directory`,
	 * and a FIFO, socket, or device `io_error`, never waited on.
	 * @throws `FsError` - `not_found`, `not_a_directory`, `is_a_directory`, `permission_denied`,
	 * `outside_root`, `io_error` for a final symlink with `follow: false`, `not_granted` on the runtime
	 */
	open_read(path: string, options?: FsOpenReadOptions): Promise<FsReadFile>;
	/**
	 * Lists a directory's entries sorted by name, comparing the names' UTF-8 bytes,
	 * which is code point order, never a locale's or UTF-16's,
	 * so a listing is in one order on every filesystem and runtime.
	 * The whole directory is read before the first entry is yielded.
	 * An entry whose name isn't UTF-8 fails the listing with `io_error`, before any entry,
	 * since no string names it.
	 * @param path - defaults to the handle's own directory
	 */
	list(path?: string): AsyncIterable<DirEntry>;
	/**
	 * Reads a symlink's target as stored, never following the link,
	 * so the target may be absolute or lead outside the handle: reading it reaches nothing.
	 * A target that isn't UTF-8 fails with `io_error`, since no string spells it.
	 * @throws `FsError` - `not_found`; `io_error` when the entry isn't a symlink
	 */
	read_link(path: string): Promise<string>;
	stat_sync(path: string, options?: FsStatOptions): FileInfo | null;
	exists_sync(path: string): boolean;
	read_text_sync(path: string): string;
}

/**
 * A read-write handle on a directory. Every path is relative to it.
 */
export interface FsDir extends FsReadDir {
	dir(path: string): FsDir;
	/**
	 * A handle on the same directory without the write ops, at runtime as well as in types.
	 */
	readonly(): FsReadDir;
	/**
	 * Writes a file, replacing one that exists, or with `create_new` only creating one,
	 * or with `atomic` replacing it whole by a rename.
	 * `data` is a string, written as UTF-8, or a `Uint8Array`, else a `TypeError`,
	 * as is a view of a detached buffer, refused before the file is opened.
	 * @returns with `create_new`, `'created'`, or `'exists'` when an entry was already there
	 */
	write(
		path: string,
		data: Uint8Array | string,
		options: FsWriteOptions & { create_new: true; atomic?: false }
	): Promise<'created' | 'exists'>;
	write(
		path: string,
		data: Uint8Array | string,
		options?: FsWriteOptions & { create_new?: false }
	): Promise<void>;
	write(
		path: string,
		data: Uint8Array | string,
		options?: FsWriteOptions
	): Promise<'created' | 'exists' | void>;
	/**
	 * Opens a regular file to write, held open until it's closed, for writes of what can't be
	 * held at once, a `sync` of the file written, or appends.
	 * It's made as `create` says, and emptied as it opens unless `append`.
	 * Anything else is refused before it's returned, a directory `is_a_directory`,
	 * and a FIFO, socket, or device `io_error`, never waited on.
	 * @throws `TypeError` - for a `create` that isn't a boolean or `'new'`, and a mode that isn't an
	 * integer from `0` to `0o7777`
	 * @throws `FsError` - `not_found` with `create: false`, `already_exists` with `create: 'new'`,
	 * `not_a_directory`, `is_a_directory`, `permission_denied`, `no_space`, `outside_root`,
	 * `io_error` for a final symlink with `follow: false`, `not_granted` on the runtime
	 */
	open_write(path: string, options?: FsOpenWriteOptions): Promise<FsWriteFile>;
	mkdir(path: string, options?: FsMkdirOptions): Promise<void>;
	/**
	 * Removes an entry. A final symlink is removed, not its target,
	 * and with a trailing `/` refused as `not_a_directory`.
	 * The handle's own directory (`''`) is refused with `io_error`.
	 */
	remove(path: string, options?: FsRemoveOptions): Promise<void>;
	/**
	 * Renames an entry, replacing what's at `to` as the OS does. Symlinks are moved, not followed.
	 * The handle's own directory at either end is refused with `io_error`.
	 * The ends are taken in the OS's order: the way to `from`, then the way to `to`, then the
	 * entries, so a source whose directory is missing or isn't one is the failure whatever `to`
	 * is, and a missing source is found after the way to `to`. A missing entry or a
	 * non-directory, which could be either end's, names `to` when the source is there, else `from`.
	 * A source in a directory the run can't search is `permission_denied` naming `from` when
	 * `to`'s directory is missing, a directory, or a file named with no symlink on the way; a file
	 * reached through a symlink, or a non-directory before it, is `not_a_directory` naming `from`,
	 * and any other failure on the way to it, a loop among them, names `to`.
	 * @throws `TypeError` - for a path that isn't a well-formed string or holds a NUL byte
	 * @throws `FsError` - `not_found`, `not_a_directory`, `is_a_directory` for a file renamed over
	 * a directory, `not_empty` for a directory renamed over one that holds entries (`already_exists`
	 * where the filesystem says so), `permission_denied`, `no_space`, `outside_root`, `io_error`
	 * for the handle's own directory and any other failure (a directory into itself, another
	 * filesystem), `not_granted` on the runtime, which also refuses with `io_error` moving a
	 * directory that is or holds a root of the run
	 */
	rename(from: string, to: string): Promise<void>;
	/**
	 * Copies a file over what's at `to`, written in place over a file, or a symlink's file, and
	 * made where a dangling symlink leads, with the source's permission bits less setuid, setgid,
	 * and sticky; or with `recursive` a directory tree. A FIFO, a socket, or a device at either
	 * end is refused by its kind before it's opened, so a copy never waits on a FIFO.
	 * `from` is read before the way to `to` is taken, so a source that's refused, missing or,
	 * without `recursive`, a directory, is the failure whatever `to` is, and a directory is
	 * refused before anything at `to` is touched. A missing entry or a non-directory, which could
	 * be either end's, names `to` when the source is there, a dangling symlink included, else `from`.
	 * Any other failure on the way to `to`, a loop, a name too long, a directory it can't search,
	 * or a path leaving the handle, names `to`, the way ending at `to`'s directory without
	 * `recursive` when a `/` follows `to`, and for a dangling symlink at `from` when none does;
	 * any other, a refusal at `to` included, `from`.
	 * @throws `TypeError` - for a path that isn't a well-formed string or holds a NUL byte
	 * @throws `FsError` - `not_found`, `not_a_directory`, `is_a_directory` for a directory without
	 * `recursive`, a directory at `to`, and without `recursive` a `to` a `/` follows, whatever it
	 * names, `already_exists` with `recursive` for a symlink over a file and a directory onto a
	 * dangling symlink, `permission_denied`, `no_space`, `outside_root`, with `recursive` for a
	 * `to` a `/` follows through a symlink out, `io_error` for any other failure, a FIFO, a
	 * socket, or a device at either end, and with `recursive` a tree copied into itself, an entry
	 * onto itself, or an entry over one it can't replace, `not_granted` on the runtime
	 */
	copy(from: string, to: string, options?: FsCopyOptions): Promise<void>;
	/**
	 * Sets an entry's modification and access times, `atime_ms` defaulting to `mtime_ms`.
	 * A final symlink is followed, its target confined as any path is,
	 * unless `follow` is `false`, which sets the link's own times.
	 * The runtime's run box, as designed, refuses `follow: false` with `permission_denied`,
	 * since no form of it can be bounded there.
	 * The current time is the caller's `Date.now()`.
	 * @throws `TypeError` - for a time that isn't a finite number from `0` to `8.64e15`
	 * @throws `FsError` - `not_found`, `not_a_directory`, `permission_denied`, `outside_root`
	 */
	set_times(path: string, times: FsTimes, options?: FsStatOptions): Promise<void>;
	/**
	 * Sets an entry's permission bits, like `0o755`, following a final symlink,
	 * whose target is confined as any path is (Linux has no mode of its own for a link).
	 * The mode is absolute, never symbolic, and holds no setuid, setgid, or sticky bit.
	 * @throws `TypeError` - for a mode that isn't an integer from `0` to `0o777`
	 * @throws `FsError` - `not_found`, `not_a_directory`, `permission_denied`, `outside_root`
	 */
	set_mode(path: string, mode: number): Promise<void>;
	/**
	 * Creates a symlink at `path` pointing at `target`, path first like every handle op.
	 * The target is data, stored verbatim and never resolved, so it may be relative,
	 * absolute, or dangling: following a link is what's confined, by every handle that reaches it.
	 * The final component of `path` is never followed, and its parent is confined.
	 * @returns `'created'`, or `'exists'` when any entry was already at `path`, a dangling
	 * symlink included, which is left untouched
	 * @throws `TypeError` - for a `path` ending in `/`, `/.`, or `/..`, which names a directory,
	 * unless it resolves to the handle's own directory (`''`, `'.'`, `'d/..'`), an existing entry
	 * and so `'exists'` while that directory is there (once it's gone or replaced, `symlink` fails
	 * as the handle's other ops do); or a `target` that is empty, holds a NUL byte, or isn't well-formed Unicode
	 * @throws `FsError` - `not_found` for a missing parent, `not_a_directory`, `permission_denied`,
	 * `outside_root`
	 */
	symlink(path: string, target: string): Promise<'created' | 'exists'>;
	/**
	 * Flushes the handle's own directory to storage (`fsync`), so the entries made, renamed,
	 * or removed in it outlast a crash, as after a write's temp file is renamed into place.
	 * It changes no entry, and the kernel syncs a directory only through a read open of it,
	 * so on the runtime it takes the handle's read: one that doesn't read is refused.
	 * To sync a directory beneath, sync the handle `dir()` makes on it.
	 * @throws `FsError` - `not_found` for a handle whose directory is gone, `not_a_directory` when a
	 * file is in its place, `outside_root` when a symlink is, `permission_denied`, `io_error`,
	 * `not_granted` on the runtime
	 */
	sync(): Promise<void>;
}

/**
 * The fs host module's `fs`: the project directory and the ways to reach others.
 */
export interface Fs {
	/**
	 * The project directory.
	 */
	readonly project: FsDir;
	/**
	 * Opens a directory by absolute path.
	 * @throws `TypeError` - for a relative path, or one holding a NUL byte or a lone surrogate
	 * @throws `FsError` - `not_found`, `not_a_directory`; `not_granted` on gro for a path
	 * outside the run's roots
	 */
	open_dir(path: string): Promise<FsDir>;
	/**
	 * The real path of an absolute path, every symlink followed, with `open_dir`'s reach:
	 * on Node any absolute path, checked against no grant; on gro a path inside the run's
	 * roots, its real path one inside them too. Beneath a handle a real path is the
	 * handle's `path` and the confined walk, so handles have no such op.
	 * A real path that isn't UTF-8 fails with `io_error`, since no string spells it.
	 * @throws `TypeError` - for a relative path, or one holding a NUL byte or a lone surrogate
	 * @throws `FsError` - `not_found`, also for a dangling symlink; `not_a_directory` for a path
	 * through a file; `permission_denied`; `not_granted` on gro for a path outside the run's
	 * roots; `io_error` for a symlink loop or any other failure
	 */
	real_path(path: string): Promise<string>;
	/**
	 * Creates a fresh directory under the OS temp directory,
	 * removed with everything in it when disposed (`await using`).
	 * @param prefix - the start of the directory's name, defaults to `'gro-'`.
	 * It names no other directory: a non-string, a `/`, or a NUL byte throws `TypeError`,
	 * and `..` is only the name's start (`..` then six random characters).
	 * @throws `TypeError` - for a prefix that isn't a string or holds a `/` or a NUL byte
	 * @throws `FsError` - `not_granted` on gro for a run started without `--allow-temp` or `-A`
	 */
	temp_dir(prefix?: string): Promise<FsDir & AsyncDisposable>;
}

const to_file_kind = (s: Stats | Dirent<string | Buffer>): FileKind =>
	s.isFile() ? 'file' : s.isDirectory() ? 'directory' : s.isSymbolicLink() ? 'symlink' : 'other';

const to_file_info = (s: Stats): FileInfo => ({
	kind: to_file_kind(s),
	size: s.size,
	mtime_ms: s.mtimeMs,
	mode: s.mode & 0o7777,
	nlink: s.nlink
});

// a plain `Uint8Array` of a Node `Buffer`'s bytes, so code can't come to rely on `Buffer` methods:
// a view of the same memory when the `Buffer` spans its whole `ArrayBuffer`, else a copy, as when
// Node 24 reads a file reporting size 0 (`/proc/self/status`, a FIFO) into its shared pool, or an
// empty file or one holding less than its reported size (a sysfs file) into a larger buffer,
// whose other bytes `.buffer` would expose
const to_bytes = (buffer: Uint8Array<ArrayBuffer>): Uint8Array<ArrayBuffer> =>
	buffer.byteOffset === 0 && buffer.byteLength === buffer.buffer.byteLength
		? new Uint8Array(buffer.buffer)
		: new Uint8Array(buffer);

// the latest time a `Date` holds, in milliseconds since the epoch
const MAX_TIME_MS = 8.64e15;

/**
 * Checks a time for `set_times`, a finite number from `0` to `MAX_TIME_MS`. Node reads a
 * negative time as now, so none reaches it.
 */
const to_time_ms = (value: unknown, name: string): number => {
	if (typeof value !== 'number' || !(value >= 0 && value <= MAX_TIME_MS)) {
		throw new TypeError(`fs times are finite numbers of ms from 0 to ${MAX_TIME_MS}: ${name}`);
	}
	return value;
};

/**
 * Half the step the seconds Node's `utimes` takes are truncated to, in milliseconds.
 * Node's libuv truncates to a microsecond on 1.51 and to a nanosecond on 1.52.1, and any
 * libuv below 1.52 is taken as the microsecond step.
 */
const UTIMES_HALF_STEP_MS = ((): number => {
	const [major = 0, minor = 0] = (versions.uv ?? '').split('.').map(Number);
	return major === 1 && minor < 52 ? 5e-4 : 5e-7;
})();

/**
 * Milliseconds as the seconds Node's `utimes` takes, aimed half a step past the time so the
 * truncation lands on it: `1700000000123 / 1000`, a double 94ns short, would store
 * `…122.999` where libuv truncates to microseconds. The whole seconds are split off first,
 * so the sum rounds once, to the double nearest the aim.
 */
const to_unix_seconds = (ms: number): number => {
	let seconds = Math.trunc(ms / 1000);
	let rest_ms = ms - seconds * 1000;
	if (rest_ms < 0) {
		seconds -= 1;
		rest_ms += 1000;
	}
	return seconds + (rest_ms + UTIMES_HALF_STEP_MS) / 1000;
};

/**
 * Checks a permission mode for `set_mode`, an integer from `0` to `0o777`,
 * so no setuid, setgid, or sticky bit, and no string Node would parse as octal.
 */
const to_permission_mode = (mode: unknown): number => {
	if (typeof mode !== 'number' || !Number.isInteger(mode) || mode < 0 || mode > 0o777) {
		throw new TypeError('fs modes are integers from 0 to 0o777');
	}
	// `-0` as `0`, since Node 24's `chmod` binding aborts the process on a mode that isn't an int32
	return mode | 0;
};

/**
 * Checks the mode of what `write` or `mkdir` makes, an integer from `0` to `0o7777`,
 * and masks it to `0o777`, as the runtime's builtin does, so neither asks for a setuid,
 * setgid, or sticky bit and no string reaches Node, which would parse it as octal.
 */
const to_create_mode = (mode: unknown, op: 'write' | 'mkdir' | 'open_write'): number => {
	if (typeof mode !== 'number' || !Number.isInteger(mode) || mode < 0 || mode > 0o7777) {
		throw new TypeError(`fs ${op} modes are integers from 0 to 0o7777`);
	}
	return mode & 0o777;
};

const DETACHED = "fs can't write a view of a detached buffer";

/**
 * `write`'s data, a string or a `Uint8Array`, checked as the runtime's builtin does,
 * by a brand check no prototype can answer, so no other view or object reaches `writeFile`.
 * A view of a detached buffer is refused, since `writeFile` would empty the file with it,
 * and a view is copied now, as the builtin copies it, so a detach or a change while the write
 * runs changes nothing written; one a resize left out of its buffer's bounds is empty.
 */
const to_write_data = (data: unknown): string | Uint8Array => {
	if (typeof data === 'string') return data;
	if (!is_uint8_array(data)) throw new TypeError('fs write data is a string or a Uint8Array');
	if ((data.buffer as ArrayBuffer).detached) throw new TypeError(DETACHED);
	return data.byteLength === 0 ? new Uint8Array(0) : new Uint8Array(data);
};

/**
 * Checks a symlink's target, stored verbatim: a non-empty string without a NUL byte
 * or a lone surrogate, which would encode as U+FFFD and store a different target than it spells.
 */
const assert_link_target = (target: string): void => {
	if (typeof target !== 'string') throw new TypeError('fs symlink targets are strings');
	if (target === '') throw new TypeError('fs symlink targets are not empty');
	if (target.includes('\0')) throw new TypeError('fs symlink targets hold no NUL byte');
	if (!target.isWellFormed()) throw new TypeError('fs symlink targets are well-formed Unicode');
};

const to_root_error = (lexical: LexicalPath, verb: string): FsError =>
	new FsError('io_error', lexical.path, {
		cause: new Error(`the handle's own directory can't be ${verb}: ${lexical.path}`)
	});

/**
 * Why a sync stat found nothing at `target`, a path a walk returned. Node's `statSync`
 * with `throwIfNoEntry: false` folds `ENOTDIR` into absent (`a.txt/`, or a path through
 * a file), so this stats the path's ancestors, on the missing path only,
 * for the first one that exists.
 */
const to_missing_kind_sync = (
	root: Root,
	target: string,
	dir: boolean
): 'not_found' | 'not_a_directory' => {
	// with a trailing `/`, the entry itself may be the non-directory
	let path = dir ? target : dirname(target);
	for (;;) {
		const s = statSync(path, { throwIfNoEntry: false });
		if (s !== undefined) return s.isDirectory() ? 'not_found' : 'not_a_directory';
		if (path.length <= root.path.length) return 'not_found';
		path = dirname(path);
	}
};

const stat_beneath = async (
	root: Root,
	path: string,
	options?: FsStatOptions
): Promise<FileInfo | null> => {
	const lexical = to_lexical_path(root, path);
	// a trailing `/` follows a final symlink, as in the kernel
	const follow = (options?.follow ?? true) || lexical.dir;
	try {
		const target = to_op_path(await confine(root, path, lexical, follow, true), lexical);
		return to_file_info(await (follow ? stat(target) : lstat(target)));
	} catch (error) {
		if (is_not_found(error)) return null;
		throw to_fs_error(error, lexical.path);
	}
};

const stat_sync_beneath = (root: Root, path: string, options?: FsStatOptions): FileInfo | null => {
	const lexical = to_lexical_path(root, path);
	const follow = (options?.follow ?? true) || lexical.dir;
	let target: string;
	let s: Stats | undefined;
	try {
		target = confine_sync(root, path, lexical, follow);
		const op_path = to_op_path(target, lexical);
		s = follow
			? statSync(op_path, { throwIfNoEntry: false })
			: lstatSync(op_path, { throwIfNoEntry: false });
	} catch (error) {
		if (is_not_found(error)) return null;
		throw to_fs_error(error, lexical.path);
	}
	if (s !== undefined) return to_file_info(s);
	const kind = to_missing_kind_sync(root, target, lexical.dir);
	if (kind === 'not_found') return null;
	throw new FsError(kind, lexical.path);
};

// the key only this module holds, so a handle's `constructor` can't make another handle
const HANDLE_KEY = Symbol('fs handle');

const check_handle_key = (key: symbol): void => {
	if (key !== HANDLE_KEY) {
		throw new TypeError('fs handles come from `fs` and other handles, not a constructor');
	}
};

/**
 * Checks `read`'s buffer as the runtime's builtin does: a `Uint8Array` whose buffer is neither
 * detached, shared, nor resizable, so how many bytes it spans is fixed while the read fills it.
 */
const assert_fillable = (buffer: unknown): Uint8Array => {
	if (!is_uint8_array(buffer)) throw new TypeError('fs read takes a Uint8Array to read into');
	const backing = buffer.buffer;
	if (is_shared_array_buffer(backing)) {
		throw new TypeError("fs can't read into a view of a SharedArrayBuffer");
	}
	if (backing.detached) {
		throw new TypeError("fs can't read into a view of a detached buffer");
	}
	if (backing.resizable) {
		throw new TypeError("fs can't read into a view of a resizable buffer");
	}
	return buffer;
};

/**
 * Checks `read_all`'s `max_bytes`, an integer from `0` to `MAX_READ_BYTES`, which it defaults to.
 */
const to_max_bytes = (max: unknown): number => {
	if (max === undefined) return MAX_READ_BYTES;
	if (typeof max !== 'number' || !Number.isInteger(max) || max < 0 || max > MAX_READ_BYTES) {
		throw new TypeError("fs read_all's max_bytes is an integer from 0 to 2 ** 31 - 1");
	}
	return max;
};

/**
 * The flags `open_write`'s `create` gives, `true` or `undefined` to make the file when missing,
 * `false` never, `'new'` only, else a `TypeError`.
 */
const to_create_flags = (create: unknown): number => {
	if (create === undefined || create === true) return O_CREAT;
	if (create === false) return 0;
	if (create === 'new') return O_CREAT | O_EXCL;
	throw new TypeError("fs open_write's create is a boolean or 'new'");
};

/**
 * Opens `target` with `flags`, never waiting, and keeps a regular file only, as the runtime's
 * builtin does: a directory is `is_a_directory`, and anything else `io_error`, closed first.
 */
const open_regular = async (
	target: string,
	flags: number,
	mode: number,
	lexical_path: string
): Promise<FileHandle> => {
	const handle = await open(target, flags | O_NONBLOCK | O_NOCTTY, mode);
	try {
		const s = await handle.stat();
		if (s.isFile()) return handle;
		if (s.isDirectory()) throw new FsError('is_a_directory', lexical_path);
		throw new FsError('io_error', lexical_path, {
			cause: new Error(`${lexical_path} isn't a regular file`)
		});
	} catch (error) {
		await handle.close();
		throw error;
	}
};

// how long the part of an atomic write's fresh file's name taken from the name beside it may be,
// in UTF-8 bytes, so the whole stays under Linux's `NAME_MAX`, as on the runtime
const BESIDE_NAME_MAX = 200;

// the letters a fresh file's name ends in six of, as `mkdtemp`'s
const BESIDE_LETTERS = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789';

// how many names an atomic write tries for its fresh file, each taken
const BESIDE_TRIES = 100;

const ATOMIC_SYMLINK =
	"a symlink, which an atomic write neither follows nor replaces: write its target's path";
const ATOMIC_NOT_REGULAR =
	"not a regular file (a FIFO, a socket, or a device), which an atomic write doesn't replace";

/**
 * `name` cut to at most `BESIDE_NAME_MAX` UTF-8 bytes at a character's end.
 */
const to_beside_stem = (name: string): string => {
	let bytes = 0;
	let stem = '';
	for (const char of name) {
		const code_point = char.codePointAt(0) ?? 0;
		bytes += code_point < 0x80 ? 1 : code_point < 0x800 ? 2 : code_point < 0x10000 ? 3 : 4;
		if (bytes > BESIDE_NAME_MAX) break;
		stem += char;
	}
	return stem;
};

/**
 * `write` with `atomic`, as the runtime's builtin does it: the entry at the path, its final
 * symlink kept, is a regular file or nothing, a symlink refused, never followed nor replaced;
 * a fresh file beside it, made exclusively with no symlink followed, under `.`, the name cut
 * by `to_beside_stem`, `.`, six random letters or digits, and `.tmp`, is written, flushed to storage, and
 * renamed over it, then the directory is flushed. The new file has `mode` (less the umask) where
 * it's given, else the bits of the file it replaces, set as they are, else `0o666` less the
 * umask. A step that fails removes the fresh file, best effort, and is the failure. The
 * directory is opened for its flush first, so only the flush's own I/O error can follow the
 * rename. The fresh file is made with the bits it ends with, or narrower by the umask, never
 * wider than those. A name a `/` follows is `is_a_directory` once the handle's directory is
 * found, as the builtin refuses it, before the way to the name is taken.
 */
const write_atomic = async (
	root: Root,
	path: string,
	lexical: LexicalPath,
	bytes: string | Uint8Array,
	mode: number | undefined
): Promise<void> => {
	if (lexical.dir) {
		// refused once the handle's directory is found, as the runtime opens it first, before
		// the way to the name, which the refusal never takes
		await check_root(root, path);
		throw new FsError('is_a_directory', lexical.path);
	}
	const target = await confine(root, path, lexical, false);
	const s = await lstat(target).catch((error: unknown) => {
		if (code_of(error) === 'ENOENT') return null;
		throw error;
	});
	if (s?.isSymbolicLink()) {
		throw new FsError('io_error', lexical.path, { cause: new Error(ATOMIC_SYMLINK) });
	}
	if (s?.isDirectory()) throw new FsError('is_a_directory', lexical.path);
	if (s && !s.isFile()) {
		throw new FsError('io_error', lexical.path, { cause: new Error(ATOMIC_NOT_REGULAR) });
	}
	const kept = s ? s.mode & 0o777 : undefined;
	const parent = dirname(target);
	// opened before anything is made, so a directory that can't be read fails before the
	// replace, never after it
	const dir = await open(parent, O_RDONLY | O_DIRECTORY);
	try {
		const stem = to_beside_stem(basename(target));
		const flags = O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_NONBLOCK | O_NOCTTY;
		// made with the bits it ends with, or narrower by the umask, so it's never wider than
		// those, even for a moment
		const made_mode = mode ?? kept ?? 0o666;
		let beside: string | null = null;
		let handle: FileHandle | null = null;
		for (let i = 0; i < BESIDE_TRIES && handle === null; i++) {
			const random = get_random_values(new Uint8Array(6));
			let letters = '';
			for (const byte of random) letters += BESIDE_LETTERS[byte % BESIDE_LETTERS.length];
			beside = `${parent}/.${stem}.${letters}.tmp`;
			try {
				handle = await open(beside, flags, made_mode);
			} catch (error) {
				if (code_of(error) !== 'EEXIST') throw error;
			}
		}
		if (handle === null || beside === null) {
			throw new FsError('already_exists', lexical.path, {
				cause: new Error(`no fresh name beside ${lexical.path} in ${BESIDE_TRIES} tries`)
			});
		}
		try {
			try {
				if (mode === undefined && kept !== undefined) await handle.chmod(kept);
				await handle.writeFile(bytes);
				await handle.sync();
			} finally {
				await handle.close();
			}
			await rename(beside, target);
		} catch (error) {
			// best effort: the write's error is the one reported
			await unlink(beside).catch(() => {});
			throw error;
		}
		await dir.sync();
	} finally {
		await dir.close();
	}
};

// closes a file whose handle was collected open, quietly: the registry holds the Node handle,
// so Node never closes one itself on collection, which it warns of
const open_files = new FinalizationRegistry<FileHandle>((handle) => {
	handle.close().catch(() => {});
});

/** The bytes `read_all` asks for at a time past the size a file reported. */
const READ_ALL_STEP = 64 * 1024;

const to_closed_error = (path: string): FsError =>
	new FsError('io_error', path, { cause: new Error(`${path} is closed`) });

/**
 * A queue that runs one op at a time, in the order they're given, for one open file: the runtime's
 * builtin ends each op before its call returns, where Node's overlap, so writes would interleave
 * and reads take the file out of order. An op that fails rejects its own promise, and the next runs.
 */
const create_op_queue = (): (<T>(op: () => Promise<T>) => Promise<T>) => {
	let last: Promise<unknown> = Promise.resolve();
	return (op) => {
		const result = last.then(op);
		// settles with nothing, so the queue doesn't keep an op's result
		last = result.then(
			() => {},
			() => {}
		);
		return result;
	};
};

class NodeFsReadFile implements FsReadFile {
	readonly path: string;
	// `null` from the call of `close`, so an op called after it is refused, while the ones called
	// before it hold the handle and run first
	#handle: FileHandle | null;
	readonly #enqueue = create_op_queue();
	// the bytes read so far, where the next read starts, which `read_all` checks the size past
	#position = 0;

	constructor(key: symbol, path: string, handle: FileHandle) {
		check_handle_key(key);
		this.path = path;
		this.#handle = handle;
		open_files.register(this, handle, this);
	}

	#open(): FileHandle {
		if (this.#handle === null) throw to_closed_error(this.path);
		return this.#handle;
	}

	async read(buffer: Uint8Array): Promise<number> {
		const handle = this.#open();
		assert_fillable(buffer);
		return this.#enqueue(async () => {
			// again, since the buffer can be detached while the read waits its turn
			const view = assert_fillable(buffer);
			try {
				const { bytesRead } = await handle.read(view, 0, view.byteLength, null);
				this.#position += bytesRead;
				return bytesRead;
			} catch (error) {
				throw to_fs_error(error, this.path);
			}
		});
	}

	async read_all(options?: FsReadAllOptions): Promise<Uint8Array<ArrayBuffer>> {
		const handle = this.#open();
		const max = to_max_bytes(options?.max_bytes);
		const too_large = (): FsError =>
			new FsError('io_error', this.path, {
				cause: new Error(`${this.path} holds more than ${max} bytes past where it is`)
			});
		return this.#enqueue(async () => {
			try {
				const size = (await handle.stat()).size - this.#position;
				if (size > max) throw too_large();
				const chunks: Array<Uint8Array> = [];
				let total = 0;
				for (;;) {
					// the rest the size reported, or a step once it's read (a file that grew, or a `/proc`
					// file, which reports 0), one byte past `max` at most, so a file grown past it fails
					// without being read whole
					const left = size - total;
					const chunk = new Uint8Array(
						Math.max(1, Math.min(max + 1 - total, left > 0 ? left : READ_ALL_STEP))
					);
					const { bytesRead } = await handle.read(chunk, 0, chunk.byteLength, null);
					if (bytesRead === 0) break;
					total += bytesRead;
					this.#position += bytesRead;
					if (total > max) throw too_large();
					chunks.push(chunk.subarray(0, bytesRead));
				}
				const bytes = new Uint8Array(total);
				let at = 0;
				for (const chunk of chunks) {
					bytes.set(chunk, at);
					at += chunk.byteLength;
				}
				return bytes;
			} catch (error) {
				throw to_fs_error(error, this.path);
			}
		});
	}

	async stat(): Promise<FileInfo> {
		const handle = this.#open();
		return this.#enqueue(async () => {
			try {
				return to_file_info(await handle.stat());
			} catch (error) {
				throw to_fs_error(error, this.path);
			}
		});
	}

	async close(): Promise<void> {
		const handle = this.#handle;
		// a close called before settles first, its failure its own to report
		if (handle === null) return this.#enqueue(async () => {});
		this.#handle = null;
		open_files.unregister(this);
		return this.#enqueue(async () => {
			try {
				await handle.close();
			} catch (error) {
				throw to_fs_error(error, this.path);
			}
		});
	}

	async [Symbol.asyncDispose](): Promise<void> {
		await this.close();
	}
}

class NodeFsWriteFile implements FsWriteFile {
	readonly path: string;
	// as `NodeFsReadFile`'s
	#handle: FileHandle | null;
	readonly #enqueue = create_op_queue();

	constructor(key: symbol, path: string, handle: FileHandle) {
		check_handle_key(key);
		this.path = path;
		this.#handle = handle;
		open_files.register(this, handle, this);
	}

	#open(): FileHandle {
		if (this.#handle === null) throw to_closed_error(this.path);
		return this.#handle;
	}

	async write(data: Uint8Array | string): Promise<void> {
		const handle = this.#open();
		const bytes = to_write_data(data);
		return this.#enqueue(async () => {
			try {
				// a `FileHandle`'s `writeFile` writes all of it from where the file is, never emptying it
				await handle.writeFile(bytes);
			} catch (error) {
				throw to_fs_error(error, this.path);
			}
		});
	}

	async sync(): Promise<void> {
		const handle = this.#open();
		return this.#enqueue(async () => {
			try {
				await handle.sync();
			} catch (error) {
				throw to_fs_error(error, this.path);
			}
		});
	}

	async stat(): Promise<FileInfo> {
		const handle = this.#open();
		return this.#enqueue(async () => {
			try {
				return to_file_info(await handle.stat());
			} catch (error) {
				throw to_fs_error(error, this.path);
			}
		});
	}

	async close(): Promise<void> {
		const handle = this.#handle;
		// a close called before settles first, its failure its own to report
		if (handle === null) return this.#enqueue(async () => {});
		this.#handle = null;
		open_files.unregister(this);
		return this.#enqueue(async () => {
			try {
				await handle.close();
			} catch (error) {
				throw to_fs_error(error, this.path);
			}
		});
	}

	async [Symbol.asyncDispose](): Promise<void> {
		await this.close();
	}
}

class NodeFsReadDir implements FsReadDir {
	readonly path: string;
	readonly #root: Root;

	constructor(key: symbol, real_path: string) {
		check_handle_key(key);
		this.path = real_path;
		const root = to_root(real_path);
		this.#root = root;
		// every handle class runs this constructor, so every handle is registered
		register_fs_handle(this, (path) => resolve_beneath_sync(root, path));
	}

	dir(path: string): FsReadDir {
		return create_read_dir(open_subdir(this.#root, path));
	}

	async stat(path: string, options?: FsStatOptions): Promise<FileInfo | null> {
		return stat_beneath(this.#root, path, options);
	}

	async exists(path: string): Promise<boolean> {
		return (await stat_beneath(this.#root, path)) !== null;
	}

	async read(path: string): Promise<Uint8Array<ArrayBuffer>> {
		const lexical = to_lexical_path(this.#root, path);
		try {
			const target = await confine(this.#root, path, lexical, true);
			return to_bytes(await readFile(to_op_path(target, lexical)));
		} catch (error) {
			throw to_fs_error(error, lexical.path);
		}
	}

	async read_text(path: string): Promise<string> {
		const lexical = to_lexical_path(this.#root, path);
		try {
			const target = await confine(this.#root, path, lexical, true);
			return await readFile(to_op_path(target, lexical), 'utf8');
		} catch (error) {
			throw to_fs_error(error, lexical.path);
		}
	}

	async read_if_exists(path: string): Promise<Uint8Array<ArrayBuffer> | null> {
		const lexical = to_lexical_path(this.#root, path);
		try {
			const target = await confine(this.#root, path, lexical, true, true);
			return to_bytes(await readFile(to_op_path(target, lexical)));
		} catch (error) {
			if (is_not_found(error)) return null;
			throw to_fs_error(error, lexical.path);
		}
	}

	async read_text_if_exists(path: string): Promise<string | null> {
		const lexical = to_lexical_path(this.#root, path);
		try {
			const target = await confine(this.#root, path, lexical, true, true);
			return await readFile(to_op_path(target, lexical), 'utf8');
		} catch (error) {
			if (is_not_found(error)) return null;
			throw to_fs_error(error, lexical.path);
		}
	}

	async open_read(path: string, options?: FsOpenReadOptions): Promise<FsReadFile> {
		const lexical = to_lexical_path(this.#root, path);
		// a trailing `/` follows a final symlink, as in the kernel, so the walk confines it
		const follow = (options?.follow ?? true) || lexical.dir;
		try {
			const target = to_op_path(await confine(this.#root, path, lexical, follow), lexical);
			const flags = O_RDONLY | (follow ? 0 : O_NOFOLLOW);
			const handle = await open_regular(target, flags, 0, lexical.path);
			return Object.freeze(new NodeFsReadFile(HANDLE_KEY, lexical.path, handle));
		} catch (error) {
			throw to_fs_error(error, lexical.path);
		}
	}

	async *list(path = ''): AsyncIterable<DirEntry> {
		const lexical = to_lexical_path(this.#root, path);
		const listed: Array<DirEntry> = [];
		// the least name that isn't UTF-8, in byte order, which fails the listing
		let invalid: Buffer | null = null;
		try {
			// names read as bytes, so one that isn't UTF-8 is refused rather than listed as a
			// lossy name that reaches a different entry, or none (Node's types omit `'buffer'`)
			const entries: Dir = await opendir(await confine(this.#root, path, lexical, true), {
				encoding: 'buffer' as BufferEncoding
			});
			for await (const entry of entries as AsyncIterable<Dirent<Buffer>>) {
				const bytes = entry.name;
				let name: string;
				try {
					name = utf8_decoder.decode(bytes);
				} catch {
					if (invalid === null || compare_bytes(bytes, invalid) < 0) invalid = bytes;
					continue;
				}
				listed.push({ name, kind: to_file_kind(entry) });
			}
		} catch (error) {
			throw to_fs_error(error, lexical.path);
		}
		// throws, so a listing holding a name that isn't UTF-8 fails before any entry is yielded
		if (invalid !== null) decode_name(invalid, lexical.path, 'holds an entry named');
		// by code point, the order of the names' bytes, which the native op sorts in
		listed.sort((a, b) => compare_code_points(a.name, b.name));
		for (let i = 0; i < listed.length; i++) yield listed[i]!;
	}

	async read_link(path: string): Promise<string> {
		const lexical = to_lexical_path(this.#root, path);
		try {
			// the final link is read, not followed; with a trailing `/` the kernel follows it,
			// so the walk does, and what it reaches is a directory, no symlink to read
			const target = await confine(this.#root, path, lexical, lexical.dir, true);
			const bytes = await readlink(to_op_path(target, lexical), { encoding: 'buffer' });
			return decode_name(bytes, lexical.path, 'is a symlink to');
		} catch (error) {
			throw to_fs_error(error, lexical.path);
		}
	}

	stat_sync(path: string, options?: FsStatOptions): FileInfo | null {
		return stat_sync_beneath(this.#root, path, options);
	}

	exists_sync(path: string): boolean {
		return stat_sync_beneath(this.#root, path) !== null;
	}

	read_text_sync(path: string): string {
		const lexical = to_lexical_path(this.#root, path);
		try {
			const target = confine_sync(this.#root, path, lexical, true);
			const fd = openSync(to_op_path(target, lexical), 'r');
			try {
				// the most `readFile` reads, which `readFileSync` doesn't check first, reading
				// gigabytes before the string's limit refuses them, or running out of memory
				if (fstatSync(fd).size > MAX_READ_BYTES) throw new FsError('io_error', lexical.path);
				return readFileSync(fd, 'utf8');
			} finally {
				closeSync(fd);
			}
		} catch (error) {
			throw to_fs_error(error, lexical.path);
		}
	}
}

// opens a subdirectory of `root` synchronously, the narrowing `dir` does
const open_subdir = (root: Root, path: string): string => {
	const lexical = to_lexical_path(root, path);
	try {
		const real_path = confine_sync(root, path, lexical, true);
		const s = statSync(real_path, { throwIfNoEntry: false });
		if (s === undefined) {
			throw new FsError(to_missing_kind_sync(root, real_path, false), lexical.path);
		}
		if (!s.isDirectory()) throw new FsError('not_a_directory', lexical.path);
		return real_path;
	} catch (error) {
		throw to_fs_error(error, lexical.path);
	}
};

// the write ops keep their own private root, so they can't be called on a read-only handle
class NodeFsDir extends NodeFsReadDir implements FsDir {
	readonly #root: Root;

	constructor(key: symbol, real_path: string) {
		super(key, real_path);
		this.#root = to_root(real_path);
	}

	override dir(path: string): FsDir {
		return create_dir(open_subdir(this.#root, path));
	}

	readonly(): FsReadDir {
		return create_read_dir(this.#root.path);
	}

	write(
		path: string,
		data: Uint8Array | string,
		options: FsWriteOptions & { create_new: true; atomic?: false }
	): Promise<'created' | 'exists'>;
	write(
		path: string,
		data: Uint8Array | string,
		options?: FsWriteOptions & { create_new?: false }
	): Promise<void>;
	write(
		path: string,
		data: Uint8Array | string,
		options?: FsWriteOptions
	): Promise<'created' | 'exists' | void>;
	async write(
		path: string,
		data: Uint8Array | string,
		options?: FsWriteOptions
	): Promise<'created' | 'exists' | void> {
		const lexical = to_lexical_path(this.#root, path);
		const bytes = to_write_data(data);
		const create_new = options?.create_new ?? false;
		if (create_new && options?.atomic) {
			throw new TypeError('fs write takes create_new or atomic, not both');
		}
		const requested_mode = options?.mode;
		const mode = requested_mode === undefined ? undefined : to_create_mode(requested_mode, 'write');
		if (options?.atomic) {
			try {
				await write_atomic(this.#root, path, lexical, bytes, mode);
			} catch (error) {
				throw to_fs_error(error, lexical.path);
			}
			return;
		}
		try {
			// a final symlink isn't followed where the kernel's `open` won't follow it: with
			// `create_new`, so any entry there is `'exists'`, and before a trailing `/`, which makes
			// a creating open `EISDIR` whatever the name holds
			const follow = !create_new && !lexical.dir;
			const target = await confine(this.#root, path, lexical, follow);
			await writeFile(to_op_path(target, lexical), bytes, {
				flag: create_new ? 'wx' : 'w',
				mode
			});
		} catch (error) {
			if (create_new && code_of(error) === 'EEXIST') return 'exists';
			throw to_fs_error(error, lexical.path);
		}
		if (create_new) return 'created';
	}

	async open_write(path: string, options?: FsOpenWriteOptions): Promise<FsWriteFile> {
		const lexical = to_lexical_path(this.#root, path);
		const created = to_create_flags(options?.create);
		const kept = options?.append ? O_APPEND : O_TRUNC;
		const requested_mode = options?.mode;
		const mode =
			requested_mode === undefined ? 0o666 : to_create_mode(requested_mode, 'open_write');
		// a trailing `/` follows a final symlink whatever `follow` is, but in a creating open, which
		// the kernel refuses with `EISDIR` before following it; `'new'` never follows one, as
		// `O_EXCL` doesn't
		const follow = lexical.dir
			? (created & O_CREAT) === 0
			: (options?.follow ?? true) && (created & O_EXCL) === 0;
		try {
			const target = to_op_path(await confine(this.#root, path, lexical, follow), lexical);
			const flags = O_WRONLY | created | kept | (follow ? 0 : O_NOFOLLOW);
			const handle = await open_regular(target, flags, mode, lexical.path);
			return Object.freeze(new NodeFsWriteFile(HANDLE_KEY, lexical.path, handle));
		} catch (error) {
			throw to_fs_error(error, lexical.path);
		}
	}

	async mkdir(path: string, options?: FsMkdirOptions): Promise<void> {
		const lexical = to_lexical_path(this.#root, path);
		const requested_mode = options?.mode;
		const mode = requested_mode === undefined ? undefined : to_create_mode(requested_mode, 'mkdir');
		try {
			await mkdir(await confine(this.#root, path, lexical, true), {
				recursive: !!options?.recursive,
				mode
			});
		} catch (error) {
			if (options?.exists_ok && code_of(error) === 'EEXIST') {
				// only an existing directory is ok, which costs a `stat` on this path alone
				const s = await stat_beneath(this.#root, path);
				if (s?.kind === 'directory') return;
			}
			throw to_fs_error(error, lexical.path);
		}
	}

	async remove(path: string, options?: FsRemoveOptions): Promise<void> {
		const lexical = to_lexical_path(this.#root, path);
		if (lexical.path === this.#root.path) throw to_root_error(lexical, 'removed');
		try {
			const target = await confine(this.#root, path, lexical, false);
			// a trailing `/` removes only a directory, never a symlink, as `rmdir` and `unlink` do
			if (lexical.dir && !(await lstat(target)).isDirectory()) {
				throw new FsError('not_a_directory', lexical.path);
			}
			if (options?.recursive) {
				await rm(target, { recursive: true });
			} else {
				try {
					await unlink(target);
				} catch (error) {
					// Linux's `unlink` refuses a directory with `EISDIR`, other systems with `EPERM`
					const code = code_of(error);
					if (code !== 'EISDIR' && code !== 'EPERM') throw error;
					if ((await lstat(target)).isDirectory()) await rmdir(target);
					else throw error;
				}
			}
		} catch (error) {
			if (options?.missing_ok && is_not_found(error)) return;
			throw to_fs_error(error, lexical.path);
		}
	}

	async rename(from: string, to: string): Promise<void> {
		const from_lexical = to_lexical_path(this.#root, from);
		const to_lexical = to_lexical_path(this.#root, to);
		if (from_lexical.path === this.#root.path) throw to_root_error(from_lexical, 'renamed');
		if (to_lexical.path === this.#root.path) throw to_root_error(to_lexical, 'replaced');
		const source = await confine_end(this.#root, from, from_lexical, false);
		let target: string;
		try {
			target = await confine(this.#root, to, to_lexical, false);
		} catch (error) {
			// the source's way is taken first, as the runtime's builtin and `rename` take it, so a
			// source whose parent is refused is the failure, whatever the destination's
			throw (
				(await to_parent_error(source, from_lexical, to_lexical)) ??
				(await to_destination_error(error, this.#root, from, source, from_lexical, to_lexical))
			);
		}
		try {
			// a trailing `/` on either end makes the kernel require a directory, never a symlink
			await rename(to_op_path(source, from_lexical), to_op_path(target, to_lexical));
		} catch (error) {
			throw await to_two_path_error(error, this.#root, from, source, from_lexical, to_lexical);
		}
	}

	async copy(from: string, to: string, options?: FsCopyOptions): Promise<void> {
		const from_lexical = to_lexical_path(this.#root, from);
		const to_lexical = to_lexical_path(this.#root, to);
		const recursive = !!options?.recursive;
		const source = await confine_end(this.#root, from, from_lexical, true);
		const source_path = to_op_path(source, from_lexical);
		// the source is read before the destination is confined, so a source that's refused is the
		// failure, whatever the destination's, the order of the runtime's builtin and the syscalls
		let found: Stats | null;
		try {
			found = await stat(source_path).catch(async (error: unknown) => {
				// a dangling symlink, which a recursive copy copies as the link
				if (
					recursive &&
					code_of(error) === 'ENOENT' &&
					(await lstat(source_path)).isSymbolicLink()
				) {
					return null;
				}
				throw error;
			});
			// refused before anything touches `to`: `copyFile` opens it, made or emptied, before it
			// reads the source, and removes it when the read fails, which for a directory took the
			// file at `to`, or the one a symlink there leads to, and made a dangling link's target;
			// and a FIFO it would wait on, as a device it would copy
			if (!recursive && found?.isDirectory()) {
				throw to_refusal('EISDIR', `${source_path} is a directory, copied only with recursive`);
			}
			if (!recursive && found?.isFile() === false) {
				throw to_refusal(undefined, `${source_path} isn't a regular file`);
			}
		} catch (error) {
			throw await to_two_path_error(error, this.#root, from, source, from_lexical, to_lexical);
		}
		let target: string;
		try {
			// a dangling link is copied as the link, over a symlink at `to`, never through it, but
			// a `/` after `to` follows a final symlink, as for any path a `/` follows; without
			// `recursive`, the creating open of a name a `/` follows is `EISDIR` once the way to it
			// resolves, before a final symlink is followed, as the kernel orders it
			const follow = recursive ? found !== null || to_lexical.dir : !to_lexical.dir;
			target = await confine(this.#root, to, to_lexical, follow);
		} catch (error) {
			throw await to_destination_error(error, this.#root, from, source, from_lexical, to_lexical);
		}
		try {
			const target_path = to_op_path(target, to_lexical);
			if (recursive) {
				await copy_tree(source, found, target, target_path);
			} else if (found !== null) {
				// what's there, or `null` for nothing the `stat` finds, its failure left to `copyFile`,
				// which fails as the runtime's open does, and nothing read for a name a `/` follows,
				// whose creating open is `EISDIR` before a final symlink there is followed
				const there = to_lexical.dir ? null : await stat(target_path).catch(() => null);
				if (there?.isDirectory()) {
					throw to_refusal('EISDIR', `${target_path} is a directory, which a file can't replace`);
				}
				await copy_file(source_path, found, target_path, there);
			}
		} catch (error) {
			throw await to_two_path_error(error, this.#root, from, source, from_lexical, to_lexical);
		}
	}

	async set_times(path: string, times: FsTimes, options?: FsStatOptions): Promise<void> {
		const lexical = to_lexical_path(this.#root, path);
		// each read once, so a getter can't answer the check and the op differently
		const mtime_ms = to_time_ms(times.mtime_ms, 'mtime_ms');
		const atime = times.atime_ms;
		const atime_ms = atime === undefined ? mtime_ms : to_time_ms(atime, 'atime_ms');
		// a trailing `/` follows a final symlink, as in the kernel
		const follow = (options?.follow ?? true) || lexical.dir;
		try {
			const target = to_op_path(await confine(this.#root, path, lexical, follow, true), lexical);
			await (follow ? utimes : lutimes)(
				target,
				to_unix_seconds(atime_ms),
				to_unix_seconds(mtime_ms)
			);
		} catch (error) {
			throw to_fs_error(error, lexical.path);
		}
	}

	async set_mode(path: string, mode: number): Promise<void> {
		const lexical = to_lexical_path(this.#root, path);
		const checked_mode = to_permission_mode(mode);
		try {
			const target = await confine(this.#root, path, lexical, true, true);
			await chmod(to_op_path(target, lexical), checked_mode);
		} catch (error) {
			throw to_fs_error(error, lexical.path);
		}
	}

	async sync(): Promise<void> {
		const lexical = to_lexical_path(this.#root, '.');
		try {
			const target = to_op_path(await confine(this.#root, '.', lexical, true, true), lexical);
			// `O_DIRECTORY`, so a file in the directory's place is `not_a_directory`, as on the runtime
			const file = await open(target, O_RDONLY | O_DIRECTORY);
			try {
				await file.sync();
			} finally {
				await file.close();
			}
		} catch (error) {
			throw to_fs_error(error, lexical.path);
		}
	}

	async symlink(path: string, target: string): Promise<'created' | 'exists'> {
		const lexical = to_lexical_path(this.#root, path);
		assert_link_target(target);
		// the kernel reads a trailing `/` as a directory to follow, never a name to create
		if (lexical.dir) throw new TypeError(`fs.symlink takes a path with no trailing \`/\`: ${path}`);
		try {
			// the parent is confined and the final component never followed, so whatever is
			// there, a dangling link included, makes the kernel's `EEXIST`, the only check
			await symlink(target, await confine(this.#root, path, lexical, false));
		} catch (error) {
			if (code_of(error) === 'EEXIST') return 'exists';
			throw to_fs_error(error, lexical.path);
		}
		return 'created';
	}
}

// confines one end of a two-path op, its errors naming that end
const confine_end = async (
	root: Root,
	requested: string,
	lexical: LexicalPath,
	follow: boolean
): Promise<string> => {
	try {
		return await confine(root, requested, lexical, follow);
	} catch (error) {
		throw to_fs_error(error, lexical.path);
	}
};

/**
 * Whether a two-path op's source is there, read beneath the handle as the runtime's builtin reads
 * it: `source`, its confined path, as it is, but a path a `/` follows confined again with its
 * final symlink followed, since the `/` follows it, so a link out of the handle, or one that
 * loops, is not there, and nothing outside the handle is read to tell.
 */
const is_source_there = async (
	root: Root,
	from: string,
	source: string,
	from_lexical: LexicalPath
): Promise<boolean> => {
	try {
		const path = from_lexical.dir
			? to_op_path(await confine(root, from, from_lexical, true), from_lexical)
			: source;
		await lstat(path);
		return true;
	} catch {
		return false;
	}
};

/**
 * Classifies a two-path op's failure. A missing entry or a non-directory could be
 * either end's, so on those alone this checks whether the source is there,
 * and names the source when it isn't, else the destination.
 */
const to_two_path_error = async (
	error: unknown,
	root: Root,
	from: string,
	source: string,
	from_lexical: LexicalPath,
	to_lexical: LexicalPath
): Promise<FsError> => {
	const code = code_of(error);
	let path = from_lexical.path;
	if (code === 'ENOENT' || code === 'ENOTDIR') {
		if (await is_source_there(root, from, source, from_lexical)) path = to_lexical.path;
	}
	return new FsError(to_kind(code), path, {
		cause: new Error(`${from_lexical.path} -> ${to_lexical.path}`, { cause: error })
	});
};

/**
 * Classifies the failure of a two-path op's destination's confinement as `to_two_path_error`
 * classifies the op's: a missing entry or a non-directory names the source when it isn't there,
 * as either end's could be; every other kind, `outside_root` among them, the destination.
 */
const to_destination_error = async (
	error: unknown,
	root: Root,
	from: string,
	source: string,
	from_lexical: LexicalPath,
	to_lexical: LexicalPath
): Promise<FsError> => {
	const failure = to_fs_error(error, to_lexical.path);
	if (failure.kind !== 'not_found' && failure.kind !== 'not_a_directory') return failure;
	if (await is_source_there(root, from, source, from_lexical)) return failure;
	return new FsError(failure.kind, from_lexical.path, {
		cause: new Error(`${from_lexical.path} -> ${to_lexical.path}`, { cause: failure })
	});
};

/**
 * The failure of the directory `source`, a confined path that may be missing, lies in, when
 * it isn't one: what `rename` meets before it looks at the destination.
 * @returns the failure naming the source, or `null` when its directory is there
 */
const to_parent_error = async (
	source: string,
	from_lexical: LexicalPath,
	to_lexical: LexicalPath
): Promise<FsError | null> => {
	try {
		if ((await stat(dirname(source))).isDirectory()) return null;
		throw to_refusal('ENOTDIR', `${dirname(source)} isn't a directory`);
	} catch (error) {
		return new FsError(to_kind(code_of(error)), from_lexical.path, {
			cause: new Error(`${from_lexical.path} -> ${to_lexical.path}`, { cause: error })
		});
	}
};

class NodeFsTempDir extends NodeFsDir implements AsyncDisposable {
	readonly #path: string;

	constructor(key: symbol, real_path: string) {
		super(key, real_path);
		this.#path = real_path;
	}

	async [Symbol.asyncDispose](): Promise<void> {
		try {
			await rm(this.#path, { recursive: true, force: true });
		} catch (error) {
			throw to_fs_error(error, this.#path);
		}
	}
}

// null-prototype, so a polluted `Object.prototype.then` can't make `await` adopt a forged value,
// the subclasses through this base, and frozen with their methods, so one holder of a handle
// can't patch the ops another holder calls or leave a value on one
Object.setPrototypeOf(NodeFsReadDir.prototype, null);
Object.setPrototypeOf(NodeFsReadFile.prototype, null);
Object.setPrototypeOf(NodeFsWriteFile.prototype, null);
for (const handle_class of [
	NodeFsReadDir,
	NodeFsDir,
	NodeFsTempDir,
	NodeFsReadFile,
	NodeFsWriteFile
]) {
	freeze_methods(handle_class.prototype);
	Object.freeze(handle_class);
}

const create_read_dir = (real_path: string): FsReadDir =>
	Object.freeze(new NodeFsReadDir(HANDLE_KEY, real_path));

const create_dir = (real_path: string): FsDir =>
	Object.freeze(new NodeFsDir(HANDLE_KEY, real_path));

/**
 * The fs host module's root handle. Import it where authority enters
 * (a task, a script, an entry module) and hand narrower handles down.
 */
export const fs: Fs = freeze_methods(
	// frozen with its functions and null-prototype, as the handles are, so awaiting `fs` adopts no
	// polluted `then`
	create_record<Fs>({
		project: create_dir(to_checked_cwd()),
		open_dir: async (path: string): Promise<FsDir> => {
			assert_path_string(path);
			if (!isAbsolute(path)) throw new TypeError(`fs.open_dir takes an absolute path: ${path}`);
			try {
				const real_path = await realpath_text(path);
				if (!(await stat(real_path)).isDirectory()) throw new FsError('not_a_directory', path);
				return create_dir(real_path);
			} catch (error) {
				throw to_fs_error(error, path);
			}
		},
		real_path: async (path: string): Promise<string> => {
			assert_path_string(path);
			if (!isAbsolute(path)) throw new TypeError(`fs.real_path takes an absolute path: ${path}`);
			try {
				return await realpath_text(path);
			} catch (error) {
				throw to_fs_error(error, path);
			}
		},
		temp_dir: async (prefix = 'gro-'): Promise<FsDir & AsyncDisposable> => {
			// a string, so no `includes` or `toString` of the caller's runs between the checks and the name
			if (typeof prefix !== 'string') throw new TypeError('fs.temp_dir takes a string prefix');
			assert_path_string(prefix);
			if (prefix.includes('/')) throw new TypeError(`fs.temp_dir takes a name prefix: ${prefix}`);
			// concatenated, not joined, so a prefix of `..` names `..XXXXXX`, never the parent
			const template = tmpdir() + '/' + prefix;
			try {
				const real_path = await realpath_text(await mkdtemp(template));
				return Object.freeze(new NodeFsTempDir(HANDLE_KEY, real_path));
			} catch (error) {
				throw to_fs_error(error, template);
			}
		}
	})
);
