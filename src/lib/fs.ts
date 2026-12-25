/**
 * The fs host module: filesystem access through directory handles.
 *
 * A handle, an `FsDir` or a read-only `FsReadDir`, is on one directory, and its ops take paths
 * beneath it, the shape of cap-std and WASI preopens. `fs.project` is the project directory,
 * `fs.open_dir` opens any other, and `fs.temp_dir` makes a fresh one. The import is the capability:
 * import `fs` where authority enters, and hand narrower handles (`dir.dir('sub')`,
 * `dir.readonly()`) down the call graph.
 *
 * The ops of a handle read a path by the same rules:
 *
 * - It's relative and `/`-separated. An absolute path, or one whose `..` segments climb above the
 *   handle, is `outside_root`.
 * - Its `..` segments resolve by its text, before any symlink, so `link/..` is the handle's own
 *   directory whatever `link` points at.
 * - A symlink is followed only beneath the handle. An absolute target, or one that climbs above the
 *   handle, is `outside_root`, even when it would land back inside.
 * - A trailing `/` means a directory: `stat('a.txt/')` is `not_a_directory`, and an op that makes a
 *   file, such as `write('new.txt/')`, is `is_a_directory`.
 * - A path that isn't a well-formed string, or holds a NUL byte, is a `TypeError`.
 *
 * A handle is bound to its directory's path, not to the directory. Once that's moved or removed, an
 * op finds nothing there (`not_found`), refuses a file (`not_a_directory`) or a symlink
 * (`outside_root`) in its place, and acts on a new directory at the path. On gro, handles in a root
 * of the run that is itself moved stay with it.
 *
 * A failed op throws an `FsError` (`fs_error.ts`) whose `kind` says why. A failure an op expects
 * returns a value instead, as each op says, and any other still throws, so a permission error is
 * never mistaken for a missing file. The `@throws` lines give the kinds an op has reasons of its
 * own for. Most ops can also throw `not_found`, `not_a_directory` for a path through a file,
 * `outside_root`, `permission_denied`, `io_error`, `no_space` when they write, and on gro
 * `not_granted`.
 *
 * This is the Node implementation, and on gro the import is a builtin module with the same members.
 * Here confinement is a check, then an open, so a symlink swapped in between escapes: it's a
 * guardrail against mistakes, not a boundary. The rest is in `src/docs/fs.md`.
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
import { UnfollowedTarget, copy_file, copy_tree } from './internal/fs_copy.ts';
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

/** The most bytes a whole-file read reads, `readFile`'s limit, as on gro. */
const MAX_READ_BYTES = 2 ** 31 - 1;

// TODO: `FsFile` and `dir.open(path)`, a file open to read and write, extending `FsReadFile` and
// `FsWriteFile`, once a caller needs one

/**
 * The kind of a filesystem entry. A FIFO, a socket, or a device is `'other'`. `stat` with `follow`
 * (the default) never returns `'symlink'`; `stat` without it and `list` do.
 */
export type FileKind = 'file' | 'directory' | 'symlink' | 'other';

export interface FileInfo {
	kind: FileKind;
	/** In bytes. */
	size: number;
	/** Last modification time in milliseconds since the epoch. */
	mtime_ms: number;
	/**
	 * The permission bits, like `0o644`, with any setuid, setgid, and sticky bits, and without the
	 * file type.
	 */
	mode: number;
	/** The count of hard links, so a check can refuse a file that another name could change. */
	nlink: number;
}

/** One entry of a directory listing, its kind read without following a symlink. */
export interface DirEntry {
	name: string;
	kind: FileKind;
}

export interface FsStatOptions {
	/**
	 * Whether a final symlink is followed to its target. One named with a trailing `/` is followed
	 * either way.
	 * @default true
	 */
	follow?: boolean;
}

/**
 * The times `set_times` gives an entry, in milliseconds since the epoch, each a finite number from
 * `0` to `8.64e15`, the latest a `Date` holds, else a `TypeError`.
 *
 * What `stat` reads back can differ. The filesystem may clamp a time beyond its own range, and on
 * Node an integer before 2242 can come back up to a microsecond off (`src/docs/fs.md` §The Node
 * implementation's gaps).
 */
