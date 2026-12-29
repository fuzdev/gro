import { st } from '@fuzdev/fuz_util/print.ts';
import { join, resolve } from 'node:path';

import type { TaskContext } from '../task.ts';
import {
	type Args,
	DEPLOY_CLONE_CONFIG_KEY,
	DEPLOY_SOURCE_BRANCH,
	DEPLOY_TARGET_BRANCH
} from '../deploy.task.ts';
import { is_reported_error, TaskError } from '../task_error.ts';
import {
	assert_git_ref_name,
	git_check_clean_workspace,
	git_checkout,
	git_local_branch_exists,
	git_remote_branch_exists,
	GitOrigin,
	GitBranch,
	git_delete_local_branch,
	git_push_to_create,
	git_current_branch_first_commit_hash,
	git_pull,
	git_fetch,
	git_fetch_force,
	git_check_setting_pull_rebase,
	git_current_branch_name,
	git_current_commit_hash,
	to_git_program
} from '../git.ts';
import { create_paths, print_path } from '../paths.ts';
import { GRO_DIRNAME, GIT_DIRNAME } from '../constants.ts';
import { fs, type FsDir } from '../fs.ts';
import {
	create_fs_paths,
	type FsOpenedPath,
	type FsPaths,
	type FsPathsOptions
} from '../fs_paths.ts';
import { env } from '../env.ts';
import { spawn_result_is_ok } from '../cli.ts';
import { spawn, type SpawnCallOptions, type SpawnProgram } from '../spawn.ts';
import { is_fs_error } from '../fs_error.ts';
import { is_protected_dir, PROTECTED_DIRS_TEXT, to_protected_dirs } from './fs_boundary.ts';
import { gro_dir_ensure } from './gro_dir.ts';
import { cwd } from '../cwd.ts';
import { format_error_detail } from '../error_detail.ts';
import { print_error_with_causes } from './error_report.ts';
import { escape_controls } from '../escape_controls.ts';
import { escape_output } from './escape_output.ts';
import { shell_quote, shell_quote_args } from './shell_quote.ts';

// TODO customize
const dir = cwd();
const paths = create_paths(dir);
const INITIAL_FILE_PATH = '.gitkeep';
const DANGEROUS_BRANCHES = [DEPLOY_SOURCE_BRANCH, 'master'];

