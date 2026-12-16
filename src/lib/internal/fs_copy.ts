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
 * Copies at load the Node functions it calls, as `fs.ts` does, so `syncBuiltinESMExports`
 * can't rebind them under a copy.
 *
 * @module
 */

import * as node_fs_promises from 'node:fs/promises';
import * as node_fs from 'node:fs';
import type { Dirent, Stats } from 'node:fs';
import * as node_buffer from 'node:buffer';
import * as node_path from 'node:path';

import { code_of, to_refusal } from './fs_confine.ts';

// copied at load rather than imported by name, since a named import of a builtin is a live
// binding that `syncBuiltinESMExports` rebinds to whatever a caller assigned to the export
const { chmod, copyFile, lstat, mkdir, opendir, readlink, stat, symlink, unlink } =
	node_fs_promises;
const { COPYFILE_EXCL } = node_fs.constants;
const { concat: concat_bytes, from: to_buffer } = node_buffer.Buffer;
const { dirname } = node_path;

// the bits of each directory a copy makes before its entries are copied, less the umask, as the
// runtime's builtin makes it, then given its source's once they are
const DIR_MODE = 0o777;

const SLASH = to_buffer('/');

/**
 * The permission bits a copy gives what it makes: its source's, less the setuid, setgid, and
 * sticky bits, as no write makes them.
 */
const to_copied_mode = (s: Stats): number => s.mode & 0o777;

/**
 * Copies the entry at `source` to `target`, as the runtime's builtin copies with `recursive`:
 * missing parents of `target` made first, as a directory's are made; a dangling symlink, `found`
 * `null`, copied as the link over nothing or a symlink at `target`, never followed; a file as a
 * copy without `recursive` copies one, written in place over a file, or made where a dangling
 * symlink at `target` leads, but over a directory refused; a directory into `target`, made, or
 * merged into the directory there, but over anything else, onto itself, or into itself by the
 * real paths, refused (`copy_entries`); a source of any other kind refused. A refusal has no OS
 * code, `io_error` naming the source.
 * @param source - the real path of the source, a final symlink followed, or the dangling link
 * @param found - what's at `source`, followed, or `null` for a dangling symlink
 * @param target - where the way to the destination led, a final symlink followed but for a
 * dangling source, the real path of an entry there or its real parent joined with the rest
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
	const there = await stat(op_target).catch((error: unknown) => {
		if (code_of(error) === 'ENOENT') return null;
		throw error;
	});
	if (there !== null && there.dev === found.dev && there.ino === found.ino) {
		throw to_refusal(undefined, "a copy's source and destination are one entry");
	}
	if (found.isFile()) {
		if (there?.isDirectory()) {
			throw to_refusal(undefined, "a copy can't replace a directory with a file");
		}
		if (there === null) await make_parents(target);
		// as a copy without `recursive` copies it, in place over a file
		await copy_file(source, found, op_target, there);
		return;
	}
	if (!found.isDirectory()) {
		throw to_refusal(undefined, 'a copy copies a file, a directory, or a symlink');
	}
	if (there !== null && !there.isDirectory()) {
		throw to_refusal(undefined, "a copy can't replace a file with a directory");
	}
	if (source === '/' || target === source || target.startsWith(source + '/')) {
		throw to_refusal(undefined, "a copy can't copy a directory into itself");
	}
	if (there === null) {
		await make_parents(target);
		await mkdir(op_target, DIR_MODE);
	}
	await copy_entries(
		to_buffer(source),
		to_buffer(target),
		there === null ? to_copied_mode(found) : undefined
	);
};

/**
 * Copies the regular file at `source`, which is `found`, to `target`, which holds `there`, each a
 * final symlink followed, as the runtime's builtin copies a file: over nothing or a regular file,
 * written in place, the same file opened for writing and left as it is, and anything else at
 * `target`, a FIFO, a socket, or a device, refused before it's opened, so a copy never waits on a
 * FIFO. `copyFile` gives the file the source's whole mode, and the kernel clears setuid and setgid
 * only where it writes bytes and the process lacks `CAP_FSETID`, so a mode with any of those bits,
 * sticky included, is set again without them, from the mode already read. A directory at `target`
 * is the caller's to refuse, by its own kind.
 */
