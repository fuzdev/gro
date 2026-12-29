import type { Logger } from '@fuzdev/fuz_util/log.ts';
import type { PackageJson } from '@fuzdev/fuz_util/package_json.ts';
import { st } from '@fuzdev/fuz_util/print.ts';

import { is_task_error, TaskError } from './task_error.ts';
import { posix_dirname, posix_join } from '@fuzdev/fuz_util/path.ts';
import { spawn_result_is_ok, to_spawn_result_message } from './cli.ts';
import type { Spawn, SpawnProgram } from './spawn.ts';
import type { BuiltinProgramGrant } from './builtin_host.ts';
import { NPM_CLI } from './constants.ts';
import { is_spawn_error } from './spawn_error.ts';
import { is_fs_error } from './fs_error.ts';
import { PACKAGE_JSON_EMPTY, package_json_load } from './package_json.ts';
import type { FsPaths } from './fs_paths.ts';
import type { ProcessOutput } from './stdout.ts';
import { format_error_detail } from './error_detail.ts';
import { shell_quote_args } from './internal/shell_quote.ts';

/**
 * What every install starts with. The build needs devDependencies, and npm skips them when
 * `omit`, `only`, or `production` says so in the environment or an npmrc; `--include=dev` wins
 * over each, a later `--omit=dev` too.
 * An install without them is run outside Gro, like `npm ci --omit=dev`.
 */
const INSTALL_BASE_ARGS = ['install', '--include=dev'] as const;

const to_install_command_args = (install_args: ReadonlyArray<string> = []): Array<string> => [
	...INSTALL_BASE_ARGS,
	...install_args
];

/**
 * Env vars an install drops for its lifecycle scripts: `NODE_ENV`, which they'd inherit, and two
 * that have npm set it to `production` for them, though `INSTALL_BASE_ARGS` has npm install the
 * devDependencies. An npmrc or another spelling, like `NPM_CONFIG_OMIT=dev`, still has npm set it.
 */
const PRUNE_TRIGGERING_ENV_VARS = ['NODE_ENV', 'npm_config_production', 'npm_config_omit'] as const;

/**
 * The grant of the program that runs an install, a builtin's `npm_cli` role:
 * `npm`, with every host variable but those in `PRUNE_TRIGGERING_ENV_VARS`.
 * Those are absent, not set to empty, as an empty `NODE_ENV` is a different value to
 * a lifecycle script.
 */
export const NPM_CLI_PROGRAM_GRANT = {
	name: NPM_CLI,
	pass_env: 'all',
	omit_env: PRUNE_TRIGGERING_ENV_VARS
} as const satisfies BuiltinProgramGrant;

/**
 * The `InstallPrograms` of a root, building npm from its spawn host module
 * with `NPM_CLI_PROGRAM_GRANT`'s environment.
 */
export const to_install_programs = (spawn: Spawn): InstallPrograms => ({
	program: () =>
		spawn.program(NPM_CLI_PROGRAM_GRANT.name, {
			pass_env: NPM_CLI_PROGRAM_GRANT.pass_env,
			omit_env: NPM_CLI_PROGRAM_GRANT.omit_env
		})
});

/**
 * What builds npm, the program that runs an install:
 * a builtin's `host.programs` granted `NPM_CLI_PROGRAM_GRANT`, or `to_install_programs` at a root.
 */
export interface InstallPrograms {
	/**
	 * @throws `SpawnError` - when the program can't be resolved or isn't granted
	 */
	program(): SpawnProgram;
}

/**
 * Whether a failed npm command says that a requested version doesn't exist, as it does when
 * npm's cache is stale: its text holds `ETARGET`, `notarget`, or `No matching version found`,
 * in any case. A version that was never published reads the same.
 * @param detail - how the command ended, `NpmCommandResult.detail`
 */
export const is_etarget_error = (detail: string, stderr: string): boolean => {
	const combined = `${detail} ${stderr}`.toLowerCase();
	return (
		combined.includes('etarget') ||
		combined.includes('notarget') ||
		combined.includes('no matching version found')
	);
};

export interface NpmCommandResult {
	ok: boolean;
	/** The command's stderr, empty when npm didn't start. */
	stderr: string;
	/**
	 * How the command ended, like `code 1`, or why it didn't start, a `SpawnError`'s message
	 * with its causes.
	 */
	detail: string;
}

/**
 * Runs an npm command, resolving with `ok: false` when it fails.
 */
export type NpmCommandRunner = (
	program: SpawnProgram,
	args: ReadonlyArray<string>
) => Promise<NpmCommandResult>;

/**
 * The default runner: npm inherits `stdin` and `stdout`, and its stderr is captured
 * and written live to `tee_stderr`. When that write throws, npm is stopped and the runner rejects.
 */