export const run_deploy_task = async ({
	task_args,
	log,
	invoke_task
}: TaskContext<Args>): Promise<void> => {
	const {
		source,
		target,
		origin,
		build_dir,
		deploy_dir,
		dry,
		force,
		dangerous,
		reset,
		build,
		sync,
		gen,
		install,
		force_build,
		pull
	} = task_args;

	const fs_paths_options: FsPathsOptions = { cwd: cwd(), home: env.get('HOME') };
	const fs_paths = create_fs_paths(fs, fs_paths_options);
	// a named unconfined phase, `-A`-equivalent: it signs and pushes with the user's git setup
	const git = to_git_program(spawn, { pass_env: 'all' });

	// Checks, those of the args alone first, before any git call
	if (!force && target !== DEPLOY_TARGET_BRANCH) {
		throw new TaskError(
			`Warning! You are deploying to a custom target branch '${escape_controls(target)}',` +
				` instead of the default '${DEPLOY_TARGET_BRANCH}' branch.` +
				` This is destructive to your '${escape_controls(target)}' branch!` +
				` If you understand and are OK with deleting your branch '${escape_controls(target)}',` +
				` both locally and remotely, pass --force to suppress this error.`
		);
	}
	if (!dangerous && DANGEROUS_BRANCHES.includes(target)) {
		throw new TaskError(
			`Warning! You are deploying to a custom target branch '${target}'` +
				` and that appears very dangerous: it is destructive to your '${target}' branch!` +
				` If you understand and are OK with deleting your branch '${target}',` +
				` both locally and remotely, pass --dangerous to suppress this error.`
		);
	}
	assert_git_ref_name(source, 'branch');
	assert_git_ref_name(target, 'branch');
	// the deploy dir is removed, emptied, and run git in below, so before anything changes,
	// it must be somewhere Gro may own, and if it exists, a clone Gro made
	const resolved_deploy_dir = resolve(deploy_dir);
	await assert_deploy_dir_owned(
		git,
		await open_deploy_dir(fs_paths, fs_paths_options, resolved_deploy_dir),
		origin
	);
	const clean_error_message = await git_check_clean_workspace(git);
	if (clean_error_message) {
		throw new TaskError(
			'Deploy failed because the git workspace has uncommitted changes: ' + clean_error_message
		);
	}
	if (!(await git_check_setting_pull_rebase(git))) {
		throw new TaskError(
			'Deploying currently requires `git config --global pull.rebase true`,' +
				' but this restriction could be lifted with more work'
		);
	}

	// Fetch the source branch in the cwd if it's not there
	if (!(await git_local_branch_exists(git, source))) {
		await git_fetch(git, origin, source);
	}

	// Prepare the source branch in the cwd
	await git_checkout(git, source);
	if (pull) {
		await git_pull(git, origin, source);
	}
	if (await git_check_clean_workspace(git)) {
		throw new TaskError(
			'Deploy failed because the local source branch is out of sync with the remote one,' +
				' finish rebasing manually or reset with `git rebase --abort`'
		);
	}

	// Prepare the target branch remotely and locally
	// both resolve the directory at each call, since the steps below remove and recreate it
	const deploy_dir_exists = async (): Promise<boolean> => {
		const opened = await fs_paths.open_path(resolved_deploy_dir);
		return opened.dir.exists(opened.path);
	};
	const to_target_cwd = async (): Promise<SpawnCallOptions> => ({
		cwd: await open_deploy_cwd(fs_paths, resolved_deploy_dir)
	});
	const remote_target_exists = await git_remote_branch_exists(git, origin, target);
	if (remote_target_exists) {
		// Remote target branch already exists, so sync up efficiently

		// First, if the deploy dir exists, attempt to sync it. One in a bad state is deleted,
		// then initialized below as if it hadn't existed. A failed pull fails the deploy.
		if (await deploy_dir_exists()) {
			const target_cwd = await to_target_cwd();
			if (
				(await git_current_commit_hash(git, target_cwd)) === null ||
				target !== (await git_current_branch_name(git, target_cwd))
			) {
				// We're in a bad state because the clone has no commit, as a failed first deploy
				// leaves it on an unborn branch, or the target branch has changed,
				// so delete the directory and continue as if it wasn't there.
				await fs_paths.remove_path(resolved_deploy_dir, { recursive: true });
			} else {
				// in case it's dirty
				const reset_result = await git.run(['reset', '--hard'], await to_target_cwd());
				if (!spawn_result_is_ok(reset_result)) {
					// We're in a bad state because the deploy dir can't be reset,
					// so delete the directory and continue as if it wasn't there.
					log.warn(
						'`git reset --hard` failed in',
						print_path(resolved_deploy_dir, dir),
						'- recreating it'
					);
					await fs_paths.remove_path(resolved_deploy_dir, { recursive: true });
				} else if (!reset) {
					// Skip pulling target branch when resetting (optimization - we reset after anyway)
					await git_pull(git, origin, target, await to_target_cwd());
					if (await git_check_clean_workspace(git, await to_target_cwd())) {
						// The clone still isn't clean,
						// so delete the directory and continue as if it wasn't there.
						await fs_paths.remove_path(resolved_deploy_dir, { recursive: true });
					}
				}
			}
		}

		// Second, initialize the deploy dir if needed.
		// It may not exist, or it may have been deleted after failing to sync above.
		if (!(await deploy_dir_exists())) {
			const local_deploy_branch_exists = await git_local_branch_exists(git, target);
			// a dry deploy leaves an existing local branch as it is, the clone's files get replaced
			if (!dry || !local_deploy_branch_exists) {
				await git_fetch_force(git, origin, target);
			}
			try {
				await clone_deploy_dir(git, fs_paths, origin, target, resolved_deploy_dir);
			} catch (error) {
				if (!local_deploy_branch_exists) {
					try {
						await git_delete_local_branch(git, target);
					} catch (delete_error) {
						// the clone's failure is the one to report, so this one is only logged
						log.error(format_error_detail(delete_error));
					}
				}
				throw error;
			}
			// Clean up if we created the target branch in the cwd
			if (!local_deploy_branch_exists) {
				await git_delete_local_branch(git, target);
			}
		}

		// The reset is local, so a dry deploy pushes nothing, and the final force push publishes it.
		if (reset) {
			const first_commit_hash = await git_current_branch_first_commit_hash(
				git,
				await to_target_cwd()
			);
			const reset_result = await git.run(
				['reset', '--hard', first_commit_hash],
				await to_target_cwd()
			);
			if (!spawn_result_is_ok(reset_result)) {
				throw new TaskError(
					`\`git reset --hard ${first_commit_hash}\` failed resetting the target branch '${target}'` +
						` in ${print_path(resolved_deploy_dir, dir)}, so nothing was pushed - see the output above,` +
						' resolve the failure, then deploy again'
				);
			}
		}
	} else {
		// Remote target branch does not exist, so start from scratch

		// Delete the deploy dir and recreate it
		if (await deploy_dir_exists()) {
			await fs_paths.remove_path(resolved_deploy_dir, { recursive: true });
			const recreated = await fs_paths.open_path(resolved_deploy_dir);
			await recreated.dir.mkdir(recreated.path, { recursive: true });
		}

		// Delete the target branch locally in the cwd if it exists,
		// which a dry deploy leaves alone, as everything below happens in the deploy clone
		if (!dry && (await git_local_branch_exists(git, target))) {
			await git_delete_local_branch(git, target);
		}

		// Create the target branch locally and remotely.
		// This is more complex to avoid churning the cwd.
		await clone_deploy_dir(git, fs_paths, origin, source, resolved_deploy_dir);
		const to_init_error = (command: string): TaskError =>
			new TaskError(
				`\`${command}\` failed creating the target branch '${target}'` +
					` in ${print_path(resolved_deploy_dir, dir)}, so nothing was pushed - see the output above,` +
					' resolve the failure, then deploy again'
			);
		const git_init = async (git_args: Array<string>): Promise<void> => {
			const result = await git.run(git_args, await to_target_cwd());
			if (!spawn_result_is_ok(result)) throw to_init_error(`git ${shell_quote_args(git_args)}`);
		};
		await git_init(['checkout', '--orphan', target]);
		// TODO there's definitely a better way to do this
		await git_init(['rm', '-rf', '.']);
		try {
			const initial = await open_deploy_dir(fs_paths, fs_paths_options, resolved_deploy_dir);
			await initial.dir.write(join(initial.path, INITIAL_FILE_PATH), '');
		} catch (error) {
			if (!is_fs_error(error)) throw error;
			log.error(format_error_detail(error));
			throw to_init_error(`writing ${INITIAL_FILE_PATH}`);
		}
		await git_init(['add', '--', INITIAL_FILE_PATH]);
		await git_init(['commit', '-m', 'init']);
		// a dry deploy pushes nothing; a real one creates the remote branch here, with upstream tracking
		if (!dry) await git_push_to_create(git, origin, target, await to_target_cwd());
		await git_delete_local_branch(git, source, await to_target_cwd());
	}

	// Remove everything except .git from the deploy directory to avoid stale files,
	// opened now that it's in its final form, so the emptying never acts on a replaced directory
	const deploy = await open_deploy_dir(fs_paths, fs_paths_options, resolved_deploy_dir);
	const stale: Array<string> = [];
	for await (const { name } of deploy.dir.list(deploy.path)) {
		if (name !== GIT_DIRNAME) stale.push(name);
	}
	await Promise.all(
		stale.map((name) => deploy.dir.remove(join(deploy.path, name), { recursive: true }))
	);

	// Build
	try {
		if (build) {
			await invoke_task('build', { sync, gen, install, force_build });
		}
	} catch (error) {
		log.error(
			st('red', 'build failed'),
			// the only push before the build creates a remote target branch that didn't exist
			...(remote_target_exists || dry
				? ['but', st('green', 'nothing was pushed')]
				: [
						'and',
						st('yellow', `the new remote branch '${target}' has only its init commit`),
						'- nothing was deployed'
					]),
			// a `ReportedError` means the build's failure is already reported above
			...(is_reported_error(error) ? [] : [print_error_with_causes(error)])
		);
		if (dry) {
			log.info(st('red', 'dry deploy failed'));
		}
		throw new TaskError(`Deploy safely canceled due to build failure. See the error above.`);
	}

	// Verify build output exists
	const build_output = await fs_paths.open_path(build_dir);
	if (!(await build_output.dir.exists(build_output.path))) {
		throw new TaskError(
			`Directory to deploy does not exist after building: ${escape_controls(build_dir)}`
		);
	}

	// Copy the build
	const build_entries: Array<string> = [];
	for await (const { name } of build_output.dir.list(build_output.path)) {
		build_entries.push(name);
	}
	await Promise.all(
		build_entries.map((name) =>
			fs_paths.copy_path(join(build_dir, name), join(resolved_deploy_dir, name), {
				recursive: true
			})
		)
	);

	// The deploy dir is ready to be committed and pushed
	if (dry) {
		log.info(st('green', 'dry deploy complete:'), 'files at', print_path(resolved_deploy_dir, dir));
		return;
	}

	// Commit and push
	const bad_state_message = (step: string): string =>
		`Deploy failed in a bad state: built but not pushed: \`${step}\` failed` +
		` in ${print_path(resolved_deploy_dir, dir)} - see the output above,` +
		` resolve the failure, then deploy again`;
	// no `-f`: the deploy dir is its own clone, so only its own ignore rules apply -
	// a `.gitignore` the build emits and the user's global excludes - and they're respected
	const commit_cwd = await to_target_cwd();
	const add_result = await git.run(['add', '.'], commit_cwd);
	if (!spawn_result_is_ok(add_result)) {
		throw new TaskError(bad_state_message('git add'));
	}
	// fail loud on what the add skipped: without `--directory`, files in ignored directories
	// are listed one by one, and `-z` keeps names unquoted
	const ignored = await git.out(
		['ls-files', '-z', '--others', '--ignored', '--exclude-standard'],
		commit_cwd
	);
	if (!spawn_result_is_ok(ignored)) {
		if (ignored.stderr) {
			log.error(escape_output(ignored.stderr.trimEnd()));
		}
		throw new TaskError(bad_state_message('git ls-files --others --ignored'));
	}
	const ignored_paths = ignored.stdout.split('\0').filter(Boolean);
	if (ignored_paths.length) {
		log.warn(
			st('yellow', 'not deploying files the deploy clone ignores') +
				' (a `.gitignore` in the build output or your global git excludes):\n' +
				ignored_paths.map((p) => '  ' + escape_controls(p)).join('\n') +
				'\nto deploy them, remove the matching rule' +
				` - \`git check-ignore -v <path>\` in ${print_path(resolved_deploy_dir, dir)} names it`
		);
	}
	// `git diff --cached --quiet` exits 0 with nothing staged and 1 with changes,
	// so a redeploy of an identical build commits nothing and still pushes
	const diff_result = await git.run(['diff', '--cached', '--quiet'], commit_cwd);
	const changed = !spawn_result_is_ok(diff_result);
	if (changed && !(diff_result.kind === 'exited' && diff_result.code === 1)) {
		throw new TaskError(bad_state_message('git diff --cached --quiet'));
	}
	if (changed) {
		const commit_result = await git.run(['commit', '-m', 'deployment'], commit_cwd);
		if (!spawn_result_is_ok(commit_result)) {
			throw new TaskError(bad_state_message('git commit'));
		}
	}
	// force push because we may be resetting the branch, see the checks above to make this safer
	const push_result = await git.run(['push', '-f', '--end-of-options', origin, target], commit_cwd);
	if (!spawn_result_is_ok(push_result)) {
		throw new TaskError(
			bad_state_message(`git push ${shell_quote(origin)} ${shell_quote(target)} -f`)
		);
	}

	log.info(st('green', changed ? 'deployed' : 'deployed with no changes'));
};

