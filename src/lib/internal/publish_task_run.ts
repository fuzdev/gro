import { st } from '@fuzdev/fuz_util/print.ts';

import type { TaskContext } from '../task.ts';
import type { Args } from '../publish.task.ts';
import { TaskError } from '../task_error.ts';
import {
	git_check_clean_workspace,
	git_check_workspace,
	git_checkout,
	git_fetch,
	git_head_subject,
	git_pull,
	git_tag_exists,
	git_workspace_is_clean,
	to_git_program,
	type GitOrigin
} from '../git.ts';
import {
	install_with_cache_healing_or_throw,
	to_install_programs
} from '../npm_install_helpers.ts';
import { package_json_load, package_json_parse_repo_url } from '../package_json.ts';
import {
	find_cli,
	spawn_cli,
	spawn_result_is_ok,
	to_cli_finder,
	to_spawn_result_message
} from '../cli.ts';
import {
	has_sveltekit_library,
	SVELTEKIT_PROGRAM_OPTIONS,
	sveltekit_sync
} from '../sveltekit_helpers.ts';
import { update_changelog } from '../changelog.ts';
import { load_from_env } from '../env_files.ts';
import { CHANGESET_CLI, changeset_has_pending } from '../changeset_helpers.ts';
import { fs } from '../fs.ts';
import { create_fs_paths } from '../fs_paths.ts';
import { spawn, type SpawnProgram } from '../spawn.ts';
import { escape_controls } from '../escape_controls.ts';
import { env } from '../env.ts';
import { stderr } from '../stderr.ts';
import { shell_quote } from './shell_quote.ts';

const to_release_commit_subject = (version: string): string => `publish v${version}`;

/**
 * Whether `origin` has the tag, the remote twin of `git_tag_exists`.
 * It doesn't check the tag's name, so call that first, which refuses a name git would misread.
 * @throws `TaskError` - if `git ls-remote` fails for a reason other than the tag not existing
 */
const git_remote_tag_exists = async (
	git: SpawnProgram,
	origin: GitOrigin,
	tag: string
): Promise<boolean> => {
	const result = await git.run([
		'ls-remote',
		'--exit-code',
		'--tags',
		'--end-of-options',
		origin,
		'refs/tags/' + tag
	]);
	if (spawn_result_is_ok(result)) return true;
	// `--exit-code`'s answer for no match
	if (result.kind === 'exited' && result.code === 2) return false;
	throw new TaskError(
		`failed to check the remote '${escape_controls(origin)}' for the tag ${tag}: ${to_spawn_result_message(result)}`
	);
};

/**
 * How to undo a bump that stopped before its commit, or `null` when it left nothing to undo.
 * @param was_clean - whether the workspace was clean before the bump
 */
const to_undo_bump_message = async (
	git: SpawnProgram,
	was_clean: boolean
): Promise<string | null> => {
	const stopped =
		'publishing stopped before the release commit, so nothing is committed or published' +
		' - fix it and publish again, after undoing the ';
	if (!was_clean) {
		return (
			stopped +
			'version bump by hand, since `git reset --hard` would also discard' +
			' the uncommitted changes you already had'
		);
	}
	// a failure here mustn't replace the error that stopped the publish
	const status = await git_check_workspace(git).catch(() => null);
	if (status && git_workspace_is_clean(status)) return null;
	return (
		stopped +
		'uncommitted changes with `git reset --hard`' +
		// like the changelog of a first release, which the reset leaves
		(status?.untracked_files ? ' and then deleting the untracked files `git status` lists' : '')
	);
};