export interface FsTimes {
	mtime_ms: number;
	/**
	 * The last access time.
	 * @default mtime_ms
	 */
	atime_ms?: number;
}

export interface FsWriteOptions {
	/**
	 * Only create the file. An entry already at the path, a dangling symlink included, is left as it
	 * is, and `write` returns `'exists'`.
	 */
	create_new?: boolean;
	/**
	 * Replace the file whole or not at all: a fresh file beside it is written, flushed to storage,
	 * and renamed over it, then the directory is flushed. A reader, and the file after a crash, sees
	 * the old contents or the new, never part of either.
	 *
	 * Without `mode` the new file keeps the permission bits of the one it replaces. It's the
	 * process's own, with none of the old one's ACLs or extended attributes, and a hard link's other
	 * names keep the old contents.
	 *
	 * A final symlink is refused with `io_error`, neither followed nor replaced, as is a FIFO, a
	 * socket, or a device. With `create_new`, it's a `TypeError`. On gro, in the run's box, a file at
	 * the project's top level fails with `permission_denied`, since the box makes no entry there.
	 */
	atomic?: boolean;
	/**
	 * The permission bits of a file the write creates, less the umask. A file already there keeps its
	 * own, unless `atomic` replaces it. An integer from `0` to `0o7777`, masked to `0o777`, else a
	 * `TypeError`.
	 * @default 0o666
	 */
	mode?: number;
	/**
	 * Whether a final symlink is followed to its target, confined as any path is. Without it, one is
	 * refused with `io_error`, so a write never replaces what a file its path doesn't name holds. A
	 * symlink earlier in the path is followed either way. `create_new` and `atomic` never follow
	 * one, whatever this says.
	 * @default false
	 */
	follow?: boolean;
}

export interface FsMkdirOptions {
	/** Create missing parents too; an existing directory is then not an error. */
	recursive?: boolean;
	/** Return normally when the directory exists. An existing non-directory still throws. */
	exists_ok?: boolean;
	/**
	 * The permission bits of each directory the call makes, less the umask. One already there keeps
	 * its own. An integer from `0` to `0o7777`, masked to `0o777`, else a `TypeError`.
	 * @default 0o777
	 */
	mode?: number;
}

export interface FsRemoveOptions {
	/**
	 * Remove a directory and everything in it. Without it, a directory that holds entries is
	 * `not_empty`.
	 */
	recursive?: boolean;
	/** Return normally when nothing is at the path. */
	missing_ok?: boolean;
}

export interface FsCopyOptions {
	/**
	 * Copy a directory and everything in it, merging into a directory at `to`. The missing parents of
	 * `to` are made, with `mkdir`'s default bits. A file at `from` is copied as without `recursive`.
	 *
	 * A symlink in the tree is copied as the link, its target as stored, and so is a dangling one at
	 * `from`. In the tree, a file replaces anything but a directory, a symlink replaces only a
	 * symlink, and a directory merges only into a directory. Anything else in the way fails the copy
	 * with `io_error` or `already_exists`. A FIFO, a socket, or a device in the tree fails it with
	 * `io_error`. A copy that fails partway leaves what it copied. A directory it made and was still
	 * filling has its owner's bits, and none for anyone else that its source lacks.
	 */
	recursive?: boolean;
	/**
	 * Whether a final symlink at `to` is followed to its target, confined as any path is. Without it,
	 * one is refused with `io_error`, so a copy never writes over or into what `to` doesn't name. One
	 * at `from` is followed either way, and so is one at a `to` with a trailing `/` under
	 * `recursive`. A dangling symlink at `from`, copied as the link under `recursive`, replaces one
	 * at `to` either way.
	 * @default false
	 */
	follow?: boolean;
}

export interface FsOpenReadOptions {
	/**
	 * Whether a final symlink is followed to its target, confined as any path is. `false` refuses one
	 * with `io_error`, so the file opened is the entry the path names. A path with a trailing `/`
	 * opens nothing either way, and its error can be another kind.
	 * @default true
	 */
	follow?: boolean;
}

