/**
 * The recursive copy of the fs host module's Node implementation, the private part of `fs.ts`
 * that `FsDir.copy` with `recursive` calls once both ends are confined: the tree copied entry by
 * entry, as the runtime's builtin copies it. Node's `cp` would replace a file at the destination,
 * and a dangling symlink there, where a copy without `recursive` writes the file in place and
 * makes the link's target.
 *
 * Inside the tree each entry is reached by its name in its directory, its kind read without
 * following a symlink, and a symlink copied as the link, its target as stored, never followed.
 * Each is a check, then an op by path, so an entry swapped in between, a directory for a symlink
 * out of the handle, is followed: a guardrail against mistakes, not a boundary, as the module's
 * confinement is (`fs.ts`).
 *
 * @module
 */

import * as node_fs_promises from 'node:fs/promises';
import * as node_fs from 'node:fs';
import type { BigIntStats, Dirent, Stats } from 'node:fs';
import type { FileHandle } from 'node:fs/promises';
import * as node_buffer from 'node:buffer';
import * as node_path from 'node:path';

import { code_of, to_refusal } from './fs_confine.ts';

// copied at load rather than imported by name, since a named import of a builtin is a live
// binding that `syncBuiltinESMExports` rebinds to whatever a caller assigned to the export
const { chmod, lstat, mkdir, open, opendir, readlink, stat, symlink, unlink } = node_fs_promises;
const { O_CREAT, O_EXCL, O_NOCTTY, O_NOFOLLOW, O_NONBLOCK, O_RDONLY, O_WRONLY } = node_fs.constants;
const { allocUnsafeSlow: alloc_unsafe, concat: concat_bytes, from: to_buffer } = node_buffer.Buffer;
const { dirname } = node_path;

/** An open that never waits, nor takes a terminal for the process's. */
const NO_WAIT = O_NONBLOCK | O_NOCTTY;

const SLASH = to_buffer('/');

/**
 * The permission bits a copy gives what it makes: its source's, without setuid, setgid, or sticky.
 */
const to_copied_mode = (s: Stats | BigIntStats): number => Number(s.mode) & 0o777;

/** Whether two are one entry, by exact ids, since two past `2 ** 53` can round to one number. */
const is_same_entry = (a: BigIntStats, b: BigIntStats): boolean =>
	a.dev === b.dev && a.ino === b.ino;

const INTO_ITSELF = "a copy can't copy a directory into itself";

/**
 * Makes the directory at `path` for a copy to fill, with `mode`, the bits it ends with, and all of
 * its owner's, which adding its entries takes, less the umask. So a copy that's running or failed
 * leaves it no bit for anyone but its owner that `mode` lacks. The twin of `make_copied_dir` in
 * `crates/gro_runtime/src/host/fs/sys.rs`.
 */
const make_copied_dir = (path: string | Buffer, mode: number): Promise<unknown> =>
	mkdir(path, mode | 0o700);

/**
 * Copies the entry at `source` to `target` as `FsDir.copy` does with `recursive`: a dangling
 * symlink as the link, a file by `copy_file`, and a directory by `copy_entries`, the missing
 * parents of `target` made first.
 *
 * It refuses a source of any other kind, a file or a directory copied onto itself, a directory
 * copied into itself by the real paths, a file over a directory, and a directory over anything
 * else. These refusals have no OS code, so they're `io_error`, but a directory over a dangling
 * symlink is left to `mkdir`, which fails with `EEXIST`. The twin of `copy_tree` in
 * `crates/gro_runtime/src/host/fs/sys.rs`.
 * @param source - the real path of the source, a final symlink followed, or the dangling link
 * @param found - what's at `source`, followed, or `null` for a dangling symlink
 * @param target - where the way to the destination led, a final symlink followed but for a dangling
 * source: the real path of an entry there, its real parent joined with the rest, or a dangling
 * symlink's own path
 * @param op_target - `target` with a requested trailing `/` kept, which the ops pass the kernel
 */