export const run_publish_task = async ({
	task_args,
	log,
	invoke_task
}: TaskContext<Args>): Promise<void> => {
	const {
		branch,
		origin,
		changelog,
		preserve_changelog,
		dry,
		check,
		build,
		pull,
		sync,
		install,
		force_build,
		optional
	} = task_args;
	if (dry) {
		log.info(st('green', 'dry run!'));
	}

	const fs_paths = create_fs_paths(fs);

	// a named unconfined phase, `-A`-equivalent: it pushes and signs with the user's git setup
	const git = to_git_program(spawn, { pass_env: 'all' });

	// Make sure we're on the right branch:
	await git_fetch(git, origin, branch);
	await git_checkout(git, branch);
	if (pull) {
		if (await git_check_clean_workspace(git)) {
			throw new TaskError('The git workspace is not clean, pass --no-pull to bypass git pull');
		}
		await git_pull(git, origin, branch);
	}

	// read after the checkout and the pull, which can change them
	const package_json = await package_json_load(fs_paths);

	const has_sveltekit_library_result = await has_sveltekit_library(fs_paths, package_json);
	if (!has_sveltekit_library_result.ok) {
		throw new TaskError(
			'Failed to find SvelteKit library: ' + has_sveltekit_library_result.message
		);
	}

	const changelog_file = await fs_paths.open_path(changelog);

	// Installs before the check, as the checkout or the pull can change the deps.
	// Skips gen, as a version bump changes what it reads.
	if (sync || install) {
		if (!sync) log.warn('sync is false but install is true, so ignoring the sync option');
		await invoke_task('sync', { install, gen: false });
	}

	// found after the install, which can add or remove the project's own
	const found_changeset_cli = find_cli(spawn, CHANGESET_CLI, { pass_env: 'all' });
	if (!found_changeset_cli) {
		throw new TaskError('changeset command not found, install @changesets/cli locally or globally');
	}

	if (check) {
		await invoke_task('check', { workspace: true, lint: true });
	}

	let version!: string;
	let nothing_to_publish = false;

	// before the `dry` branch, so a dry run refuses what a real publish would
	if (typeof package_json.version !== 'string') {
		throw new TaskError('Failed to find package.json version');
	}
	const parsed_repo_url = package_json_parse_repo_url(package_json);
	if (!parsed_repo_url) {
		throw new TaskError(
			'package.json `repository` must contain a repo url (and GitHub only for now, sorry),' +
				' like `git+https://github.com/fuzdev/gro.git` or `https://github.com/fuzdev/gro`' +
				' or an object with the `url` key'
		);
	}

	// Changesets tags only after npm takes the version, and the release commit comes first,
	// so a release commit without its tag is a publish that stopped short of npm.
	// The remote is asked too, as pulling a branch brings another machine's release commit, not its tag.
	const release_tag = `v${package_json.version}`;
	const resuming =
		(await git_head_subject(git)) === to_release_commit_subject(package_json.version) &&
		!(await git_tag_exists(git, release_tag)) &&
		!(await git_remote_tag_exists(git, origin, release_tag));
	const has_changesets = resuming || (await changeset_has_pending(fs_paths.project));
	// before the `dry` branch, so a dry run refuses what a real publish would
	if (!has_changesets && !optional) {
		throw new TaskError('no changesets to publish, add one with `gro changeset`');
	}

	const undo_command = 'git reset --hard HEAD~1';
	const resume_command = 'gro publish';
	let release_committed = false;

	// Bump and commit before building, so the build sees a clean workspace
	// and the tag `changeset publish` puts on `HEAD` names the source that was built.
	if (dry) {
		log.info('dry run, skipping changeset version');
	} else if (resuming) {
		version = package_json.version;
		release_committed = true;
		log.info(`resuming the release of v${version}, its commit has no tag`);
	} else if (!has_changesets) {
		nothing_to_publish = true;
		log.info('no changesets to publish');
	} else {
		// read before the bump, as undoing it mustn't lose what was already there
		const was_clean = !(await git_check_clean_workspace(git));

		const changeset_version_result = await spawn_cli(found_changeset_cli, ['version'], log);
		if (!spawn_result_is_ok(changeset_version_result)) {
			throw new TaskError('changeset version failed: no commits were made: see the error above');
		}

		try {
			if (!preserve_changelog) {
				const token = await load_from_env(
					fs_paths,
					env.narrow(['SECRET_GITHUB_API_TOKEN']).get_all(),
					'SECRET_GITHUB_API_TOKEN',
					// one key, named here, so a token in a workspace's `.env` serves its repos
					['.env', '../.env']
				);
				if (!token) {
					log.warn(
						'the env var SECRET_GITHUB_API_TOKEN was not found in the env, `.env`, or `../.env`,' +
							' so API calls will be unauthorized'
					);
				}
				await update_changelog(
					parsed_repo_url.owner,
					parsed_repo_url.repo,
					globalThis.fetch,
					fs_paths,
					changelog,
					token,
					log
				);
			}

			// Update package-lock.json to reflect the new version.
			if (install) {
				await install_with_cache_healing_or_throw(to_install_programs(spawn), {
					log,
					stderr,
					context: 'after version bump'
				});
				// npm prunes SvelteKit's generated `node_modules/$app` (not a package) on install,
				// so re-sync before gen reads a tsconfig that extends `$app/tsconfig`.
				await sveltekit_sync(to_cli_finder(spawn, SVELTEKIT_PROGRAM_OPTIONS));
			}

			// Regenerate files that depend on package.json version.
			await invoke_task('gen');

			const package_json_after_versioning = await package_json_load(fs_paths);
			version = package_json_after_versioning.version!;
			if (package_json.version === version) {
				// The version didn't change.
				// For now this is the best detection we have for a no-op `changeset version`.
				if (optional) {
					nothing_to_publish = true;
				} else {
					// Doesn't build if the version didn't change and publishing isn't optional.
					throw new TaskError(`\`${CHANGESET_CLI} version\` failed: are there any changes?`);
				}
			} else {
				// `commit -a` leaves out an untracked one, as the first bump creates it
				if (await changelog_file.dir.exists(changelog_file.path)) {
					await git.run(['add', '--', changelog]);
				}
				const commit_result = await git.run([
					'commit',
					'-a',
					'-m',
					to_release_commit_subject(version)
				]);
				if (!spawn_result_is_ok(commit_result)) {
					throw new TaskError(`the release commit failed, and v${version} is not published`);
				}
				release_committed = true;
			}
		} catch (error) {
			const undo_message = await to_undo_bump_message(git, was_clean);
			if (undo_message) log.error(undo_message);
			throw error;
		}
	}

	// Build after the version is bumped so the new version is in the build as needed.
	// Skip sync and install because we already handled both above,
	// and gen once the release is committed, because its output has to be in that commit.
	if (build) {
		try {
			await invoke_task('build', {
				sync: false,
				install: false,
				gen: !release_committed,
				force_build
			});
		} catch (error) {
			if (release_committed) {
				log.error(
					`the build failed, and v${version} is not published - fix it and run` +
						` \`${resume_command}\` to resume, or undo the release with \`${undo_command}\``
				);
			}
			throw error;
		}
	}

	// Return early if there are no changes and publishing is optional, but after building,
	// because `gro release` deploys this build without building again.
	// TODO this could be cleaned up if tasks had a return value, so it could tell callers that it didn't build
	if (nothing_to_publish) return;

	if (dry) {
		log.info('publishing branch ' + branch);
		log.info(st('green', 'dry run complete!'));
		return;
	}

	const push_command = `git push --follow-tags ${shell_quote(origin)} ${shell_quote(branch)}`;
	const changeset_publish_result = await spawn_cli(found_changeset_cli, ['publish'], log);
	if (!spawn_result_is_ok(changeset_publish_result)) {
		throw new TaskError(
			`\`${CHANGESET_CLI} publish\` failed - fix it and run \`${resume_command}\` to resume,` +
				` or undo the release with \`${undo_command}\``
		);
	}

	// `branch` is checked out above, so this pushes the release commit
	const push_result = await git.run(['push', '--follow-tags', '--end-of-options', origin, branch]);
	if (!spawn_result_is_ok(push_result)) {
		throw new TaskError(
			`\`${push_command}\` failed: the release commit and tag v${version} are local only,` +
				` but v${version} is already published to the registry - resolve the failure,` +
				` then push manually with \`${push_command}\``
		);
	}

	log.info(st('green', `published to branch ${st('cyan', branch)}!`));
};