export interface FsOpenWriteOptions {
	/**
	 * Whether the open makes the file: `true` when nothing is there, `false` never, so a missing file
	 * is `not_found`, and `'new'` always, so any entry there is `already_exists`, a symlink never
	 * followed.
	 * @default true
	 */
	create?: boolean | 'new';
	/**
	 * Keep what the file holds and land each write at its end. Without it, the file is emptied
	 * as it opens.
	 */
	append?: boolean;
	/**
	 * The permission bits of a file the open makes, less the umask. A file already there keeps its
	 * own. An integer from `0` to `0o7777`, masked to `0o777`, else a `TypeError`.
	 * @default 0o666
	 */
	mode?: number;
	/**
	 * Whether a final symlink is followed to its target, confined as any path is. Without it, one is
	 * refused with `io_error`, so the open never empties a file the path doesn't name. A symlink
	 * earlier in the path is followed either way. A path with a trailing `/` opens nothing either
	 * way, and its error can be another kind.
	 * @default false
	 */
	follow?: boolean;
}

export interface FsReadAllOptions {
	/**
	 * The most bytes read, an integer from `0` to `2 ** 31 - 1`, else a `TypeError`. A file holding
	 * more past where it is fails with `io_error`, before a byte is read when its size says so.
	 * @default 2 ** 31 - 1
	 */
	max_bytes?: number;
}

/**
 * A regular file open to read, from `FsReadDir.open_read`. It stays on the file it opened, even
 * once that's renamed or removed. Close it, with `await using` or `close`.
 *
 * Calls run in the order they're made, awaited or not, and each read starts where the last ended.
 * After `close` is called, every other method is `io_error`.
 */
export interface FsReadFile {
	/** The absolute path the file was opened by, for display. */
	readonly path: string;
	/**
	 * Reads the next bytes into `buffer`, by one read of the kernel's, which can return fewer than
	 * fit before the file's end.
	 * @returns how many bytes it read, `0` at the file's end or for an empty buffer
	 * @throws `TypeError` - for a view of a detached, shared, or resizable buffer
	 */
	read(buffer: Uint8Array): Promise<number>;
	/** Reads the rest of the file, from where it is to its end. */
	read_all(options?: FsReadAllOptions): Promise<Uint8Array<ArrayBuffer>>;
	/** The info of the file that's open, whatever its path names now. */
	stat(): Promise<FileInfo>;
	/**
	 * Closes the file, after the calls made before it. Closing again does nothing. A failure the
	 * close reports rejects with `FsError` on Node and is dropped on gro.
	 */
	close(): Promise<void>;
	[Symbol.asyncDispose](): Promise<void>;
}

/**
 * A regular file open to write, from `FsDir.open_write`. It stays on the file it opened, even once
 * that's renamed or removed. Close it, with `await using` or `close`.
 *
 * Calls run in the order they're made, awaited or not, and each write lands after the last, or at
 * the file's end when it was opened to append. After `close` is called, every other method is
 * `io_error`.
 */
export interface FsWriteFile {
	/** The absolute path the file was opened by, for display. */
	readonly path: string;
	/**
	 * Writes all of `data`, a string as UTF-8. Bytes are copied at the call, so the caller can reuse
	 * them at once. A write that fails partway may leave part written.
	 * @throws `TypeError` - for a view of a detached buffer
	 * @throws `FsError` - `no_space` when the filesystem has no room
	 */
	write(data: Uint8Array | string): Promise<void>;
	/**
	 * Flushes what was written, and the file's metadata, to storage (`fsync`),
	 * so it outlasts a crash. A new file's name outlasts one only once its directory is
	 * synced too (`FsDir.sync`).
	 */
	sync(): Promise<void>;
	/** The info of the file that's open, whatever its path names now. */
	stat(): Promise<FileInfo>;
	/**
	 * Closes the file, after the calls made before it. Closing again does nothing. A failure the
	 * close reports rejects with `FsError` on Node and is dropped on gro, so `sync` first what must
	 * be durable.
	 */
	close(): Promise<void>;
	[Symbol.asyncDispose](): Promise<void>;
}

