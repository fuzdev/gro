import { basename, dirname, resolve } from 'node:path';
import type { Logger } from '@fuzdev/fuz_util/log.ts';

import type { TaskContext } from '../task.ts';
import type { Args } from '../upgrade.task.ts';
import { to_raw_rest_args } from '../task_args.ts';
import { to_forwarded_argv } from '../forwarded_args.ts';
import { args } from '../args.ts';
import { stderr } from '../stderr.ts';
import { find_cli, spawn_cli, spawn_result_is_ok, to_spawn_result_message } from '../cli.ts';
import {
	install_with_cache_healing_or_throw,
	to_install_programs
} from '../npm_install_helpers.ts';
import { NPM_CLI } from '../constants.ts';
import { git_pull, to_git_program, type GitOrigin } from '../git.ts';
import {
	package_json_extract_dependencies,
	package_json_load,
	type PackageJsonDep
} from '../package_json.ts';
import { TaskError } from '../task_error.ts';
import { fs } from '../fs.ts';
import { create_fs_paths, type FsPaths } from '../fs_paths.ts';
import { cwd } from '../cwd.ts';
import { env } from '../env.ts';
import { spawn } from '../spawn.ts';
import { escape_controls } from '../escape_controls.ts';
import { shell_quote } from './shell_quote.ts';

/**
 * Runs `gro upgrade`, the body `upgrade.task.ts` imports when the task runs.
 */
export const run_upgrade_task = async ({ task_args, log }: TaskContext<Args>): Promise<void> => {
	const install_programs = to_install_programs(spawn);
	await run_upgrade(
		task_args,
		{ forwarded_npm_argv: to_forwarded_argv(NPM_CLI, to_raw_rest_args(args)) },
		{
			fs_paths: create_fs_paths(fs, { cwd: cwd(), home: env.get('HOME') }),
			// reaches the remote and the user's credential helpers, so the whole environment
			git_pull: (origin) => git_pull(to_git_program(spawn, { pass_env: 'all' }), origin),
			install: (options) =>
				install_with_cache_healing_or_throw(install_programs, { ...options, log, stderr }),
			sync: async () => {
				// in a new process to pick up any changes after installing, avoiding some errors
				const gro = find_cli(spawn, 'gro', { pass_env: 'all' });
				if (!gro) return;
				const sync_result = await spawn_cli(gro, ['sync']); // don't install because we do above
				if (!spawn_result_is_ok(sync_result)) {
					throw new TaskError(
						`the upgrade is installed, but \`gro sync\` failed: ${to_spawn_result_message(sync_result)}`
					);
				}
			},
			log
		}
	);
};

/**
 * The data `run_upgrade` takes beside its args.
 */
export interface UpgradeOptions {
	/**
	 * The CLI's args for npm, forwarded to each install.
	 */
	forwarded_npm_argv: Array<string>;
}

/**
 * What `run_upgrade` reaches, built by `run_upgrade_task`.
 */
export interface UpgradeDeps {
	/**
	 * Reads `package.json` and removes what `--delete_node_modules` and `--delete_lockfile` name.
	 */
	fs_paths: FsPaths;
	git_pull: (origin: GitOrigin) => Promise<void>;
	/**
	 * Runs `npm install` with `install_args`, as `install_with_cache_healing_or_throw` does.
	 */
	install: (options: {
		install_args?: ReadonlyArray<string>;
		heal_cache?: boolean;
	}) => Promise<void>;
	/**
	 * Runs `gro sync` in a new process, when a Gro is found.
	 */
	sync: () => Promise<void>;
	log: Logger;
}

/**
 * `gro upgrade`'s body: refuses a path to delete before anything is pulled or deleted,
 * and a bad `--only` after the pull and before anything is deleted,
 * then deletes, installs, and syncs, each as its args say.
 * @param args - the task's parsed args
 * @param options - npm's forwarded args
 * @param deps - the project's boundary, git, npm, the new process's sync, and the log
 * @throws `TaskError` - when rest args and `--only` are both given, when a path to delete
 * resolves outside the project, and when `--only` names a dep `package.json` doesn't declare,
 * read after the pull when there is one
 */
