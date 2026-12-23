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
 * Env vars that tell npm to skip devDependencies. We strip these from the
 * install subprocess env because gro's install step exists to make the project
 * buildable, and the build needs devDeps (TypeScript, Vite, svelte-kit's
 * adapter packages, etc.). Inheriting `NODE_ENV=production` from the shell
 * prunes those packages and then `gro build` fails on the very next step with
 * an opaque "Cannot find package" error.
 *
 * Users who genuinely want a production-pruned install run it themselves
 * (e.g. `npm ci --omit=dev`) outside the Gro pipeline.
 */
const PRUNE_TRIGGERING_ENV_VARS = ['NODE_ENV', 'npm_config_production', 'npm_config_omit'] as const;

/**
 * The grant of the program that runs an install, a builtin's `npm_cli` role:
 * `npm`, with every host variable but the pruning ones.
 * The pruning names are absent, not set to empty, as an empty `NODE_ENV` is a different value to
 * a lifecycle script, and the host's `LC_ALL` stays exactly as it is, unset included,
 * since an empty one changes the locale a Node lifecycle script gets.
 */
export const NPM_CLI_PROGRAM_GRANT = {
	name: NPM_CLI,
	pass_env: 'all',
	omit_env: PRUNE_TRIGGERING_ENV_VARS
} as const satisfies BuiltinProgramGrant;

/**
 * The `InstallPrograms` of a root, building npm from its spawn
 * with `NPM_CLI_PROGRAM_GRANT`'s environment.
 * @param spawn - the root's spawn host module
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
 * Checks if an npm install failure is caused by stale cache (ETARGET).
 *
 * Detects the several shapes npm uses for "the requested version isn't there":
 * `code ETARGET`, `ETARGET`, `notarget`, and `No matching version found`.
 *
 * @param message - the short outcome string (e.g. `code 1`)
 * @param stderr - the captured stderr of the failed command
 * @returns `true` when the failure looks like an ETARGET-class staleness error
 */
export const is_etarget_error = (message: string, stderr: string): boolean => {
	const combined = `${message} ${stderr}`.toLowerCase();
	return (
		combined.includes('etarget') ||
		combined.includes('notarget') ||
		combined.includes('no matching version found')
	);
};

/**
 * Result of one install or cache-clean attempt.
 */
export interface NpmCommandResult {
	ok: boolean;
	/** captured stderr; the default runner also tees this live to the terminal */
	stderr: string;
	/** short human-readable outcome, e.g. `code 1` or the `SpawnError` message */
	detail: string;
}

/**
 * Runs an npm command and reports `ok` plus captured stderr. Injected
 * by `install_with_cache_healing` for testing; the default implementation
 * spawns a real subprocess.
 */
export type NpmCommandRunner = (
	program: SpawnProgram,
	args: ReadonlyArray<string>
) => Promise<NpmCommandResult>;

/**
 * Default runner: streams the subprocess live while capturing stderr so an
 * ETARGET-class failure can be detected. `stdin`/`stdout` inherit (live npm
 * output); `stderr` is teed to `tee_stderr`, each write awaited, and accumulated.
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
 * Options for `install_with_cache_healing`,
 * with `stderr` for the default runner to tee to, or an injected `run` instead.
 */
export type InstallCacheHealingOptions = InstallCacheHealingBaseOptions &
	(
		| {
				/** where the default runner tees the install's stderr, `stderr` at a root */
				stderr: ProcessOutput;
				run?: undefined;
		  }
		| {
				stderr?: undefined;
				/** a command runner injected for tests, instead of the live-teeing default */
				run: NpmCommandRunner;
		  }
	);

export interface InstallCacheHealingBaseOptions {
	/** logger for cache-heal progress */
	log?: Logger;
	/**
	 * Extra args appended after `install`, e.g. package specs and flags for
	 * `gro upgrade` (`['foo@latest', '--force']`) or a single dep for
	 * `gro changeset` (`['-D', '@changesets/changelog-git']`). The same args are
	 * reused on the post-cache-clean retry.
	 */
	install_args?: ReadonlyArray<string>;
	/**
	 * Whether an ETARGET-class failure may clean npm's cache and retry. Defaults to `true`.
	 * A dry run passes `false`, since the clean acts on the machine whatever the install does.
	 */
	heal_cache?: boolean;
}

/**
 * Installs dependencies, self-healing the stale-cache (ETARGET) failure mode.
 *
 * **Strategy:**
 * 1. First attempt: `npm install [...install_args]`.
 * 2. On an ETARGET-class failure (stale cache): `npm cache clean --force`
 *    then retry the same install once.
 * 3. On any other failure, or with `heal_cache: false`, return immediately without healing.
 *
 * **Why ETARGET happens:** right after a dependency is published and the
 * registry has propagated, npm's local cache may still hold stale
 * "404"/no-version metadata for it; clearing the cache forces a fresh metadata
 * fetch. This makes installs safe to run immediately after publishing an
 * upstream package, e.g. picking up a just-released dep in a
 * dependency-ordered publish chain, or `gro upgrade`-ing to a fresh `@latest`.
 *
 * The env is `NPM_CLI_PROGRAM_GRANT`'s so the build's devDependencies survive,
 * and the program is pinned once, for the install and its retry.
 *
 * @param programs - builds npm with the install's environment
 * @param options - stderr, logger, extra install args, and an injectable runner
 * @returns the result of the (possibly retried) install
 */
