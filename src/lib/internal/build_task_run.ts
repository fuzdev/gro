import { st } from '@fuzdev/fuz_util/print.ts';
import type { Logger } from '@fuzdev/fuz_util/log.ts';

import type { TaskContext } from '../task.ts';
import { type Args, GIT_SHORT_HASH_LENGTH } from '../build.task.ts';
import { TaskError, is_reported_error, is_task_error } from '../task_error.ts';
import { format_error_detail } from '../error_detail.ts';
import { GRO_CONFIG_FILENAME } from '../constants.ts';
import { Plugins, to_plugin_context, type PluginHost } from '../plugin.ts';
import { clean_fs } from '../clean_fs.ts';
import {
	is_build_cache_valid,
	create_build_cache_metadata,
	save_build_cache_metadata,
	discover_build_output_dirs,
	BUILD_CACHE_METADATA_PATH
} from '../build_cache.ts';
import { load_build_cache_dependencies } from '../build_cache_dependencies.ts';
import { fs } from '../fs.ts';
import { is_fs_error } from '../fs_error.ts';
import { create_fs_paths } from '../fs_paths.ts';
import { cwd } from '../cwd.ts';
import { env } from '../env.ts';
import {
	GIT_LOCAL_PASS_ENV,
	git_check_clean_workspace,
	git_current_commit_hash,
	to_git_program
} from '../git.ts';
import { spawn } from '../spawn.ts';
import { runtime_version } from '../runtime_version.ts';
import { import_module_node } from './node_import_module.ts';
import { resolve_gro_module_path } from './node_gro_module_path.ts';

/**
 * Formats a git commit hash for display in logs.
 * Returns '[none]' if hash is null (e.g., not in a git repo).
 */
const format_commit_hash = (hash: string | null): string =>
	hash?.slice(0, GIT_SHORT_HASH_LENGTH) ?? '[none]';

/**
 * The error `gro build` fails with when the calls it starts with reject, once all have settled.
 * The config's failure becomes a `TaskError` naming the config, with the exit code of a
 * `TaskError` the config threw, thrown alone or joined with the others in one `TaskError` that
 * lists each but one already reported, its `cause` an `AggregateError` of every failure.
 * Without the config's, the first failure in the list is thrown as is, for the task runner to
 * report as when it fails alone, and each of the rest is logged here as the runner would print
 * it: an unexpected error with its stack, a `TaskError` by its message alone, and one already
 * reported not at all. When the config failed, a stack is logged here for each unexpected error,
 * the config's naming its frame, as the thrown `TaskError` prints none.
 * @param results - the other calls' results, in the order they're listed on failure
 * @param config_hash_result - the config hash's result, listed last
 * @param log - logs the failures the thrown error won't print
 */
const to_setup_error = (
	results: Array<PromiseSettledResult<unknown>>,
	config_hash_result: PromiseSettledResult<string>,
	log: Logger
): unknown => {
	const failures: Array<unknown> = [];
	for (const result of results) {
		if (result.status === 'rejected') failures.push(result.reason);
	}
	if (config_hash_result.status !== 'rejected') {
		for (const failure of failures.slice(1)) {
			if (is_unexpected_error(failure)) log.error(failure);
			else if (!is_reported_error(failure) && is_task_error(failure)) log.error(failure.message);
		}
		return failures[0];
	}
	for (const failure of failures) {
		if (is_unexpected_error(failure)) log.error(failure);
	}
	const error: unknown = config_hash_result.reason;
	if (is_unexpected_error(error)) log.error(error);
	// the only one that can name an exit code, a `TaskError` the config threw
	const exit_code = is_task_error(error) ? error.exit_code : undefined;
	// the project's config failed, not the install, so the reason names it
	const config_failure = new TaskError(
		`\`build_cache_config\` in \`${GRO_CONFIG_FILENAME}\` failed: ${format_error_detail(error)}`,
		{ cause: error, exit_code }
	);
	if (failures.length === 0) return config_failure;
	failures.push(config_failure);
	return new TaskError(
		`\`gro build\` failed before building:\n${failures
			.filter((failure) => !is_reported_error(failure))
			.map((failure) => (is_task_error(failure) ? failure.message : format_error_detail(failure)))
			.join('\n')}`,
		{ cause: new AggregateError(failures), exit_code }
	);
};

// an error the task runner would print with its stack
const is_unexpected_error = (error: unknown): boolean =>
	!is_task_error(error) && !is_reported_error(error);

/**
 * Runs `gro build`, the body `build.task.ts` imports when the task runs.
 */