const create_npm_command_runner =
	(tee_stderr: ProcessOutput): NpmCommandRunner =>
	async (program, args) => {
		let child;
		try {
			child = await program.start(args, { stdio: ['inherit', 'inherit', 'pipe'] });
		} catch (error) {
			if (is_spawn_error(error))
				return { ok: false, stderr: '', detail: format_error_detail(error) };
			throw error;
		}
		const decoder = new TextDecoder();
		let stderr = '';
		try {
			for await (const chunk of child.stderr!) {
				stderr += decoder.decode(chunk, { stream: true });
				await tee_stderr.write(chunk);
			}
		} catch (error) {
			// or npm keeps writing `node_modules` after the caller sees the failure
			await child[Symbol.asyncDispose]();
			throw error;
		}
		stderr += decoder.decode();
		const result = await child.closed;
		return {
			ok: spawn_result_is_ok(result),
			stderr,
			detail: to_spawn_result_message(result)
		};
	};

/**
 * Takes `stderr` or `run`, not both.
 */
export type InstallCacheHealingOptions = InstallCacheHealingBaseOptions &
	(
		| {
				/** Where npm's stderr is written live, a root's `stderr`. */
				stderr: ProcessOutput;
				run?: undefined;
		  }
		| {
				stderr?: undefined;
				/** Runs each npm command in place of the default runner, for tests. */
				run: NpmCommandRunner;
		  }
	);

export interface InstallCacheHealingBaseOptions {
	/** Told when the cache is cleaned, and when the retry then succeeds. */
	log?: Logger;
	/**
	 * Args after `install --include=dev`, package specs and flags, like `['foo@latest', '--force']`.
	 */
	install_args?: ReadonlyArray<string>;
	/**
	 * Whether a failure that `is_etarget_error` matches may clean npm's cache and retry.
	 * A dry run passes `false`, since the clean acts on the machine whatever the install does.
	 * @default true
	 */
	heal_cache?: boolean;
}

/**
 * Runs `npm install --include=dev`, and when it fails for a missing version (`is_etarget_error`),
 * cleans npm's cache with `npm cache clean --force` and retries once. Right after a package is
 * published, the cache can still hold metadata from before it, which the clean clears.
 *
 * @returns the result of the last command run: the first install, the clean when that fails,
 * or the retry; `ok` is `false` when npm can't be resolved or started, too
 * @throws `StdioError` - when `stderr.write` does, once npm is stopped
 */
export const install_with_cache_healing = async (
	programs: InstallPrograms,
	options: InstallCacheHealingOptions
): Promise<NpmCommandResult> => {
	const { log, install_args, heal_cache = true } = options;
	const run = options.run ?? create_npm_command_runner(options.stderr);
	let program: SpawnProgram;
	try {
		program = programs.program();
	} catch (error) {
		if (is_spawn_error(error)) return { ok: false, stderr: '', detail: format_error_detail(error) };
		throw error;
	}
	const install_command_args = to_install_command_args(install_args);

	const first = await run(program, install_command_args);
	if (first.ok) return first;

	if (!heal_cache || !is_etarget_error(first.detail, first.stderr)) {
		return first;
	}

	log?.warn(st('yellow', 'ETARGET detected \u2014 running `npm cache clean --force` and retrying'));

	const cache_clean = await run(program, ['cache', 'clean', '--force']);
	if (!cache_clean.ok) {
		return {
			ok: false,
			stderr: cache_clean.stderr,
			detail: `\`npm cache clean --force\` failed: ${cache_clean.detail}`
		};
	}

	const retry = await run(program, install_command_args);
	if (retry.ok) {
		log?.info(st('green', 'dependencies installed after cache heal'));
	}
	return retry;
};

/**
 * Installed versions of a Gro package and the packages it depends on, keyed
 * by package name, with `null` for one with no version to read, as when it isn't installed
 * or its `package.json` can't be read.
 */
export type GroPackageVersions = Map<string, string | null>;

/**
 * Reads the `package.json` of the installed package at `dir`. The install being checked
 * may have left it broken, so one that can't be read counts as none.
 */
const installed_package_json_load = async (
	fs_paths: FsPaths,
	dir: string
): Promise<PackageJson> => {
	try {
		return await package_json_load(fs_paths, dir, undefined, false);
	} catch (error) {
		if (is_task_error(error) || is_fs_error(error)) return PACKAGE_JSON_EMPTY;
		throw error;
	}
};

/**
 * Reads the installed version of `name` as Node would resolve it from `from_dir`,
 * searching each `node_modules` up to the filesystem root.
 */
