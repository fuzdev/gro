/**
 * What a program name resolves to, the private part of the spawn host module that `spawn.ts`
 * calls: the checks of a name's text, the walk of `PATH`, the resolution of a name beneath the
 * project or an fs handle, and the pin of what's found, its real path and, for a `#!` script,
 * its identity.
 *
 * Copies at load the Node functions it calls, as `spawn.ts` does, so a later patch of one can't
 * reach what pins a program.
 *
 * @module
 */

import * as node_fs from 'node:fs';
import * as node_path from 'node:path';

import { is_own_fs_error } from '../fs_error.ts';
import { SpawnError } from '../spawn_error.ts';
import { to_checked_cwd } from './cwd.ts';
import type { FsHandleResolution, FsHandleResolve } from './fs_handles.ts';
import { create_record } from './records.ts';

// copied at load rather than imported by name, since a named import of a builtin is a live
// binding that `syncBuiltinESMExports` rebinds to whatever a caller assigned to the export
const {
	accessSync,
	closeSync,
	constants: fs_constants,
	fstatSync,
	openSync,
	readSync,
	statSync
} = node_fs;
const { O_NONBLOCK, O_RDONLY, X_OK } = fs_constants;
const realpath_sync_native = node_fs.realpathSync.native;
const { delimiter, isAbsolute } = node_path;
const { freeze, hasOwn } = Object;
const host_env = process.env;
const { platform: host_platform } = process;
const Uint8ArrayClass = Uint8Array;

/**
 * The project root, where a name containing `/` resolves and a call's cwd defaults to,
 * the same source as `fs.project`, without this module linking `fs`.
 */
export const PROJECT_ROOT = to_checked_cwd();

// names a narrowed root allows, null-prototype so no name resolves through `Object.prototype`
export type Allowed = Readonly<Record<string, true | undefined>>;

/**
 * A string with no NUL byte and well-formed Unicode, whose lone surrogates would otherwise
 * reach a child as U+FFFD.
 */
export const check_text = (value: unknown, what: string): string => {
	if (typeof value !== 'string') throw new TypeError(`${what} must be a string`);
	if (value.includes('\0')) throw new TypeError(`${what} holds a NUL byte`);
	if (!value.isWellFormed()) throw new TypeError(`${what} isn't well-formed Unicode`);
	return value;
};

const check_nonempty_text = (value: unknown, what: string): string => {
	const text = check_text(value, what);
	if (text.length === 0) throw new TypeError(`${what} is empty`);
	return text;
};

export const check_name = (name: unknown): string =>
	check_nonempty_text(name, 'a spawn program name');

/**
 * Whether `path` ends with a Windows-shell extension, allowing the trailing dots and spaces
 * Windows strips from a filename.
 */
const is_refused_extension = (path: string): boolean => /\.(?:bat|cmd)[. ]*$/i.test(path);

type Probe = 'executable' | 'not_executable' | 'missing';

/**
 * What's at `path` as a program: a regular file with execute permission, one without, or neither.
 * Nothing there, a path through a file, or an entry that isn't a regular file is `missing`.
 * @param on_stat_error - what a stat failing another way is: `'missing'`, or it throws
 */
const probe_executable = (path: string, on_stat_error: (error: unknown) => 'missing'): Probe => {
	let info;
	try {
		info = statSync(path, { throwIfNoEntry: false });
	} catch (error) {
		return on_stat_error(error);
	}
	if (info === undefined || !info.isFile()) return 'missing';
	try {
		accessSync(path, X_OK);
		return 'executable';
	} catch {
		return 'not_executable';
	}
};

// a stat this user can't make reads as missing, so a `PATH` entry it can't read doesn't stop
// the walk, as `execvp` continues past one
const read_as_missing = (): 'missing' => 'missing';

const MAGIC_LENGTH = 4;

const ELF_MAGIC = 0x7f454c46;

// as big-endian words of the bytes on disk: 32-bit and 64-bit in each byte order, and fat
const is_mach_o_magic = (magic: number): boolean =>
	magic === 0xfeedface ||
	magic === 0xfeedfacf ||
	magic === 0xcefaedfe ||
	magic === 0xcffaedfe ||
	magic === 0xcafebabe;

const is_shebang = (bytes: Uint8Array): boolean => bytes[0] === 0x23 && bytes[1] === 0x21;