export const run_build_task = async (ctx: TaskContext<Args>): Promise<void> => {
	const { task_args, invoke_task, log, config, gro } = ctx;
	const { sync, gen, install, force_build, allow_dirty } = task_args;
	const fs_paths = create_fs_paths(fs, { cwd: cwd(), home: env.get('HOME') });
	// only reads the local repo, so the named set is all it needs
	const git = to_git_program(spawn, { pass_env: GIT_LOCAL_PASS_ENV });
	const cache_deps = { fs_paths, log, git };

	if (sync || install) {
		if (!sync) log.warn('sync is false but install is true, so ignoring the sync option');
		await invoke_task('sync', { install, gen: false });
	}

	if (gen) {
		await invoke_task('gen');
	}

	// Batch git calls upfront for performance (spawning processes is expensive),
	// and load the key components once so the check and the save agree;
	// the config's hash loads on every build, before any plugin runs,
	// so a broken `build_cache_config` fails a dirty or forced build too.
	// Each settles first, so a config failure is reported with any others.
	const [workspace_result, commit_result, dependencies_result, config_hash_result] =
		await Promise.allSettled([
			git_check_clean_workspace(git),
			git_current_commit_hash(git),
			load_build_cache_dependencies(fs_paths, gro.version, runtime_version),
			config.load_build_cache_config_hash()
		]);
	if (
		workspace_result.status === 'rejected' ||
		commit_result.status === 'rejected' ||
		dependencies_result.status === 'rejected' ||
		config_hash_result.status === 'rejected'
	) {
		throw to_setup_error(
			[workspace_result, commit_result, dependencies_result],
			config_hash_result,
			log
		);
	}
	const workspace_status = workspace_result.value;
	const initial_commit = commit_result.value;
	const cache_dependencies = dependencies_result.value;
	const build_cache_config_hash = config_hash_result.value;
	const workspace_dirty = !!workspace_status;

	// Check build cache unless force_build is set or workspace is dirty
	if (!workspace_dirty && !force_build) {
		const cache_valid = await is_build_cache_valid(cache_deps, {
			build_cache_config_hash,
			dependencies: cache_dependencies,
			git_commit: initial_commit
		});
		if (cache_valid) {
			log.info(
				st('cyan', 'skipping build, cache is valid'),
				st('gray', '(use --force_build to rebuild)')
			);
			return;
		}
	} else if (workspace_dirty) {
		// IMPORTANT: When workspace is dirty, we delete cache AND all outputs to prevent stale state.
		// Rationale: Uncommitted changes could be reverted, leaving cached outputs from reverted code.
		// This conservative approach prioritizes safety over convenience during development.
		try {
			await fs_paths.remove_path(BUILD_CACHE_METADATA_PATH, { missing_ok: true });
		} catch (error) {
			// `.gro` as a file means there's no cache to remove
			if (!is_fs_error(error, 'not_a_directory')) throw error;
		}

		// Delete all build output directories
		const build_dirs = await discover_build_output_dirs(fs_paths);
		await Promise.all(
			build_dirs.map((dir) => fs_paths.remove_path(dir, { recursive: true, missing_ok: true }))
		);

		log.info(st('yellow', 'workspace has uncommitted changes - skipping build cache'));
		// Skip clean_fs - already manually cleaned cache and all build outputs above
	} else {
		log.info(st('yellow', 'forcing fresh build, ignoring cache'));
	}

	// Clean build outputs (skip if workspace was dirty - already cleaned manually above)
	if (!workspace_dirty) {
		await clean_fs({ fs_paths }, { dist_dirs: true });
	}

	// a builtin with no grants, so a root: its plugins get the handles it opens,
	// and the Node project loader
	const host: PluginHost = {
		fs_paths,
		env,
		spawn,
		import_module: import_module_node,
		loader_path: resolve_gro_module_path('loader.js')
	};
	const plugins = await Plugins.create(to_plugin_context(ctx, host, false, false));
	await plugins.setup();
	await plugins.adapt();
	await plugins.teardown();

	// Only a build that started clean can be verified or cached. A dirty start has someone
	// mid-edit, and publish and deploy start clean, so a misbehaving build is caught there.
	if (!workspace_dirty) {
		const final_workspace_status = await git_check_clean_workspace(git);
		if (final_workspace_status) {
			if (!allow_dirty) {
				throw new TaskError(
					'Build process modified tracked files or created untracked files.\n\n' +
						'Git status after build:\n' +
						final_workspace_status +
						'\n\n' +
						'Builds should only write to output directories (build/, dist/, etc.).\n' +
						'This usually indicates a plugin or build step is incorrectly modifying source files.'
				);
			}
			log.warn(st('yellow', 'workspace changed during build'), '- cache not saved');
			return;
		}

		// Race condition protection: verify git commit didn't change during build
		const current_commit = await git_current_commit_hash(git);

		if (current_commit !== initial_commit) {
			log.warn(
				st('yellow', 'git commit changed during build'),
				st(
					'gray',
					`(${format_commit_hash(initial_commit)} → ${format_commit_hash(current_commit)})`
				),
				'- cache not saved'
			);
		} else {
			// Commit is stable - safe to save cache
			const metadata = await create_build_cache_metadata(cache_deps, {
				build_cache_config_hash,
				dependencies: cache_dependencies,
				git_commit: initial_commit
			});
			await save_build_cache_metadata(cache_deps, metadata);
			log.debug('Build cache metadata saved');
		}
	}
};