export const copy_tree = async (
	source: string,
	found: Stats | null,
	target: string,
	op_target: string
): Promise<void> => {
	if (found === null) {
		await make_parents(target);
		await copy_link(op_target, await readlink(source, { encoding: 'buffer' }));
		return;
	}
	const there = await stat(op_target, { bigint: true }).catch((error: unknown) => {
		if (code_of(error) === 'ENOENT') return null;
		throw error;
	});
	if (there !== null && is_same_entry(await stat(source, { bigint: true }), there)) {
		throw to_refusal(undefined, "a copy's source and destination are one entry");
	}
	if (found.isFile()) {
		if (there?.isDirectory()) {
			throw to_refusal(undefined, "a copy can't replace a directory with a file");
		}
		if (there === null) await make_parents(target);
		// as a copy without `recursive` copies it, in place over a file
		await copy_file(source, op_target, there);
		return;
	}
	if (!found.isDirectory()) {
		throw to_refusal(undefined, 'a copy copies a file, a directory, or a symlink');
	}
	if (there !== null && !there.isDirectory()) {
		throw to_refusal(undefined, "a copy can't replace a file with a directory");
	}
	if (source === '/' || target === source || target.startsWith(source + '/')) {
		throw to_refusal(undefined, INTO_ITSELF);
	}
	let made: number | undefined;
	if (there === null) {
		made = to_copied_mode(found);
		await make_parents(target);
		await make_copied_dir(op_target, made);
	}
	await copy_entries(to_buffer(source), to_buffer(target), made);
};

/**
 * A copy's destination is a symlink the copy wasn't to follow, which `fs.ts` reports naming the
 * destination.
 */
export class UnfollowedTarget extends Error {}

/**
 * Copies the regular file at `source` to `target`, which holds `there`, a final symlink at
 * `source` followed, and one at `target` too unless `kept_link`, which refuses one with
 * `UnfollowedTarget` once `source` is open. A file at `target` is written in place, keeping its
 * owner and group, or left as it is when it's `source` itself. A FIFO, a socket, or a device there
 * is refused before it's opened. A directory there is the caller's to refuse, by its own kind.
 * The twin of `copy_file` in `crates/gro_runtime/src/host/fs/sys.rs`.
 */
export const copy_file = async (
	source: string,
	target: string | Buffer,
	there: Stats | BigIntStats | null,
	kept_link = false
): Promise<void> => {
	if (there !== null) assert_writes_over(there);
	await copy_opened(source, target, false, false, kept_link);
};

const assert_writes_over = (there: Stats | BigIntStats): void => {
	if (!there.isFile()) throw to_refusal(undefined, 'a copy writes over a regular file only');
};

/** The most bytes a copy holds of a file at a time. */
const COPY_STEP = 1024 * 1024;

/**
 * Copies the regular file at `source` to `target`. With `fresh`, `target` is only made, any entry
 * there failing with `EEXIST`, and a symlink at `source` fails with `ELOOP`. With `replaces` too,
 * what's at `target` is removed first, once `source` is open. With `kept_link`, a symlink at
 * `target` is refused with `UnfollowedTarget`.
 */