/**
 * Opens the deploy dir, following its symlinks, and refuses one where Gro may own nothing:
 * the project, `$HOME`, or an ancestor of either, or a directory inside the project
 * other than one strictly beneath `.gro/`, where the project's own files are.
 */
const open_deploy_dir = async (
	fs_paths: FsPaths,
	fs_paths_options: FsPathsOptions,
	resolved_deploy_dir: string
): Promise<FsOpenedPath> => {
	const opened = await fs_paths.open_path(resolved_deploy_dir);
	const real = to_opened_real_path(opened);
	if (
		is_protected_dir(real, await to_protected_dirs(fs, fs_paths.project.path, fs_paths_options))
	) {
		throw new TaskError(
			`The deploy dir ${print_path(resolved_deploy_dir, dir)} resolves to ${escape_controls(real)},` +
				` ${PROTECTED_DIRS_TEXT}`
		);
	}
	if (opened.dir === fs_paths.project) {
		const segments = opened.path.split('/').filter(Boolean);
		if (segments[0] !== GRO_DIRNAME || segments.length < 2) {
			throw new TaskError(
				`The deploy dir ${print_path(resolved_deploy_dir, dir)} resolves to ${escape_controls(real)}, inside the project` +
					` but not beneath \`${GRO_DIRNAME}/\`, so it could hold the project's own files` +
					` - choose a deploy dir beneath \`${GRO_DIRNAME}/\` or outside the project`
			);
		}
	}
	return opened;
};