/** A read-only handle on a directory. Every path is relative to it. */
export interface FsReadDir {
	/**
	 * The directory's absolute real path, for display and as a spawned process's cwd.
	 * It carries no authority: ops take relative paths on the handle.
	 */
	readonly path: string;
	/**
	 * Narrows to a subdirectory, a symlink to one followed.
	 * @throws `FsError` - `not_found` when nothing is there, `not_a_directory` for a file
	 */
	dir(path: string): FsReadDir;
	/**
	 * @returns the entry's info, or `null` when nothing is at `path` or a symlink it follows dangles
	 * (a path through a file throws `not_a_directory`)
	 */
	stat(path: string, options?: FsStatOptions): Promise<FileInfo | null>;
	/**
	 * Whether an entry is at `path`, following a final symlink, so `false` for a dangling one. It
	 * throws where `stat` does.
	 */
	exists(path: string): Promise<boolean>;
	/**
	 * Reads a file whole. A FIFO or a device is `io_error` on gro, and on Node it's read, which can
	 * wait or go on with no end.
	 * @returns the file's bytes, in an `ArrayBuffer` that holds nothing else
	 * @throws `FsError` - `is_a_directory` for a directory, and `io_error` for a file longer than
	 * `2 ** 31 - 1` bytes, which `open_read` reads in parts
	 */
	read(path: string): Promise<Uint8Array<ArrayBuffer>>;
	/** Reads a file as UTF-8. A malformed sequence decodes to U+FFFD, and a BOM is kept. */
	read_text(path: string): Promise<string>;
	/**
	 * @returns the file's bytes as `read` returns them, or `null` when nothing is at `path` or a
	 * symlink it follows dangles
	 */
	read_if_exists(path: string): Promise<Uint8Array<ArrayBuffer> | null>;
	/**
	 * @returns the file's text as `read_text` returns it, or `null` when nothing is at `path` or a
	 * symlink it follows dangles
	 */
	read_text_if_exists(path: string): Promise<string | null>;
	/**
	 * Opens a regular file to read, held open until it's closed. A check and the read after it are
	 * then of one file, whatever takes its name in between, and one too large to hold at once can be
	 * read in parts.
	 * @throws `FsError` - `not_found`, `is_a_directory` for a directory, and `io_error` for a FIFO, a
	 * socket, or a device, never waited on
	 */
	open_read(path: string, options?: FsOpenReadOptions): Promise<FsReadFile>;
	/**
	 * Lists a directory's entries sorted by name, in the order of the names' UTF-8 bytes, which is
	 * code point order, so a listing is in one order on every filesystem.
	 *
	 * The first `next()` reads the whole directory, and a failure is thrown there, not by the call.
	 * An entry whose name isn't UTF-8 fails the listing with `io_error`, before any entry.
	 * @param path - the directory to list, the handle's own by default
	 */
	list(path?: string): AsyncIterable<DirEntry>;
	/**
	 * Reads a symlink's target as stored, never following the link, so the target may be absolute or
	 * lead outside the handle.
	 * @throws `FsError` - `not_found`, and `io_error` when the entry isn't a symlink or its target
	 * isn't UTF-8
	 */
	read_link(path: string): Promise<string>;
	stat_sync(path: string, options?: FsStatOptions): FileInfo | null;
	exists_sync(path: string): boolean;
	read_text_sync(path: string): string;
}