const copy_opened = async (
	source: string | Buffer,
	target: string | Buffer,
	fresh: boolean,
	replaces = false,
	kept_link = false
): Promise<void> => {
	const from = await open(source, O_RDONLY | NO_WAIT | (fresh ? O_NOFOLLOW : 0));
	await use_handle(from, async () => {
		const found = await from.stat({ bigint: true });
		if (!found.isFile()) throw to_refusal(undefined, 'a copy reads a regular file only');
		const mode = to_copied_mode(found);
		if (replaces) await unlink(target);
		const flags =
			O_WRONLY | O_CREAT | NO_WAIT | (fresh ? O_EXCL : 0) | (kept_link ? O_NOFOLLOW : 0);
		const to = await open(target, flags, mode).catch(async (error: unknown) => {
			// a loop swapped in earlier on the path fails the same way, so the entry is read
			const refused =
				kept_link &&
				code_of(error) === 'ELOOP' &&
				(await lstat(target).catch(() => null))?.isSymbolicLink();
			throw refused ? new UnfollowedTarget() : error;
		});
		await use_handle(to, async () => {
			if (!fresh) {
				const there = await to.stat({ bigint: true });
				assert_writes_over(there);
				if (is_same_entry(found, there)) return;
				// the bits it has and the source lacks go before it's emptied, so one whose bits the
				// process can't set keeps its contents, and those the source adds come after, so they
				// never open what it held
				await to.chmod(Number(there.mode) & mode);
				await to.truncate(0);
			}
			await to.chmod(mode);
			await write_copy(from, Number(found.size), to);
		});
	});
};

/** Closes `handle` once `use` ends. When both fail, `use`'s failure is the one thrown. */
const use_handle = async (handle: FileHandle, use: () => Promise<void>): Promise<void> => {
	try {
		await use();
	} catch (error) {
		await handle.close().catch(() => {});
		throw error;
	}
	await handle.close();
};

/** Writes what `from` holds to `to`, read to its end, whatever the `size` it reports. */
const write_copy = async (from: FileHandle, size: number, to: FileHandle): Promise<void> => {
	const buffer = alloc_unsafe(Math.min(COPY_STEP, Math.max(size, 4096)));
	for (;;) {
		const { bytesRead } = await from.read(buffer, 0, buffer.length);
		if (bytesRead === 0) return;
		for (let at = 0; at < bytesRead;) {
			at += (await to.write(buffer, at, bytesRead - at)).bytesWritten;
		}
	}
};

/**
 * Makes each missing directory on the way to `target`, as the module's `mkdir` with `recursive`
 * does, through a dangling symlink to its target too. A parent there that isn't a directory, a
 * final symlink followed, is `ENOTDIR`.
 */
const make_parents = async (target: string): Promise<void> => {
	const parent = dirname(target);
	try {
		await mkdir(parent, { recursive: true });
	} catch (error) {
		if (code_of(error) !== 'EEXIST' || (await stat(parent)).isDirectory()) throw error;
		throw to_refusal('ENOTDIR', `${parent} isn't a directory`);
	}
};

/**
 * Makes a symlink of `link_target`, as stored, at `path`. A symlink there is removed first, a
 * directory is refused, and anything else fails with `EEXIST`.
 */
const copy_link = async (path: string | Buffer, link_target: Buffer): Promise<void> => {
	const there = await lstat(path).catch((error: unknown) => {
		if (code_of(error) === 'ENOENT') return null;
		throw error;
	});
	if (there?.isSymbolicLink()) {
		await unlink(path);
	} else if (there?.isDirectory()) {
		throw to_refusal(undefined, "a copy can't replace a directory");
	}
	await symlink(link_target, path);
};

/**
 * A directory `copy_entries` is copying, its paths as bytes so a name that isn't UTF-8 is copied as
 * it is.
 */
interface Copying {
	source: Buffer;
	target: Buffer;
	source_stats: BigIntStats;
	target_stats: BigIntStats;
	/** The entries not copied yet. */
	left: Array<Dirent<Buffer>>;
	/**
	 * The permission bits the destination gets once its entries are copied, when the copy made it.
	 */
	mode: number | undefined;
}

/**
 * Whether copying the directory `source` over what's at `target` would copy a directory being
 * filled, or write into one being copied, as a mount can make it without the paths telling.
 */
const meets_itself = (
	stack: Array<Copying>,
	source: BigIntStats,
	target: BigIntStats | null
): boolean =>
	(target !== null && is_same_entry(source, target)) ||
	stack.some(
		(level) =>
			is_same_entry(source, level.target_stats) ||
			(target !== null && is_same_entry(target, level.source_stats))
	);