/**
 * Whether a file's first bytes are `#!` or the platform's native binary magic, the formats
 * the kernel runs without `execvp` falling back to `/bin/sh`.
 */
const is_runnable_magic = (bytes: Uint8Array, platform: string): boolean => {
	if (is_shebang(bytes)) return true;
	const magic = ((bytes[0]! << 24) | (bytes[1]! << 16) | (bytes[2]! << 8) | bytes[3]!) >>> 0;
	return platform === 'darwin' ? is_mach_o_magic(magic) : magic === ELF_MAGIC;
};

/**
 * A file's identity, its device and inode, which a rename over its path changes
 * and a link to it from another path shares.
 */
interface FileIdentity {
	readonly dev: bigint;
	readonly ino: bigint;
}

/**
 * Refuses a pinned file that would reach `execvp`'s `/bin/sh` fallback.
 * One this user can't read passes as native, since it can't be inspected, and no interpreter
 * could read it as a script. Non-blocking, so a file swapped for a FIFO since its stat can't
 * hang the open.
 * @returns the identity of the file whose bytes were read, for a `#!` script, else `null`
 * @throws `SpawnError` - `not_executable`
 */
const check_runnable_format = (name: string, path: string): FileIdentity | null => {
	let fd: number;
	try {
		fd = openSync(path, O_RDONLY | O_NONBLOCK);
	} catch (error) {
		if ((error as { code?: unknown }).code === 'EACCES') return null;
		throw to_uninspectable_error(name, path, error);
	}
	// zeroed, so a file shorter than the magic can't match it
	const bytes = new Uint8ArrayClass(MAGIC_LENGTH);
	let identity: FileIdentity;
	try {
		readSync(fd, bytes, 0, MAGIC_LENGTH, 0);
		const { dev, ino } = fstatSync(fd, { bigint: true });
		identity = freeze(create_record<FileIdentity>({ dev, ino }));
	} catch (error) {
		throw to_uninspectable_error(name, path, error);
	} finally {
		closeSync(fd);
	}
	if (!is_runnable_magic(bytes, host_platform)) {
		throw new SpawnError('not_executable', name, {
			cause: new Error(`${name} at ${path} starts with neither #! nor a native binary's magic`)
		});
	}
	return is_shebang(bytes) ? identity : null;
};

const to_uninspectable_error = (name: string, path: string, error: unknown): SpawnError =>
	new SpawnError('not_executable', name, {
		cause: new Error(`${name} at ${path} can't be read`, { cause: error })
	});

// `fatal`, so a real path that isn't UTF-8 is refused rather than naming a different file
const real_path_decoder = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true });

/**
 * The real path of `path`, symlinks followed.
 * @throws `TypeError` - for a real path that isn't UTF-8, rather than naming a different file
 * @throws `Error` - with Node's `code`, for a path that doesn't resolve
 */
const to_real_path = (path: string): string =>
	real_path_decoder.decode(realpath_sync_native(path, { encoding: 'buffer' }));

/**
 * What a name resolved to: the real path pinned, the path the program runs at, and the
 * `argv[0]` to pass. A native binary runs at its pin. A `#!` script runs at the path it was
 * found at, symlinks included, since the kernel hands the interpreter the path it was exec'd
 * by as `$0`, and a script that dispatches on the name it was called through needs that one.
 */
export interface ResolvedProgram {
	readonly pin: string;
	readonly run_path: string;
	readonly argv0: string;
	/**
	 * A script's identity, which its found path must still lead to at each launch,
	 * or `null` for a native binary, which runs at its pin.
	 */
	readonly script: FileIdentity | null;
}

/**
 * Pins `path`, a found executable, at its real path.
 * @throws `SpawnError` - `not_executable`
 */
const to_resolved = (name: string, path: string, argv0: string): ResolvedProgram => {
	let pin: string;
	try {
		pin = to_real_path(path);
	} catch (error) {
		throw new SpawnError('not_executable', name, {
			cause: new Error(`${name} at ${path} has no real path a string can name`, { cause: error })
		});
	}
	if (is_refused_extension(pin)) throw to_refused_extension_error(name, pin);
	const script = check_runnable_format(name, pin);
	return freeze(
		create_record<ResolvedProgram>({ pin, run_path: script === null ? pin : path, argv0, script })
	);
};