const join_beneath = (dir_path: string, name: string): string =>
	dir_path ? dir_path.replace(/\/+$/, '') + '/' + name : name;

const to_opened_real_path = (opened: FsOpenedPath): string =>
	opened.path ? join(opened.dir.path, opened.path.replace(/\/+$/, '')) : opened.dir.path;

/**
 * Refuses an existing deploy dir that isn't a clone Gro made, before anything removes it or
 * changes its repo. A missing one passes. To pass, an existing one must:
 * - be a directory and its own repo's top level, not a directory in another repo
 * - have its own `.git` directory as its git dir
 * - have the project's URL for the remote `origin`, as `clone_deploy_dir` sets it
 * - have the local git config `DEPLOY_CLONE_CONFIG_KEY` set to `true`
 */
const assert_deploy_dir_owned = async (
	git: SpawnProgram,
	opened: FsOpenedPath,
	origin: GitOrigin
): Promise<void> => {
	if (!(await opened.dir.exists(opened.path))) return;
	const real = to_opened_real_path(opened);
	const refuse = (reason: string): TaskError =>
		new TaskError(
			`The deploy dir ${print_path(real, dir)} exists but isn't a clone \`gro deploy\` made: ${reason}.` +
				' Gro never removes it - if nothing in it is needed, remove it yourself, then deploy again'
		);
	// before any git call, which would run with a file as its cwd
	if ((await opened.dir.stat(opened.path))?.kind !== 'directory') {
		throw refuse('it is not a directory');
	}
	const cwd = opened.path ? opened.dir.dir(opened.path) : opened.dir;
	const toplevel = await git.out(['rev-parse', '--show-toplevel'], { cwd });
	const toplevel_path = spawn_result_is_ok(toplevel) ? toplevel.stdout.trim() : undefined;
	if (!toplevel_path) throw refuse('it is not in a git repo');
	if (toplevel_path !== real)
		throw refuse(`it is inside the git repo at ${escape_controls(toplevel_path)}`);
	// its own `.git` directory, so a layout like a committed bare repo with `core.worktree`,
	// whose config could carry a forged tag, isn't taken for a clone
	const own_git_dir = real + '/' + GIT_DIRNAME;
	const git_dir = await git.out(['rev-parse', '--absolute-git-dir'], { cwd });
	const git_dir_path = spawn_result_is_ok(git_dir) ? git_dir.stdout.trim() : undefined;
	if (git_dir_path !== own_git_dir) {
		throw refuse(
			`its git dir is ${escape_controls(git_dir_path ?? 'unknown')},` +
				` not its own ${escape_controls(own_git_dir)}`
		);
	}
	const git_dir_info = await opened.dir.stat(join_beneath(opened.path, GIT_DIRNAME), {
		follow: false
	});
	if (git_dir_info?.kind !== 'directory') {
		throw refuse(`its ${GIT_DIRNAME} is not a directory`);
	}
	const expected = await to_origin_url(git, origin);
	if (expected === null) {
		throw refuse(`the project has no \`${escape_controls(origin)}\` remote to compare it with`);
	}
	const actual = await to_origin_url(git, origin, { cwd });
	if (actual !== expected) {
		throw refuse(
			actual === null
				? `it has no \`${escape_controls(origin)}\` remote`
				: `its \`${escape_controls(origin)}\` remote is ${print_remote_url(actual)},` +
						` not the project's ${print_remote_url(expected)}` +
						(remove_user_info(actual) === remove_user_info(expected)
							? ', and only their user info differs'
							: '')
		);
	}
	const tag = await git.out(['config', '--local', '--get', DEPLOY_CLONE_CONFIG_KEY], { cwd });
	if (!spawn_result_is_ok(tag) || tag.stdout.trim() !== 'true') {
		throw refuse(
			`it lacks the local git config \`${DEPLOY_CLONE_CONFIG_KEY} true\` that marks a deploy clone` +
				' (a clone from before the mark, which Gro re-clones once it is removed, or another checkout)'
		);
	}
};