/** The entries of the directory at `path`, in the order the kernel lists them. */
const read_entries = async (path: Buffer): Promise<Array<Dirent<Buffer>>> => {
	const entries: Array<Dirent<Buffer>> = [];
	// names read as bytes (Node's types omit `'buffer'`)
	const dir = await opendir(path, { encoding: 'buffer' as BufferEncoding });
	for await (const entry of dir as AsyncIterable<Dirent<Buffer>>) entries.push(entry);
	return entries;
};

const join_bytes = (dir: Buffer, name: Buffer): Buffer => concat_bytes([dir, SLASH, name]);

/** The kind of an entry, not followed, from its listing where the filesystem gives one. */
const to_entry_kind = async (
	entry: Dirent<Buffer>,
	path: Buffer
): Promise<'file' | 'directory' | 'symlink' | 'other'> => {
	const s: Dirent<Buffer> | Stats =
		entry.isFile() || entry.isDirectory() || entry.isSymbolicLink() ? entry : await lstat(path);
	return s.isFile()
		? 'file'
		: s.isDirectory()
			? 'directory'
			: s.isSymbolicLink()
				? 'symlink'
				: 'other';
};

/**
 * Copies every entry of the directory `source` into `target`, by the rules on
 * `FsCopyOptions.recursive`. A file is made anew over what's there, never written in place as the
 * top of the copy is. A directory by which the tree `meets_itself` is refused before it's touched.
 *
 * It keeps an explicit stack, and takes each directory's entries in the kernel's listing order, the
 * last first, as the runtime's builtin does, so a copy that fails partway leaves what the builtin's
 * leaves. The twin of `copy_entries` in `crates/gro_runtime/src/host/fs/sys.rs`.
 * @param mode - the bits `target` gets once its entries are copied, or `undefined` to leave them
 */
const copy_entries = async (
	source: Buffer,
	target: Buffer,
	mode: number | undefined
): Promise<void> => {
	const stack: Array<Copying> = [
		{
			source,
			target,
			source_stats: await lstat(source, { bigint: true }),
			target_stats: await lstat(target, { bigint: true }),
			mode,
			left: await read_entries(source)
		}
	];
	for (;;) {
		const level = stack.at(-1);
		if (level === undefined) return;
		const entry = level.left.pop();
		if (entry === undefined) {
			stack.pop();
			if (level.mode !== undefined) await chmod(level.target, level.mode);
			continue;
		}
		const from = join_bytes(level.source, entry.name);
		const to = join_bytes(level.target, entry.name);
		const kind = await to_entry_kind(entry, from);
		const there = await lstat(to, { bigint: true }).catch((error: unknown) => {
			if (code_of(error) === 'ENOENT') return null;
			throw error;
		});
		if (there?.isDirectory() && kind !== 'directory') {
			throw to_refusal(undefined, "a copy can't replace a directory");
		}
		if (kind === 'file') {
			await copy_opened(from, to, true, there !== null);
		} else if (kind === 'symlink') {
			await copy_link(to, await readlink(from, { encoding: 'buffer' }));
		} else if (kind === 'directory') {
			if (there?.isDirectory() === false) {
				throw to_refusal(undefined, "a copy can't replace a file with a directory");
			}
			const found = await lstat(from, { bigint: true });
			if (meets_itself(stack, found, there)) throw to_refusal(undefined, INTO_ITSELF);
			let made: number | undefined;
			if (there === null) {
				made = to_copied_mode(found);
				await make_copied_dir(to, made);
			}
			stack.push({
				source: from,
				target: to,
				source_stats: found,
				target_stats: there ?? (await lstat(to, { bigint: true })),
				mode: made,
				left: await read_entries(from)
			});
		} else {
			throw to_refusal(undefined, 'a copy copies a file, a directory, or a symlink');
		}
	}
};