/** A read-write handle on a directory. Every path is relative to it. */
export interface FsDir extends FsReadDir {
	dir(path: string): FsDir;
	/** A handle on the same directory without the write ops, at runtime as well as in types. */
	readonly(): FsReadDir;
	/**
	 * Writes a file, making it or replacing what it holds, a string as UTF-8. A write that fails can
	 * leave the file empty or short, but for one with `atomic`.
	 *
	 * A final symlink is refused unless `follow: true`, which follows it and makes a dangling one's
	 * target. A FIFO or a device is `io_error` on gro, and on Node it's written to, which for a FIFO
	 * waits until something reads it.
	 * @returns with `create_new`, `'created'`, or `'exists'` when an entry was already there
	 * @throws `TypeError` - for a view of a detached buffer, before the file is opened
	 * @throws `FsError` - `not_found` when the parent directory is missing, `is_a_directory`,
	 * `no_space`, and `io_error` for a final symlink unless `follow: true`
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
	 * Opens a regular file to write, held open until it's closed, for writes of what can't be held at
	 * once, a `sync` of the file written, or appends. It's made as `create` says, and emptied as it
	 * opens unless `append`.
	 * @throws `FsError` - `not_found` when the parent directory is missing, or the file with
	 * `create: false`; `already_exists` with `create: 'new'`; `is_a_directory` for a directory; and
	 * `io_error` for a final symlink unless `follow: true`, and for a FIFO, a socket, or a device,
	 * never waited on
	 */
	open_write(path: string, options?: FsOpenWriteOptions): Promise<FsWriteFile>;
	/**
	 * Makes a directory.
	 * @throws `FsError` - `already_exists` for a file there, or a directory without `exists_ok` or
	 * `recursive`; `not_found` for a missing parent without `recursive`
	 */
	mkdir(path: string, options?: FsMkdirOptions): Promise<void>;
	/**
	 * Removes an entry. A final symlink is removed, not its target, and with a trailing `/` refused
	 * as `not_a_directory`.
	 * @throws `FsError` - `not_found` unless `missing_ok`, `not_empty` without `recursive`, and
	 * `io_error` for the handle's own directory (`''`), or on gro for a directory that is or holds a
	 * root of the run
	 */
	remove(path: string, options?: FsRemoveOptions): Promise<void>;
	/**
	 * Renames an entry, replacing what's at `to` as the OS does. A final symlink is moved or
	 * replaced, not followed, and with a trailing `/` refused as `not_a_directory`. Which end an
	 * error names is in `src/docs/fs.md` §Case by case.
	 * @throws `FsError` - `not_found`; `is_a_directory` for a file renamed over a directory;
	 * `not_a_directory` for a directory renamed over anything else; `not_empty`, or on some
	 * filesystems `already_exists`, for a directory renamed over one that holds entries; and
	 * `io_error` for the handle's own directory at either end, a directory moved into itself, a move
	 * to another filesystem, or on gro a directory that is or holds a root of the run
	 */
	rename(from: string, to: string): Promise<void>;
	/**
	 * Copies a file, or with `recursive` a directory tree. A final symlink at `from` is followed. One
	 * at `to` is refused with `io_error` unless `follow: true`, which writes its target in place, or
	 * makes it where the link dangles. A file at `to` is written in place. The files
	 * it writes and the directories it copies get their source's permission bits, without setuid,
	 * setgid, or sticky, but a directory already there keeps its own. Without `recursive`, a file
	 * copied onto itself is left as it is. Which end an error names is in `src/docs/fs.md` §Case by
	 * case.
	 * @throws `FsError` - `not_found`, for a missing parent of `to` too without `recursive`;
	 * `is_a_directory` without `recursive` for a directory at either end; and `io_error` for a FIFO,
	 * a socket, or a device at either end, never waited on, and with `recursive` for a file or a
	 * directory copied onto or into itself. `FsCopyOptions.recursive` has what fails a tree's copy
	 */
	copy(from: string, to: string, options?: FsCopyOptions): Promise<void>;
	/**
	 * Sets an entry's modification and access times, or with `follow: false` a final symlink's own.
	 * For the current time, pass `Date.now()`.
	 */
	set_times(path: string, times: FsTimes, options?: FsStatOptions): Promise<void>;
	/**
	 * Sets an entry's permission bits, like `0o755`, following a final symlink.
	 * @throws `TypeError` - for a mode that isn't an integer from `0` to `0o777`. One from `stat` can
	 * hold more bits, so mask it with `0o777` to set it
	 */
	set_mode(path: string, mode: number): Promise<void>;
	/**
	 * Creates a symlink at `path` pointing at `target`, path first like every handle op. The target
	 * is stored as it is and never resolved, so it may be relative, absolute, or dangling, or lead
	 * where this handle won't follow it.
	 * @returns `'created'`, or `'exists'` when any entry was already at `path`, a dangling
	 * symlink included, which is left untouched
	 * @throws `TypeError` - for a `path` like `'link/'`, whose `/` asks for a directory, or a
	 * `target` that is empty, holds a NUL byte, or isn't well-formed Unicode
	 * @throws `FsError` - `not_found` when the parent directory is missing
	 */
	symlink(path: string, target: string): Promise<'created' | 'exists'>;
	/**
	 * Flushes the handle's own directory to storage (`fsync`), so the entries made, renamed, or
	 * removed in it outlast a crash. A file's contents take `FsWriteFile.sync`, and a directory
	 * beneath takes the handle `dir` makes on it. On gro it takes a handle that reads.
	 */
	sync(): Promise<void>;
}