const installed_version_load = async (
	fs_paths: FsPaths,
	name: string,
	from_dir: string
): Promise<string | null> => {
	let dir = from_dir;
	for (;;) {
		const { version } = await installed_package_json_load(
			fs_paths,
			posix_join(dir, 'node_modules', name)
		);
		if (version) return version;
		const parent = posix_dirname(dir);
		if (parent === dir) return null;
		dir = parent;
	}
};

/**
 * Reads from disk the installed versions of the Gro package at `gro_dir` and of its dependencies
 * and peer dependencies. A running Gro may have loaded any of them, so comparing snapshots from
 * before and after an install (`gro_package_versions_diff`) tells whether the process may be stale.
 *
 * @param gro_dir - the Gro package directory, usually the running Gro's, `TaskContext`'s `gro.dir`
 * @param names - more packages to read beside the ones Gro's `package.json` names,
 *   so an after-install snapshot covers the deps an upgraded Gro dropped
 */
export const gro_package_versions_load = async (
	fs_paths: FsPaths,
	gro_dir: string,
	names: Iterable<string> = []
): Promise<GroPackageVersions> => {
	const versions: GroPackageVersions = new Map();
	const gro_package_json = await installed_package_json_load(fs_paths, gro_dir);
	versions.set('@fuzdev/gro', gro_package_json.version || null);
	const dep_names = new Set([
		...Object.keys(gro_package_json.dependencies ?? {}),
		...Object.keys(gro_package_json.peerDependencies ?? {}),
		...names
	]);
	dep_names.delete('@fuzdev/gro');
	await Promise.all(
		Array.from(dep_names, async (name) => {
			versions.set(name, await installed_version_load(fs_paths, name, gro_dir));
		})
	);
	return versions;
};

/**
 * The packages whose installed version changed between two snapshots, sorted by
 * name, a line for each with both versions. A missing version reads `none`.
 */
export const gro_package_versions_diff = (
	before: GroPackageVersions,
	after: GroPackageVersions
): Array<string> => {
	const changed: Array<string> = [];
	for (const name of new Set([...before.keys(), ...after.keys()])) {
		const a = before.get(name) ?? null;
		const b = after.get(name) ?? null;
		if (a !== b) changed.push(`${name} ${a ?? 'none'} \u2192 ${b ?? 'none'}`);
	}
	return changed.sort();
};

/**
 * Takes `fs_paths` and `gro_dir` exactly when `throw_if_gro_packages_changed` is set.
 */
export type InstallOrThrowOptions = InstallCacheHealingOptions & {
	/** A clause after the command in the error, like `'after version bump'`. */
	context?: string;
} & (
		| { throw_if_gro_packages_changed?: false; fs_paths?: undefined; gro_dir?: undefined }
		| {
				/**
				 * Throws when the install changed the installed version of Gro or of any of its
				 * dependencies or peer dependencies. Set it when the task keeps running in this
				 * process after installing (invoking other tasks, running gen): the process may
				 * have loaded the old versions, and modules it imports afterward come from the
				 * new ones, a mix that can fail in confusing ways.
				 */
				throw_if_gro_packages_changed: true;
				/** Reads the installed versions. */
				fs_paths: FsPaths;
				/** The Gro package directory to check, the running Gro's, `TaskContext`'s `gro.dir`. */
				gro_dir: string;
		  }
	);

/**
 * `install_with_cache_healing`, throwing in place of a failed result.
 * @throws TaskError when the install fails, naming the command and how it failed, or, with
 *   `throw_if_gro_packages_changed`, when it succeeds and changed one of those packages
 */
export const install_with_cache_healing_or_throw = async (
	programs: InstallPrograms,
	options: InstallOrThrowOptions
): Promise<void> => {
	const checked = options.throw_if_gro_packages_changed ? options : null;
	const before = checked
		? await gro_package_versions_load(checked.fs_paths, checked.gro_dir)
		: null;
	const result = await install_with_cache_healing(programs, options);
	const command = shell_quote_args([NPM_CLI, ...to_install_command_args(options.install_args)]);
	if (!result.ok) {
		const context = options.context ? ` ${options.context}` : '';
		const detail = result.detail ? `: ${result.detail}` : '';
		throw new TaskError(`Failed \`${command}\`${context}${detail}`);
	}
	if (!before || !checked) return;
	const after = await gro_package_versions_load(checked.fs_paths, checked.gro_dir, before.keys());
	const changed = gro_package_versions_diff(before, after);
	if (changed.length === 0) return;
	throw new TaskError(
		`\`${command}\` updated Gro or its dependencies, which this process already loaded,` +
			` so re-run the command to continue with the new versions:\n  ${changed.join('\n  ')}`
	);
};