/**
 * Refuses a script whose found path no longer leads to the file pinned, a symlink retargeted
 * or a file renamed over the pin since the handle was made, compared by device and inode.
 * The same file reached by another real path, a directory above it moved and linked back,
 * still runs. It runs just before the exec, while the interpreter opens the path after it.
 * @throws `SpawnError` - `launch_failed`
 */
export const check_run_path = (
	name: string,
	run_path: string,
	pin: string,
	script: FileIdentity
): void => {
	let info;
	try {
		info = statSync(run_path, { bigint: true });
	} catch (error) {
		throw new SpawnError('launch_failed', name, {
			cause: new Error(`${name} at ${run_path} no longer resolves, pinned to ${pin}`, {
				cause: error
			})
		});
	}
	if (info.dev !== script.dev || info.ino !== script.ino) {
		let leads_to: string;
		try {
			leads_to = ` ${to_real_path(run_path)},`;
		} catch {
			// gone or renamed again since the stat, so the message names no path
			leads_to = ' another file,';
		}
		throw new SpawnError('launch_failed', name, {
			cause: new Error(
				`${name} at ${run_path} now leads to${leads_to} not the file pinned at ${pin}`
			)
		});
	}
};

/**
 * The explanation of a launch that failed with `error` because no directory can be reached at `cwd`
 * now, or `null` when one can, even one this user can't enter, or the launch failed another way.
 * Node's own error names the program, or no path, when it's the `cwd` that failed.
 */
export const to_cwd_error = (cwd: string, error: unknown): Error | null => {
	try {
		// the `/` refuses a file at `cwd`, as the child's change to it does
		statSync(`${cwd}/`);
	} catch (stat_error) {
		// the launch failed another way, as with too many open files
		if ((stat_error as { code?: unknown }).code !== (error as { code?: unknown }).code) return null;
		return new Error(`its working directory ${cwd} can't be opened`, { cause: stat_error });
	}
	return null;
};

const to_refused_extension_error = (name: string, path: string): SpawnError =>
	new SpawnError('not_executable', name, {
		cause: new Error(`${name} at ${path} is a .bat or .cmd file, which only a shell runs`)
	});

/**
 * A path's segments, resolved lexically: empty and `.` segments dropped, and each `..` removing
 * the segment before it. Indexed rather than iterated, so no array iterator, `push`, or `pop` is
 * called. Unlike fs's lexical step, which a walk of each component follows, nothing checks the
 * result again, and a segment a patched `split` returns is taken as it is, the documented gap.
 * @param climb - what a `..` with nothing before it does: `'clamp'` stays at the start,
 * as `/..` is `/`, and `'refuse'` makes the result `null`
 * @returns the segments, or `null` for a refused climb
 */
const to_lexical_segments = (path: string, climb: 'clamp' | 'refuse'): Array<string> | null => {
	const segments: Array<string> = [];
	const parts = path.split('/');
	for (let i = 0; i < parts.length; i++) {
		const segment = parts[i]!;
		if (segment === '' || segment === '.') continue;
		if (segment === '..') {
			if (segments.length > 0) segments.length -= 1;
			else if (climb === 'refuse') return null;
		} else {
			segments[segments.length] = segment;
		}
	}
	return segments;
};

/**
 * Whether a `PATH` entry is a `node_modules/.bin` directory, by its spelling: its last two
 * segments are `node_modules` and `.bin` once empty and `.` segments are dropped and `..`
 * resolves lexically. No symlink is resolved, so an entry linking to such a directory is walked.
 */
const is_package_bin_entry = (entry: string): boolean => {
	const segments = to_lexical_segments(entry, 'clamp')!;
	const count = segments.length;
	return count >= 2 && segments[count - 1] === '.bin' && segments[count - 2] === 'node_modules';
};

/**
 * Finds the first regular executable named `name` on the host's `PATH`, absolute entries only,
 * so an empty or relative entry can't reach the working directory, skipping every
 * `node_modules/.bin` entry, which `npm run` and `deno task` put ahead of the rest, so a
 * dependency's bin in one can't shadow a program.
 * @returns the entry's path, or `null` when no entry has one
 * @throws `SpawnError` - `not_executable`
 */