/**
 * Matches the scheme and user info of each URL in a remote's, the second beside a transport's name,
 * as in `ext::https://user@host`. User info ends at the last `@` before the path, so a password
 * holding an unescaped `@` is matched whole. With none there, it ends at the last `@` of all when
 * what comes before the path isn't a host and port, as in `https://user:pass/word@host`. The scp
 * form, `git@host:path`, has no scheme.
 */
const URL_USER_INFO_MATCHER = /([a-z][a-z0-9+.-]*:\/\/)([^/]*|[^/@[]*:(?!\d*\/)[^]*)@/gi;

/** Matches an SSH scheme, whose user name alone is no credential, where an HTTP one can be a token. */
const SSH_SCHEME_MATCHER = /^(?:ssh|git\+ssh|ssh\+git):/i;

/** Matches what sets a password off from its user name, which Git decodes in an SSH URL. */
const PASSWORD_SEPARATOR_MATCHER = /:|%3a/i;

/** A remote's URL for a message, its user info hidden unless it's only an SSH user name. */
const print_remote_url = (url: string): string =>
	escape_controls(
		url.replace(URL_USER_INFO_MATCHER, (matched, scheme: string, user_info: string) =>
			SSH_SCHEME_MATCHER.test(scheme) && !PASSWORD_SEPARATOR_MATCHER.test(user_info)
				? matched
				: `${scheme}<redacted>@`
		)
	);

const remove_user_info = (url: string): string => url.replace(URL_USER_INFO_MATCHER, '$1');

const to_origin_url = async (
	git: SpawnProgram,
	origin: GitOrigin,
	options?: SpawnCallOptions
): Promise<string | null> => {
	const output = await git.out(['remote', 'get-url', '--end-of-options', origin], options);
	return (spawn_result_is_ok(output) && output.stdout.trim()) || null;
};

/** Opens the deploy dir as a handle, for a `cwd`. */
const open_deploy_cwd = async (fs_paths: FsPaths, resolved_deploy_dir: string): Promise<FsDir> => {
	const opened = await fs_paths.open_path(resolved_deploy_dir);
	return opened.path ? opened.dir.dir(opened.path) : opened.dir;
};

/**
 * Clones the project's `branch` into the deploy dir, under the remote name `origin`, points
 * that remote at the project's, and tags the clone with `DEPLOY_CLONE_CONFIG_KEY`.
 * It stops at the first step that fails, so `remote set-url` never runs after a failed clone,
 * in a directory that could be inside another repo.
 * Makes the project's `.gro/` first, with its marker, when the deploy dir is beneath it.
 */
const clone_deploy_dir = async (
	git: SpawnProgram,
	fs_paths: FsPaths,
	origin: GitOrigin,
	branch: GitBranch,
	resolved_deploy_dir: string
): Promise<void> => {
	if (resolved_deploy_dir.startsWith(paths.build)) await gro_dir_ensure(fs_paths);
	const fail = (step: string): TaskError =>
		new TaskError(
			`\`${step}\` failed preparing the deploy dir ${print_path(resolved_deploy_dir, dir)},` +
				' so nothing was pushed - see the output above, resolve the failure, then deploy again'
		);
	const clone = await git.run([
		'clone',
		'--origin',
		origin,
		'-b',
		branch,
		'--single-branch',
		'--end-of-options',
		dir,
		resolved_deploy_dir
	]);
	if (!spawn_result_is_ok(clone)) throw fail(`git clone -b ${shell_quote(branch)} --single-branch`);
	const url = await to_origin_url(git, origin);
	if (url === null) throw fail(`git remote get-url ${shell_quote(origin)}`);
	const cwd = await open_deploy_cwd(fs_paths, resolved_deploy_dir);
	const set_url = await git.run(['remote', 'set-url', '--end-of-options', origin, url], { cwd });
	if (!spawn_result_is_ok(set_url)) throw fail(`git remote set-url ${shell_quote(origin)}`);
	const set_tag = await git.run(['config', '--local', DEPLOY_CLONE_CONFIG_KEY, 'true'], { cwd });
	if (!spawn_result_is_ok(set_tag))
		throw fail(`git config --local ${DEPLOY_CLONE_CONFIG_KEY} true`);
};