/** The fs host module's `fs`: the project directory and the ways to reach others. */
export interface Fs {
	/**
	 * The project directory. On Node it's the working directory when this module loads, and on gro
	 * the entry's project root.
	 */
	readonly project: FsDir;
	/**
	 * Opens a directory by absolute path, its symlinks followed and each `..` resolved after the
	 * symlink before it, unlike a path beneath a handle.
	 * @throws `TypeError` - for a relative path
	 * @throws `FsError` - `not_found`, `not_a_directory`, and on gro `not_granted` for a path outside
	 * the run's roots, or through a symlink that leaves its root, as an absolute one does unless the
	 * root is `/`
	 */
	open_dir(path: string): Promise<FsDir>;
	/**
	 * The real path of an absolute path, resolved as `open_dir` resolves it.
	 * @throws `TypeError` - for a relative path
	 * @throws `FsError` - `not_found`, for a dangling symlink too; `io_error` for a symlink loop, or
	 * a real path that isn't UTF-8; and on gro `not_granted` where `open_dir` throws it, and for a
	 * root the run only writes
	 */
	real_path(path: string): Promise<string>;
	/**
	 * Creates a fresh directory under the OS temp directory,
	 * removed with everything in it when disposed (`await using`).
	 * @param prefix - the start of the directory's name, `'gro-'` by default, which six random
	 * characters follow
	 * @throws `TypeError` - for a prefix that isn't a well-formed string, or holds a `/` or a NUL
	 * byte
	 * @throws `FsError` - on gro, `not_granted` for a run started without `--allow-temp` or `-A`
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

/**
 * A plain `Uint8Array` of a Node `Buffer`'s bytes, so code can't come to rely on `Buffer` methods.
 * It's a view of the same memory when the `Buffer` spans its whole `ArrayBuffer`, else a copy,
 * since `buffer` would expose the other bytes, as of Node's shared pool.
 */
const to_bytes = (buffer: Uint8Array<ArrayBuffer>): Uint8Array<ArrayBuffer> =>
	buffer.byteOffset === 0 && buffer.byteLength === buffer.buffer.byteLength
		? new Uint8Array(buffer.buffer)
		: new Uint8Array(buffer);

/** The latest time a `Date` holds, in milliseconds since the epoch. */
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
 * Half the step libuv truncates the seconds Node's `utimes` takes to, in milliseconds: a
 * microsecond below libuv 1.52, else a nanosecond (`src/docs/fs.md` §The Node
 * implementation's gaps).
 */
const UTIMES_HALF_STEP_MS = ((): number => {
	const [major = 0, minor = 0] = (versions.uv ?? '').split('.').map(Number);
	return major === 1 && minor < 52 ? 5e-4 : 5e-7;
})();

/**
 * Milliseconds as the seconds Node's `utimes` takes, aimed half a step past the time so the
 * truncation lands on it: `1700000000123 / 1000`, a double 93ns short, would store `…122.999` where
 * libuv truncates to microseconds. The whole seconds are split off first, so the sum rounds once,
 * to the double nearest the aim.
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
 * Checks the mode of what `write`, `open_write`, or `mkdir` makes, an integer from `0` to `0o7777`,
 * and masks it to `0o777`, as gro's builtin does. So none asks for a setuid, setgid, or sticky bit,
 * and no string reaches Node, which would parse it as octal.
 */
const to_create_mode = (mode: unknown, op: 'write' | 'mkdir' | 'open_write'): number => {
	if (typeof mode !== 'number' || !Number.isInteger(mode) || mode < 0 || mode > 0o7777) {
		throw new TypeError(`fs ${op} modes are integers from 0 to 0o7777`);
	}
	return mode & 0o777;
};

const DETACHED = "fs can't write a view of a detached buffer";

/**
 * `write`'s data, a string or a `Uint8Array`, checked as gro's builtin checks it, by a brand no
 * prototype can answer, so no other view or object reaches `writeFile`. A view of a detached buffer
 * is refused, since `writeFile` would empty the file with it. A view is copied now, so a change or
 * a detach while the write runs changes nothing written.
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

/** The key only this module holds, so a handle's `constructor` can't make another handle. */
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
 * The flags `open_write`'s `create` gives: `true` or `undefined` to make the file when missing,
 * `false` to open only one already there, and `'new'` to open only one it makes. Anything else is a
 * `TypeError`.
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
	let handle: FileHandle;
	try {
		handle = await open(target, flags | O_NONBLOCK | O_NOCTTY, mode);
	} catch (error) {
		throw flags & O_NOFOLLOW ? await to_unfollowed_error(error, target, lexical_path) : error;
	}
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

/**
 * The most UTF-8 bytes an atomic write's fresh file takes from the name beside it, so its whole
 * name stays under Linux's `NAME_MAX`, as on gro.
 */
const BESIDE_NAME_MAX = 200;

/** The letters an atomic write picks six of to name its fresh file, as `mkdtemp`'s. */
const BESIDE_LETTERS = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789';

/** How many names an atomic write tries for its fresh file before it fails, each taken. */
const BESIDE_TRIES = 100;

const UNFOLLOWED_SYMLINK = 'a symlink, followed only with `follow: true`';

/** The flags of a `write` that follows no final symlink, `'w'` with `O_NOFOLLOW`. */
const WRITE_UNFOLLOWED = O_WRONLY | O_CREAT | O_TRUNC | O_NOFOLLOW;

/** The refusal of the final symlink at `lexical_path`, which an op didn't follow. */
const to_unfollowed_symlink = (lexical_path: string): FsError =>
	new FsError('io_error', lexical_path, { cause: new Error(UNFOLLOWED_SYMLINK) });

/**
 * The failure of an open of `target` with `O_NOFOLLOW`: the refusal of a final symlink when `error`
 * is `ELOOP` and one is there, else `error`. A loop swapped in earlier on the path fails the same
 * way, so the entry is read.
 */
const to_unfollowed_error = async (
	error: unknown,
	target: string,
	lexical_path: string
): Promise<unknown> => {
	if (code_of(error) !== 'ELOOP') return error;
	const s = await lstat(target).catch(() => null);
	return s?.isSymbolicLink() ? to_unfollowed_symlink(lexical_path) : error;
};
const ATOMIC_SYMLINK =
	"a symlink, which an atomic write neither follows nor replaces: write its target's path";
const ATOMIC_NOT_REGULAR =
	"not a regular file (a FIFO, a socket, or a device), which an atomic write doesn't replace";

/** `name` cut to at most `BESIDE_NAME_MAX` UTF-8 bytes at a character's end. */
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
 * `write` with `atomic`, whose contract is on `FsWriteOptions.atomic`. The fresh file is named `.`,
 * the name cut by `to_beside_stem`, `.`, six random letters or digits, and `.tmp`. A step that
 * fails removes it, best effort, and is the failure. The twin of `write_atomic` in
 * `crates/gro_runtime/src/host/fs/sys.rs`.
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

/**
 * Closes a file whose handle was collected open, quietly. The registry holds the Node handle, so
 * Node never closes one itself on collection, which it warns of.
 */
const open_files = new FinalizationRegistry<FileHandle>((handle) => {
	handle.close().catch(() => {});
});

/** The bytes `read_all` asks for at a time past the size a file reported. */
const READ_ALL_STEP = 64 * 1024;

const to_closed_error = (path: string): FsError =>
	new FsError('io_error', path, { cause: new Error(`${path} is closed`) });

/**
 * A queue that runs one op at a time, in the order they're given, for one open file. On gro an op
 * ends before its call returns, where Node's overlap, so writes would interleave and reads take the
 * file out of order. An op that fails rejects its own promise, and the next runs.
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
	/**
	 * `null` from the call of `close`, so an op called after it is refused, while the ones called
	 * before it hold the handle and run first.
	 */
	#handle: FileHandle | null;
	readonly #enqueue = create_op_queue();
	/** The bytes read so far, where the next read starts, which `read_all` checks the size past. */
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
	/** `null` from the call of `close`, as `NodeFsReadFile`'s. */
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

/** The real path of the subdirectory of `root` at `path`, for `dir`. Throws when that isn't one. */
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

/** The write ops keep their own private root, so they can't be called on a read-only handle. */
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
		const follow_given = options?.follow ?? false;
		if (options?.atomic) {
			try {
				await write_atomic(this.#root, path, lexical, bytes, mode);
			} catch (error) {
				throw to_fs_error(error, lexical.path);
			}
			return;
		}
		try {
			// a final symlink is followed only when asked, and never where the kernel's `open` won't
			// follow it: with `create_new`, so any entry there is `'exists'`, and before a trailing
			// `/`, which makes a creating open `EISDIR` whatever the name holds
			const follow = follow_given && !create_new && !lexical.dir;
			const target = to_op_path(await confine(this.#root, path, lexical, follow), lexical);
			const flag = create_new ? 'wx' : follow ? 'w' : WRITE_UNFOLLOWED;
			try {
				await writeFile(target, bytes, { flag, mode });
			} catch (error) {
				throw flag === WRITE_UNFOLLOWED
					? await to_unfollowed_error(error, target, lexical.path)
					: error;
			}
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
			: (options?.follow ?? false) && (created & O_EXCL) === 0;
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
		const follow_given = options?.follow ?? false;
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
			// refused before the way to `to` is taken, and before a device is opened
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
		let follow: boolean;
		try {
			// a final symlink at `to` is followed only when asked. A dangling link is copied as the
			// link, over a symlink at `to`, never through it, but a `/` after `to` follows a final
			// symlink, as for any path a `/` follows; without `recursive`, the creating open of a
			// name a `/` follows is `EISDIR` once the way to it resolves, before a final symlink is
			// followed, as the kernel orders it
			follow = recursive
				? to_lexical.dir || (found !== null && follow_given)
				: !to_lexical.dir && follow_given;
			target = await confine(this.#root, to, to_lexical, follow);
			// what a copy would write through, where a dangling link's copy replaces the link; any
			// failure but nothing there is the way's, as following the entry would meet it. Without
			// `recursive` the symlink is the open's to refuse, once the source is open, as on gro
			if (!follow && !to_lexical.dir && found !== null) {
				const there = await lstat(to_op_path(target, to_lexical)).catch((error: unknown) => {
					if (code_of(error) === 'ENOENT') return null;
					throw error;
				});
				if (recursive && there?.isSymbolicLink()) throw to_unfollowed_symlink(to_lexical.path);
			}
		} catch (error) {
			throw await to_destination_error(error, this.#root, from, source, from_lexical, to_lexical);
		}
		try {
			const target_path = to_op_path(target, to_lexical);
			if (recursive) {
				await copy_tree(source, found, target, target_path);
			} else if (found !== null) {
				// what's there, or `null` for nothing the `stat` finds, its failure left to the open
				// of `copy_file`, as on gro, and nothing read for a name a `/` follows, whose creating
				// open is `EISDIR` before a final symlink there is followed
				const kept_link = !follow && !to_lexical.dir;
				const there = to_lexical.dir
					? null
					: await (kept_link ? lstat : stat)(target_path).catch(() => null);
				if (there?.isDirectory()) {
					throw to_refusal('EISDIR', `${target_path} is a directory, which a file can't replace`);
				}
				await copy_file(
					source_path,
					target_path,
					there?.isSymbolicLink() ? null : there,
					kept_link
				);
			}
		} catch (error) {
			if (error instanceof UnfollowedTarget) throw to_unfollowed_symlink(to_lexical.path);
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

/** Confines one end of a two-path op, its errors naming that end. */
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
 * Whether a two-path op's source is there, read beneath the handle as gro's builtin reads it.
 * `source` is its confined path. A path with a trailing `/` is confined again with its final
 * symlink followed, so one that leads out of the handle, or loops, counts as not there, and nothing
 * outside the handle is read to tell.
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
 * Classifies a failure to confine a two-path op's destination, as `to_two_path_error` does the
 * op's. A missing entry or a non-directory names the source when it isn't there, and any other
 * kind, `outside_root` among them, names the destination.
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
 * Checks that the directory `source` lies in is one, as `rename` does before it looks at the
 * destination. `source` is a confined path, which may be missing.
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