const walk_path = (name: string): string | null => {
	const value = hasOwn(host_env, 'PATH') ? host_env.PATH : undefined;
	if (value === undefined) return null;
	const entries = value.split(delimiter);
	let found_not_executable = false;
	for (let i = 0; i < entries.length; i++) {
		const entry = entries[i]!;
		if (!isAbsolute(entry) || is_package_bin_entry(entry)) continue;
		const candidate = entry.endsWith('/') ? entry + name : entry + '/' + name;
		const probed = probe_executable(candidate, read_as_missing);
		if (probed === 'executable') return candidate;
		if (probed === 'not_executable') found_not_executable = true;
	}
	if (found_not_executable) {
		throw new SpawnError('not_executable', name, {
			cause: new Error(`${name} is on PATH only without execute permission`)
		});
	}
	return null;
};

// what a refusal of a name outside the project names as the way to run one there
const PROGRAM_IN_HINT = "spawn.program_in runs one beneath an fs handle's directory";

/**
 * Resolves a name containing `/` against the project root, lexically.
 * @throws `SpawnError` - `not_granted` for an absolute name or one climbing above the project
 */
const to_project_path = (name: string): string => {
	if (name.startsWith('/')) {
		throw new SpawnError('not_granted', name, {
			cause: new Error(
				`${name} is absolute, and a program name with / resolves beneath the project: ${PROGRAM_IN_HINT}`
			)
		});
	}
	const segments = to_lexical_segments(name, 'refuse');
	if (segments === null) {
		throw new SpawnError('not_granted', name, {
			cause: new Error(`${name} climbs above the project ${PROJECT_ROOT}: ${PROGRAM_IN_HINT}`)
		});
	}
	const prefix = PROJECT_ROOT === '/' ? '/' : PROJECT_ROOT + '/';
	return prefix + segments.join('/');
};

/**
 * Resolves a program name to what to run, or `null` for `not_found`.
 * @throws `SpawnError` - `not_granted`, `not_executable`
 */
export const resolve_program = (allowed: Allowed | null, name: string): ResolvedProgram | null => {
	if (allowed !== null && allowed[name] !== true) {
		throw new SpawnError('not_granted', name, {
			cause: new Error(`${name} isn't in this spawn's set`)
		});
	}
	if (is_refused_extension(name)) throw to_refused_extension_error(name, name);
	if (!name.includes('/')) {
		const found = walk_path(name);
		return found === null ? null : to_resolved(name, found, name);
	}
	const path = to_project_path(name);
	// a trailing `/` or `/.` passes through its last component, which only a directory can be
	if (name.endsWith('/') || name.endsWith('/.')) return null;
	const probed = probe_executable(path, read_as_missing);
	if (probed === 'missing') return null;
	if (probed === 'not_executable') {
		throw new SpawnError('not_executable', name, {
			cause: new Error(`${path} isn't executable`)
		});
	}
	return to_resolved(name, path, path);
};

/**
 * Resolves a name beneath an fs handle by the handle's own rules, or `null` for `not_found`.
 * The handle's lexical refusals, an absolute name and a climb, come before any disk access.
 * @throws `SpawnError` - `not_granted` for a name leading outside the handle, `not_executable`
 */
export const resolve_program_in = (
	resolve: FsHandleResolve,
	name: string
): ResolvedProgram | null => {
	if (is_refused_extension(name)) throw to_refused_extension_error(name, name);
	let resolution: FsHandleResolution;
	try {
		resolution = resolve(name);
	} catch (error) {
		if (!is_own_fs_error(error)) throw error;
		switch (error.kind) {
			case 'outside_root':
				throw new SpawnError('not_granted', name, {
					cause: new Error(`${name} leads outside its directory handle`, { cause: error })
				});
			case 'not_found':
			case 'not_a_directory':
				return null;
			default:
				// a permission or I/O error is never read as missing
				throw new SpawnError('not_executable', name, {
					cause: new Error(`${name} can't be resolved beneath its directory handle`, {
						cause: error
					})
				});
		}
	}
	const { found_path, op_path } = resolution;
	// a permission or I/O error is never read as missing; the walk has just looked up each
	// component, so a stat meets one only when the path changed since or the filesystem failed
	const probed = probe_executable(op_path, (error) => {
		throw to_uninspectable_error(name, op_path, error);
	});
	if (probed === 'missing') return null;
	if (probed === 'not_executable') {
		throw new SpawnError('not_executable', name, {
			cause: new Error(`${found_path} isn't executable`)
		});
	}
	return to_resolved(name, found_path, found_path);
};