export const copy_file = async (
	source: string,
	found: Stats,
	target: string | Buffer,
	there: Stats | null
): Promise<void> => {
	if (there !== null && !there.isFile()) {
		throw to_refusal(undefined, 'a copy writes over a regular file only');
	}
	await copyFile(source, target);
	// the same file, which `copyFile` opens for writing and leaves as it is, keeps its bits
	if (there !== null && there.dev === found.dev && there.ino === found.ino) return;
	if ((found.mode & 0o7000) !== 0) await chmod(target, to_copied_mode(found));
};

/**
 * Makes each missing directory on the way to `target`, as `mkdir` with `recursive` does, through
 * a dangling symlink to its target too, as the module's `mkdir` makes one; a parent there that
 * isn't a directory, a final symlink followed, is `ENOTDIR`.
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
 * Makes a symlink of `link_target`, as stored, at `path`: over nothing, or over a symlink, which
 * is removed first; a directory there is refused, and anything else fails with `EEXIST`.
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
 * A directory `copy_entries` is copying: its source's and its destination's paths, as bytes so a
 * name that isn't UTF-8 is copied as it is, the entries it has left, and the permission bits its
 * destination gets once they're copied, when the copy made it.
 */
interface Copying {
	source: Buffer;
	target: Buffer;
	left: Array<Dirent<Buffer>>;
	mode: number | undefined;
}

/** The entries of the directory at `path`, in the order the kernel lists them. */
const read_entries = async (path: Buffer): Promise<Array<Dirent<Buffer>>> => {
	const entries: Array<Dirent<Buffer>> = [];
	// names read as bytes (Node's types omit `'buffer'`)
	const dir = await opendir(path, { encoding: 'buffer' as BufferEncoding });
	for await (const entry of dir as AsyncIterable<Dirent<Buffer>>) entries.push(entry);
	return entries;
};

const join_bytes = (dir: Buffer, name: Buffer): Buffer => concat_bytes([dir, SLASH, name]);

/**
 * The kind of an entry read without following it, from its listing where the filesystem gives one.
 */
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
 * Copies every entry of the directory `source` into `target`, by an explicit stack, never
 * recursion, each in the kernel's listing order, the last first, as the runtime's builtin copies
 * them, so a copy that fails partway leaves what the builtin's leaves: a file over nothing, a
 * file, or a symlink, which is removed first, made anew (never written in place, unlike the top
 * of the copy); a directory made, or merged into one there, given its source's bits once it's
 * copied when made; a symlink copied as the link, over nothing or over a symlink, and `EEXIST`
 * over a file; any entry over a directory, or a directory over anything else, refused, as is an
 * entry of any other kind.
 */
const copy_entries = async (
	source: Buffer,
	target: Buffer,
	mode: number | undefined
): Promise<void> => {
	const stack: Array<Copying> = [{ source, target, mode, left: await read_entries(source) }];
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
		const there = await lstat(to).catch((error: unknown) => {
			if (code_of(error) === 'ENOENT') return null;
			throw error;
		});
		if (there?.isDirectory() && kind !== 'directory') {
			throw to_refusal(undefined, "a copy can't replace a directory");
		}
		if (kind === 'file') {
			// its mode, which `copyFile` gives whole, setuid, setgid, and sticky to be taken off
			const mode = (await lstat(from)).mode;
			if (there !== null) await unlink(to);
			// made exclusively, never through what's there
			await copyFile(from, to, COPYFILE_EXCL);
			if ((mode & 0o7000) !== 0) await chmod(to, mode & 0o777);
		} else if (kind === 'symlink') {
			await copy_link(to, await readlink(from, { encoding: 'buffer' }));
		} else if (kind === 'directory') {
			let made: number | undefined;
			if (there === null) {
				made = to_copied_mode(await lstat(from));
				await mkdir(to, DIR_MODE);
			} else if (!there.isDirectory()) {
				throw to_refusal(undefined, "a copy can't replace a file with a directory");
			}
			stack.push({ source: from, target: to, mode: made, left: await read_entries(from) });
		} else {
			throw to_refusal(undefined, 'a copy copies a file, a directory, or a symlink');
		}
	}
};