export const install_with_cache_healing = async (
	programs: InstallPrograms,
	options: InstallCacheHealingOptions
): Promise<NpmCommandResult> => {
	const { log, install_args = [], heal_cache = true } = options;
	const run = options.run ?? create_npm_command_runner(options.stderr);
	let program: SpawnProgram;
	try {
		program = programs.program();
	} catch (error) {
		if (is_spawn_error(error)) return { ok: false, stderr: '', detail: format_error_detail(error) };
		throw error;
	}
	const install_command_args = ['install', ...install_args];

	const first = await run(program, install_command_args);
	if (first.ok) return first;

	// heal only ETARGET-class failures, any other is surfaced as-is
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
 * Installed versions of the running Gro and the packages it depends on, keyed
 * by package name, with `null` for a package that isn't installed.
 */
export type GroPackageVersions = Map<string, string | null>;

/**
 * Reads the `package.json` of the installed package at `dir`, which the install being checked
 * may have left broken, so one that can't be read counts as none.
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
 * Reads the installed versions of the Gro package at `gro_dir` and its
 * dependencies and peer dependencies, as they sit in `node_modules`. These are
 * the packages a running Gro has loaded, so comparing snapshots from before and
 * after an install tells whether the process is now stale.
 * Read from disk, not through the module system, whose cache keeps what it first loaded.
 *
 * @param fs_paths - opens the `package.json` files, beneath the project or not
 * @param gro_dir - the Gro package directory, usually the running Gro's, `TaskContext`'s `gro.dir`
 * @param names - more packages to read beside the ones Gro's `package.json` names,
 *   so an after-install snapshot covers the deps an upgraded Gro dropped
 * @returns the versions keyed by package name, `@fuzdev/gro` included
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
 * Lists the packages whose installed version differs between two snapshots,
 * formatted as the name, the version before, an arrow, and the version after,
 * sorted by name.
 *
 * @param before - the snapshot from before the install
 * @param after - the snapshot from after the install
 * @returns one line per changed package, empty when nothing changed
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
 * Options for `install_with_cache_healing_or_throw`,
 * with `fs_paths` and `gro_dir` exactly when `throw_if_gro_packages_changed` is set.
 */
export type InstallOrThrowOptions = InstallCacheHealingOptions & {
	/** clause appended after the command in the error, e.g. `'after version bump'` */
	context?: string;
} & (
		| { throw_if_gro_packages_changed?: false; fs_paths?: undefined; gro_dir?: undefined }
		| {
				/**
				 * Throw a `TaskError` when the install changed the installed version of Gro
				 * or any of its dependencies. Set it when the task keeps running in this
				 * process after installing (invoking other tasks, running gen), since this
				 * process has the old versions loaded, and modules it imports afterward come
				 * from the new ones, a mix that can fail in confusing ways. Rerunning the
				 * command starts a process that loads only the new versions.
				 */
				throw_if_gro_packages_changed: true;
				/** reads the installed versions, as `gro_package_versions_load` does */
				fs_paths: FsPaths;
				/** the Gro package directory to check, the running Gro's, `TaskContext`'s `gro.dir` */
				gro_dir: string;
		  }
	);

/**
 * `install_with_cache_healing` that throws a `TaskError` on failure instead of
 * returning the result, the shape every task callsite wants. The thrown
 * message names the exact command (including `install_args`), an optional
 * `context` clause, and the failure `detail`.
 *
 * @param programs - builds npm with the install's environment
 * @param options - same as `install_with_cache_healing`, plus the error's
 *   `context` clause and the `throw_if_gro_packages_changed` check
 * @throws TaskError when the install fails, even after a cache-heal retry, or
 *   with `throw_if_gro_packages_changed`, when it changed Gro or its dependencies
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
	const command = shell_quote_args(['install', ...(options.install_args ?? [])]);
	if (!result.ok) {
		const context = options.context ? ` ${options.context}` : '';
		const detail = result.detail ? `: ${result.detail}` : '';
		throw new TaskError(`Failed \`npm ${command}\`${context}${detail}`);
	}
	if (!before || !checked) return;
	const after = await gro_package_versions_load(checked.fs_paths, checked.gro_dir, before.keys());
	const changed = gro_package_versions_diff(before, after);
	if (changed.length === 0) return;
	throw new TaskError(
		`\`npm ${command}\` updated Gro or its dependencies, which this process already loaded,` +
			` so re-run the command to continue with the new versions:\n  ${changed.join('\n  ')}`
	);
};