export const run_upgrade = async (
	args: Args,
	options: UpgradeOptions,
	deps: UpgradeDeps
): Promise<void> => {
	const {
		_,
		origin,
		force,
		pull,
		delete_node_modules,
		node_modules_path,
		delete_lockfile,
		lockfile_path,
		dry
	} = args;
	const only = [...new Set(args.only)];
	const { forwarded_npm_argv } = options;
	const { fs_paths, log } = deps;

	if (_.length && only.length) {
		throw new TaskError('Cannot call `gro upgrade` with both rest args and --only.');
	}

	// refused before the pull and the deletes, which nothing undoes
	const node_modules_entry = delete_node_modules
		? await to_project_entry(fs_paths, node_modules_path, '--node_modules_path')
		: null;
	const lockfile_entry = delete_lockfile
		? await to_project_entry(fs_paths, lockfile_path, '--lockfile_path')
		: null;

	// TODO maybe a different task that pulls and does other things, like `gro ready`
	if (pull && !dry) await deps.git_pull(origin);

	// checked against `package.json` as the pull leaves it, which may declare a dep `--only` names,
	// and before the deletes
	const all_deps = package_json_extract_dependencies(await package_json_load(fs_paths));
	const upgraded_deps = only.length
		? all_deps.filter((d) => only.includes(d.name))
		: all_deps.filter((d) => !_.includes(d.name));
	if (only.length && only.length !== upgraded_deps.length) {
		throw new TaskError(
			`Some deps to upgrade were not found: ${only
				.filter((o) => !upgraded_deps.find((d) => d.name === o))
				.map(escape_controls)
				.join(', ')}`
		);
	}

	if (node_modules_entry !== null) {
		log.info(
			dry ? 'dry run, keeping node_modules at' : 'deleting node_modules at',
			node_modules_path
		);
		if (!dry) {
			await fs_paths.project.remove(node_modules_entry, { recursive: true, missing_ok: true });
		}
	}

	if (lockfile_entry !== null) {
		log.info(dry ? 'dry run, keeping lockfile at' : 'deleting lockfile at', lockfile_path);
		if (!dry) await fs_paths.project.remove(lockfile_entry, { missing_ok: true });
	}

	const upgrade_items = to_upgrade_items(upgraded_deps);

	log.info(`upgrading:`, upgrade_items.join(' '));

	const install_args = [...upgrade_items];
	if (dry) {
		install_args.push('--dry-run');
		log.info(`deps`, upgraded_deps);
	}
	if (force) {
		install_args.push('--force');
	}
	install_args.push(...forwarded_npm_argv);
	await deps.install({ install_args, heal_cache: !dry });

	// TODO @many this relies on npm behavior that changed in v11
	// If we deleted the lockfile or node modules, `npm install` again
	// to fix a recurring npm bug getting the lockfile to its final state.
	if (!dry && (delete_node_modules || delete_lockfile)) {
		log.info(`installing again to fix npm lockfile bugs`);
		await deps.install({});
	}

	if (dry) return;

	await deps.sync();
};

/**
 * The entry a path to delete names, beneath the project: its parent resolved with symlinks
 * followed must be the project or inside it, and the entry itself, a symlink removed as
 * itself, can't be the project. Anything else is refused, so these flags never delete
 * outside the project.
 */
const to_project_entry = async (fs_paths: FsPaths, path: string, flag: string): Promise<string> => {
	const resolved = resolve(fs_paths.project.path, path);
	const name = basename(resolved);
	const parent = name ? await fs_paths.open_path(dirname(resolved)) : null;
	if (parent === null || parent.dir !== fs_paths.project) {
		throw new TaskError(
			`\`${flag} ${shell_quote(path)}\` resolves outside the project, and \`gro upgrade\` deletes only inside it`
		);
	}
	return parent.path ? parent.path + '/' + name : name;
};

// the words that start a version's prerelease, like `next` in `^2.0.0-next.3` and `rc` in
// `19.0.0-rc-66855b96-20241106`, which npm publishes under a tag of that name by convention,
// digits kept where a dot ends them, like `next14` in `1.0.0-next14.2`
const PRERELEASE_TAG_MATCHER =
	/^[\^~><=\s]*v?\d[^\s+-]*-([a-z][a-z\d]*(?=\.)|[a-z]+(?:-[a-z]+(?![a-z\d]))*)/i;
// a tag in place of a version, like `next`, and not a range npm reads, like `x` or `v1`
const TAG_MATCHER = /^(?!v?(?:\d+|x)(?:\.|$))[a-z][\w.-]*$/i;
// a version no registry resolves, a protocol's (`file:`, `link:`, `workspace:`, `git+ssh:`,
// `github:`, an `npm:` alias) or a path or `user/repo`, which no range or tag holds
const NON_REGISTRY_VERSION_MATCHER = /[:/]/;

const to_upgrade_items = (deps: Array<PackageJsonDep>): Array<string> =>
	deps.map((dep) => {
		// installed as declared: `latest` would replace it with the registry's package,
		// or move it off the tag it follows
		if (NON_REGISTRY_VERSION_MATCHER.test(dep.version) || TAG_MATCHER.test(dep.version)) {
			return dep.name + '@' + dep.version;
		}
		const prerelease_tag = PRERELEASE_TAG_MATCHER.exec(dep.version)?.[1];
		if (prerelease_tag !== undefined) return dep.name + '@' + prerelease_tag;
		return dep.name + '@latest';
	});
