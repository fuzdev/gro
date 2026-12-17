import { assert } from 'vitest';
import {
	chmodSync,
	mkdirSync,
	mkdtempSync,
	readdirSync,
	realpathSync,
	rmdirSync,
	rmSync,
	writeFileSync
} from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { fs, type FsDir, type FsReadDir } from '#lib/fs.ts';
import { is_fs_error, type FsError, type FsErrorKind } from '#lib/fs_error.ts';
import { create_fs_paths, type FsPathsOptions, type FsRemovablePaths } from '#lib/fs_paths.ts';

/**
 * A real directory tree for fs tests: `root` is the handle's directory,
 * and `outside` a sibling holding `secret.txt`, which no op on `root` may reach.
 */
export interface FsSandbox {
	base: string;
	root: string;
	outside: string;
	dir: FsDir;
}

export const create_fs_sandbox = async (): Promise<FsSandbox> => {
	const base = realpathSync(mkdtempSync(join(tmpdir(), 'gro-fs-test-')));
	const root = join(base, 'root');
	const outside = join(base, 'outside');
	mkdirSync(root);
	mkdirSync(outside);
	writeFileSync(join(outside, 'secret.txt'), 'secret');
	return { base, root, outside, dir: await fs.open_dir(root) };
};

/**
 * What a root passes `create_fs_paths` to remove through it, read from the process when called,
 * so a test that changes directory protects the directory it's in.
 */
export const to_fs_paths_options = (): FsPathsOptions => ({
	cwd: process.cwd(),
	home: process.env.HOME
});

/**
 * A real `FsPaths` whose project is the directory at `project_path`, the rest of `fs` real,
 * so library code runs on a temp project with no `chdir`, its relative paths beneath it.
 * @param project_path - an absolute path to an existing directory
 */
export const create_project_fs_paths = async (project_path: string): Promise<FsRemovablePaths> =>
	create_fs_paths({ ...fs, project: await fs.open_dir(project_path) }, to_fs_paths_options());

/**
 * A real handle on a directory beneath the sandbox's root, the directory then removed,
 * so a child started in it fails to launch.
 */
export const create_removed_dir = (sandbox: FsSandbox): FsReadDir => {
	const path = join(sandbox.root, 'removed');
	mkdirSync(path);
	const handle = sandbox.dir.dir('removed');
	rmdirSync(path);
	return handle;
};

/**
 * Why this user's permissions aren't bound by the modes, or `null` when they are, probed once
 * per module instance and kept, so a test file pays for one probe.
 */
let modes_unbound: string | null | undefined;

/**
 * Throws, naming why, unless this user's permissions are bound by the modes: a fresh directory
 * given mode `0o000` must refuse a listing. A test of what a mode refuses calls it first, so for
 * any other user it fails rather than skip, which would report it green, or fail on an assertion
 * that names no cause. A probe rather than a uid check, so a capability that reads past modes, as
 * root's or a container's `CAP_DAC_OVERRIDE` does, fails it too.
 * @throws Error naming the probed directory when the listing isn't refused, or fails otherwise
 */
export const require_modes_bind = (): void => {
	modes_unbound ??= probe_modes_unbound();
	if (modes_unbound !== null) throw Error(modes_unbound);
};

const probe_modes_unbound = (): string | null => {
	const probe = mkdtempSync(join(tmpdir(), 'gro-modes-'));
	const shut = join(probe, 'shut');
	try {
		mkdirSync(shut);
		chmodSync(shut, 0o000);
		try {
			readdirSync(shut);
		} catch (error) {
			if ((error as NodeJS.ErrnoException).code === 'EACCES') return null;
			return `listing ${shut} with mode 0o000 failed otherwise than refused: ${error}`;
		} finally {
			chmodSync(shut, 0o755);
		}
		return (
			`${shut} was listed with mode 0o000, so this user's permissions aren't bound by the ` +
			'modes (root, or `CAP_DAC_OVERRIDE`), and the test checks what a mode refuses. ' +
			'Run it as a user the modes bind'
		);
	} finally {
		rmSync(probe, { recursive: true, force: true });
	}
};

export const remove_fs_sandbox = (sandbox: FsSandbox): void => {
	rmSync(sandbox.base, { recursive: true, force: true });
};

export const assert_fs_error_rejects = async (
	promise: Promise<unknown>,
	kind: FsErrorKind
): Promise<FsError> => {
	try {
		await promise;
	} catch (error) {
		assert.ok(is_fs_error(error, kind), `expected an FsError of kind ${kind}, got ${error}`);
		return error;
	}
	assert.fail(`expected an FsError of kind ${kind}, but it resolved`);
};

export const assert_fs_error_throws = (fn: () => unknown, kind: FsErrorKind): FsError => {
	try {
		fn();
	} catch (error) {
		assert.ok(is_fs_error(error, kind), `expected an FsError of kind ${kind}, got ${error}`);
		return error;
	}
	assert.fail(`expected an FsError of kind ${kind}, but it returned`);
};
