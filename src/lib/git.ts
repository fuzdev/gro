/**
 * Git over a `SpawnProgram`: each function takes the `git` handle `to_git_program` built
 * from a composition root's spawn or a builtin's `host.programs`, and a `cwd` handle in its
 * options. The root or the builtin's grant decides the environment.
 *
 * A read of the local repo captures with `out`, where a child with no inherited stdio leads
 * its own group and loses the terminal. Anything that may prompt runs with `run`, which stays
 * in the terminal's foreground group so `/dev/tty` still reaches ssh, a credential helper,
 * or a gpg pinentry: every call to a remote, and `checkout`. `branch -D` can't prompt, and runs
 * with `run` so its output reaches the user.
 *
 * A branch or tag name from a caller passes `assert_git_ref_name` before it reaches git, so it
 * is never a refspec like `:deploy` or `a:b`, a pattern like `ma*`, or a shorthand like `@{-1}`.
 * An origin and a ref name go into argv after `--end-of-options`, so one beginning with `-`
 * can't be read as an option like `--upload-pack`. `git pull` drops that marker, so `git_pull`
 * refuses such an origin.
 *
 * @module
 */

import * as s from '@fuzdev/fuz_schema/schema.ts';
import { strip_start } from '@fuzdev/fuz_util/string.ts';

import { spawn_result_is_ok, to_spawn_result_message } from './cli.ts';
import type {
	Spawn,
	SpawnCallOptions,
	SpawnOutput,
	SpawnProgram,
	SpawnProgramOptions
} from './spawn.ts';
import { TaskError } from './task_error.ts';
import { escape_controls } from './escape_controls.ts';
import { escape_output } from './internal/escape_output.ts';

/**
 * The host variables a `git` that only reads the local repo needs beyond the base set.
 * `GIT_*` carries what a repo reached through a hook or a worktree is (`GIT_DIR`,
 * `GIT_INDEX_FILE`) and `XDG_CONFIG_HOME` where the user's config is. `SUDO_UID` is the owner
 * git's `safe.directory` check accepts when the effective user is root, so under `sudo` the
 * invoking user's repo isn't refused as dubiously owned.
 * A `git` that commits or reaches a remote gets more, decided at its root.
 */
export const GIT_LOCAL_PASS_ENV: ReadonlyArray<string> = Object.freeze([
	'GIT_*',
	'XDG_CONFIG_HOME',
	'SUDO_UID'
]);

/**
 * A git remote's name, such as `origin`.
 */
export const GitOrigin = s.flavor(s.string, 'GitOrigin');
export type GitOrigin = s.Infer<typeof GitOrigin>;

export const GitBranch = s.flavor(s.string, 'GitBranch');
export type GitBranch = s.Infer<typeof GitBranch>;

/**
 * What finds `git` with its environment already fixed: a builtin's `host.programs`
 * granted the `git_cli` role. Nothing passes `name`, which is there so that a root's `Spawn`,
 * whose `find` takes options second, doesn't fit the type.
 */
export interface GitFinder {
	find(role: 'git_cli', name?: string): SpawnProgram | null;
}

/**
 * Finds `git`, on `PATH` only, so a `node_modules/.bin/git` can't shadow it:
 * through a root's spawn host module with the program's `options`,
 * or through a builtin's `host.programs`, which takes none, as its grant fixes the environment.
 * @throws `TaskError` - if `git` isn't on `PATH`
 */
export const to_git_program: {
	(spawn: Spawn, options: SpawnProgramOptions): SpawnProgram;
	(programs: GitFinder): SpawnProgram;
} = (finder: Spawn | GitFinder, options?: SpawnProgramOptions): SpawnProgram => {
	// a host's programs are asked for the role, a root's spawn for the program
	const git =
		options === undefined ? finder.find('git_cli') : (finder as Spawn).find('git', options);
	if (!git) throw new TaskError('git not found on PATH: install git to run this task');
	return git;
};

/**
 * Captures a local read. A program stopped before it finished, or whose output was cut,
 * has no output to read a result from, so it throws rather than letting partial output
 * pass for a clean answer.
 * @throws Error - if `git` was stopped rather than exiting, or its output was truncated
 */
const git_out = async (
	git: SpawnProgram,
	args: ReadonlyArray<string>,
	options?: SpawnCallOptions
): Promise<SpawnOutput> => {
	const output = await git.out(args, options);
	if (output.kind !== 'exited') {
		throw Error(`\`git ${args[0]}\` ended by ${to_spawn_result_message(output)}`);
	}
	if (output.truncated) {
		throw Error(`\`git ${args[0]}\` output was truncated, so it can't be read as a result`);
	}
	return output;
};

/**
 * Whether `name` holds a character gro's printer escapes (`escape_controls`): a C0 or C1 control,
 * DEL, a line or paragraph separator, or a format character like U+202E. Git accepts all but the
 * C0 controls and DEL in a branch name and prints them as they are, so gro refuses them at its gate
 * rather than echo one into a terminal.
 */
const has_escaped_character = (name: string): boolean => escape_controls(name) !== name;

/**
 * Whether `name` is one plain ref name, by the rules of `git check-ref-format --branch` and
 * stricter. It also refuses a leading `+`, which forces a refspec, a leading `refs/`, which names
 * a ref of any kind, `@`, which git reads as `HEAD`, `@{-1}`-style shorthands, which that command
 * expands, and a character gro's printer escapes (`has_escaped_character`). A name like `feature/a.b`,
 * or one with a letter outside ASCII, is still fine.
 */
const is_plain_git_ref_name = (name: string): boolean => {
	if (name === 'HEAD' || name === '@' || /^(?:[-+]|refs\/)/.test(name)) return false;
	if (/\.\.|@\{|[~^:?*[\\ ]|\.$/.test(name) || has_escaped_character(name)) return false;
	return name
		.split('/')
		.every((part) => part !== '' && !part.startsWith('.') && !part.endsWith('.lock'));
};

/**
 * Refuses a name git would read as more than one plain ref. Every function here that takes a
 * ref name runs it, and a caller can run it first, to refuse a name before any git call.
 * What passes is still a name git resolves: `git_checkout` detaches `HEAD` for a tag or a short hash.
 * @param name - the branch or tag name
 * @param what - which it names, for the refusal
 * @throws `TaskError` - if `name` isn't one plain ref name
 */
export const assert_git_ref_name = (name: string, what: 'branch' | 'tag'): void => {
	if (is_plain_git_ref_name(name)) return;
	if (name === 'HEAD' && what === 'branch') {
		throw new TaskError(
			'gro refuses the git branch HEAD: it names no branch, and a detached HEAD has none, so check out a branch first'
		);
	}
	if (has_escaped_character(name)) {
		throw new TaskError(
			`gro refuses the git ${what} '${escape_controls(name)}': it holds a control or format character, ` +
				'shown here as its escape, which a terminal would act on if printed as it is'
		);
	}
	throw new TaskError(
		`gro refuses the git ${what} '${escape_controls(name)}': it must be legal by \`git check-ref-format\`,` +
			' not `HEAD` or `@`, without `@{`, and not begin with -, +, or refs/,' +
			' so git reads it as one name and nothing more'
	);
};

/**
 * The branch a function acts on, `branch` or else the current one, checked as a ref name.
 * @throws `TaskError` - if it isn't one plain ref name, or the current branch is unborn or detached
 */
const to_final_branch = async (
	git: SpawnProgram,
	branch: GitBranch | undefined,
	options: SpawnCallOptions | undefined
): Promise<GitBranch> => {
	const final_branch = branch ?? (await git_current_branch_name(git, options));
	assert_git_ref_name(final_branch, 'branch');
	return final_branch;
};

/**
 * Returns the current git branch name, or the literal string `HEAD` on a detached `HEAD`,
 * which callers comparing it to a branch name read as not that branch.
 * @throws `TaskError` - on an unborn branch, one with no commits yet
 * @throws Error - if `git` prints no name, as outside a repo, was stopped, or its output was truncated
 */
export const git_current_branch_name = async (
	git: SpawnProgram,
	options?: SpawnCallOptions
): Promise<GitBranch> => {
	// the full name, as `--abbrev-ref` prints `heads/main` when a tag is named `main` too
	const output = await git_out(git, ['rev-parse', '--symbolic-full-name', 'HEAD'], options);
	const name = strip_start(output.stdout.trim(), 'refs/heads/');
	if (spawn_result_is_ok(output) && name) return name;
	// on an unborn branch `rev-parse` prints its argument back, then fails to resolve it
	if (name === 'HEAD') {
		throw new TaskError(
			'the current git branch is unborn, with no commits yet: make a first commit, or check out a branch that has one'
		);
	}
	throw Error('git_current_branch_name failed');
};

/**
 * Checks if a remote git branch exists. Contacts the remote, so it may prompt.
 * @param branch - defaults to the current branch
 * @throws `TaskError` - if `branch` isn't one plain ref name, or without it, when the current
 * branch is unborn or `HEAD` is detached
 * @throws Error - if `git ls-remote` fails for a reason other than the branch not existing
 */
export const git_remote_branch_exists = async (
	git: SpawnProgram,
	origin: GitOrigin = 'origin',
	branch?: GitBranch,
	options?: SpawnCallOptions
): Promise<boolean> => {
	const final_branch = await to_final_branch(git, branch, options);
	const result = await git.run(
		[
			'ls-remote',
			'--exit-code',
			'--heads',
			'--end-of-options',
			origin,
			'refs/heads/' + final_branch
		],
		options
	);
	if (spawn_result_is_ok(result)) return true;
	if (result.kind === 'exited' && result.code === 2) return false;
	throw Error(
		`git_remote_branch_exists failed for origin '${escape_controls(origin)}' and branch '${final_branch}' with ${to_spawn_result_message(result)}`
	);
};

/**
 * Checks if a local git branch exists, `false` too outside a repo, or in one git can't read.
 * @throws `TaskError` - if `branch` isn't one plain ref name
 * @throws Error - if `git` was stopped rather than exiting
 */
export const git_local_branch_exists = async (
	git: SpawnProgram,
	branch: GitBranch,
	options?: SpawnCallOptions
): Promise<boolean> => {
	assert_git_ref_name(branch, 'branch');
	const output = await git_out(
		git,
		['show-ref', '--quiet', '--end-of-options', 'refs/heads/' + branch],
		options
	);
	return spawn_result_is_ok(output);
};

/**
 * Checks if a local tag exists, `false` too outside a repo, or in one git can't read.
 * @throws `TaskError` - if `tag` isn't one plain ref name
 * @throws Error - if `git` was stopped rather than exiting
 */
export const git_tag_exists = async (
	git: SpawnProgram,
	tag: string,
	options?: SpawnCallOptions
): Promise<boolean> => {
	assert_git_ref_name(tag, 'tag');
	const output = await git_out(
		git,
		['show-ref', '--quiet', '--end-of-options', 'refs/tags/' + tag],
		options
	);
	return spawn_result_is_ok(output);
};

/**
 * The subject line of the commit `HEAD` points at, or `null` when git gives none: on an unborn
 * branch, outside a repo, or in a repo git can't read.
 * @throws Error - if `git` was stopped rather than exiting, or its output was truncated
 */
export const git_head_subject = async (
	git: SpawnProgram,
	options?: SpawnCallOptions
): Promise<string | null> => {
	const output = await git_out(git, ['log', '-1', '--no-show-signature', '--format=%s'], options);
	return spawn_result_is_ok(output) ? output.stdout.trim() : null;
};

export interface GitWorkspaceStatus {
	unstaged_changes: boolean;
	staged_changes: boolean;
	untracked_files: boolean;
}

/**
 * Parses the output of `git status --porcelain -z` (v1 format) into a status object.
 *
 * Format: `XY path\0` where `X` is the staged status (index), `Y` the unstaged status
 * (work tree), and `path` is unescaped, with renames and copies as `XY new\0old\0`.
 */
export const git_parse_workspace_status = (stdout: string): GitWorkspaceStatus => {
	const entries = stdout.split('\0').filter(Boolean);

	// a rename or copy is followed by the old filename's entry, skipped here
	let skip_next = false;
	const lines: Array<string> = [];

	for (const entry of entries) {
		if (skip_next) {
			skip_next = false;
			continue;
		}
		if (
			entry.length >= 3 &&
			(entry[0] === 'R' || entry[0] === 'C' || entry[1] === 'R' || entry[1] === 'C')
		) {
			skip_next = true;
		}
		lines.push(entry);
	}

	return {
		// Y position, any non-space, non-?, non-!
		unstaged_changes: lines.some(
			(line) => line.length >= 3 && line[1] !== ' ' && line[1] !== '?' && line[1] !== '!'
		),
		// X position, any non-space, non-?, non-!
		staged_changes: lines.some(
			(line) => line.length >= 3 && line[0] !== ' ' && line[0] !== '?' && line[0] !== '!'
		),
		untracked_files: lines.some((line) => line.startsWith('??'))
	};
};

/**
 * Whether a failed git command's stderr says the directory isn't a repo. Git exits the same for
 * a repo it refuses, like one with a corrupt index, a bad config, or dubious ownership, and
 * `git rev-parse --git-dir` fails alike on those last two, so the message tells them apart.
 * Only discovery's wording counts, `(or any of the parent directories)` and its mount-point
 * form: `fatal: not a git repository: <path>` names a broken submodule, worktree, or `GIT_DIR`,
 * which must not read as clean. The base environment's `LC_ALL=C` keeps it in English; a
 * `pass_env: 'all'` program with a translated locale reads as a refused repo, the safe way to
 * be wrong.
 */
const is_not_a_repo_error = (stderr: string): boolean =>
	/^fatal: not a git repository \(or any /m.test(stderr);

/**
 * Checks the git workspace status using a single `git status --porcelain -z` call.
 * `--untracked-files=normal` overrides a `status.showUntrackedFiles=no` in the user's config,
 * which would hide untracked files and let a workspace holding them read as clean.
 * @returns the status, or `null` for a directory that isn't in a repo, for the caller to decide
 * @throws `TaskError` - if it failed on a repo it couldn't read, which must not read as clean
 * @throws Error - if `git` was stopped rather than exiting, or its output was truncated
 */
export const git_check_workspace = async (
	git: SpawnProgram,
	options?: SpawnCallOptions
): Promise<GitWorkspaceStatus | null> => {
	const output = await git_out(
		git,
		['status', '--porcelain', '-z', '--untracked-files=normal'],
		options
	);
	if (spawn_result_is_ok(output)) return git_parse_workspace_status(output.stdout);
	if (is_not_a_repo_error(output.stderr)) return null;
	throw new TaskError(
		`git status failed with ${to_spawn_result_message(output)}: ${escape_output(output.stderr.trim())}`
	);
};

/**
 * Whether the workspace has no changes at all, untracked files included.
 */
export const git_workspace_is_clean = (status: GitWorkspaceStatus): boolean =>
	!status.unstaged_changes && !status.staged_changes && !status.untracked_files;

/**
 * Whether the workspace has no unstaged changes and no untracked files. Staged changes are fine.
 */
export const git_workspace_is_fully_staged = (status: GitWorkspaceStatus): boolean =>
	!status.unstaged_changes && !status.untracked_files;

export const git_workspace_status_message = (status: GitWorkspaceStatus): string => {
	if (git_workspace_is_clean(status)) return 'workspace is clean';
	const issues: Array<string> = [];
	if (status.unstaged_changes) issues.push('unstaged changes');
	if (status.staged_changes) issues.push('staged but uncommitted changes');
	if (status.untracked_files) issues.push('untracked files');
	return `git has ${issues.join(', ')}`;
};

/**
 * A message naming the workspace's changes, staged, unstaged, or untracked, or `null` if it's clean.
 * A directory that isn't in a repo reads as clean here;
 * `git_check_workspace` reports it for a caller that needs a repo.
 */
export const git_check_clean_workspace = async (
	git: SpawnProgram,
	options?: SpawnCallOptions
): Promise<string | null> => {
	const status = await git_check_workspace(git, options);
	return !status || git_workspace_is_clean(status) ? null : git_workspace_status_message(status);
};

/**
 * A message naming the workspace's changes if any are unstaged or untracked, or `null` if it's
 * fully staged. A directory that isn't in a repo reads as fully staged here, as
 * `git_check_clean_workspace` reads it clean.
 */
export const git_check_fully_staged_workspace = async (
	git: SpawnProgram,
	options?: SpawnCallOptions
): Promise<string | null> => {
	const status = await git_check_workspace(git, options);
	return !status || git_workspace_is_fully_staged(status)
		? null
		: git_workspace_status_message(status);
};

/**
 * Where `HEAD` stands against its branch's upstream, as the local remote-tracking ref knows it.
 * Only `tracking` has a remote's branch to count against, so every other case is its own kind
 * rather than a count a caller could misread as zero: a detached `HEAD`, a branch with no
 * upstream, one whose upstream is `gone` (configured, but with no remote-tracking ref, as after
 * the remote's branch was deleted and pruned or before a first fetch), and one whose upstream
 * is another local branch, whose commits say nothing of what a remote has.
 * `ahead` counts the commits `HEAD` has that `upstream` lacks, `0` when all are on it.
 * Branch names are short, without `refs/heads/`, and `upstream` is without `refs/remotes/`.
 */
export type GitUpstreamStatus =
	| { kind: 'detached' }
	| { kind: 'no_upstream'; branch: GitBranch }
	| { kind: 'gone'; branch: GitBranch }
	| { kind: 'local_upstream'; branch: GitBranch; upstream: GitBranch }
	| { kind: 'tracking'; branch: GitBranch; upstream: string; ahead: number };

/**
 * Checks whether `HEAD`'s commits are on its branch's upstream. A local read that never fetches
 * or prompts, so it answers as of the last fetch; a caller that needs the remote's current state
 * fetches first. It reads `@{upstream}`, the branch pulled from, not `@{push}`, which a
 * triangular workflow points elsewhere. Refs are read by their full names, so a tag sharing a
 * branch's name can't make a short name ambiguous.
 * The cases are told apart by git's English errors, which the base environment's `LC_ALL=C`
 * keeps; a program built with `pass_env: 'all'` and a translated locale throws on them instead
 * of reading a kind, so build `git` with `GIT_LOCAL_PASS_ENV`.
 * @returns the status, or `null` for a directory that isn't in a repo, as `git_check_workspace` does
 * @throws `TaskError` - if it failed on a repo it couldn't read, or on an unborn branch, which has
 * no commits to check, unless it reads as `gone`, as in a clone of an empty repo, or `local_upstream`
 * @throws Error - if `git` was stopped rather than exiting, or its output was truncated
 */
export const git_check_upstream = async (
	git: SpawnProgram,
	options?: SpawnCallOptions
): Promise<GitUpstreamStatus | null> => {
	// `symbolic-ref` exits 1 with no output on a detached `HEAD`, and names an unborn branch
	const head = await git_out(git, ['symbolic-ref', '--quiet', 'HEAD'], options);
	if (!spawn_result_is_ok(head)) {
		if (head.kind === 'exited' && head.code === 1 && !head.stderr.trim()) {
			return { kind: 'detached' };
		}
		if (is_not_a_repo_error(head.stderr)) return null;
		throw new TaskError(
			`git symbolic-ref failed with ${to_spawn_result_message(head)}: ${escape_output(head.stderr.trim())}`
		);
	}
	const branch = head.stdout.trim().replace(/^refs\/heads\//, '');
	const upstream = await git_out(
		git,
		['rev-parse', '--symbolic-full-name', '@{upstream}'],
		options
	);
	if (!spawn_result_is_ok(upstream)) {
		// the base environment's `LC_ALL=C` keeps these in English, as `is_not_a_repo_error` relies on
		if (/^fatal: no upstream configured/m.test(upstream.stderr)) {
			return { kind: 'no_upstream', branch };
		}
		if (/^fatal: ambiguous argument '@\{upstream\}': unknown revision/m.test(upstream.stderr)) {
			return { kind: 'gone', branch };
		}
		if (/^fatal: no such branch/m.test(upstream.stderr)) {
			throw new TaskError(
				`the git branch '${escape_controls(branch)}' is unborn, with no commits yet to be on an upstream: make a first commit`
			);
		}
		throw new TaskError(
			`git rev-parse @{upstream} failed for branch '${escape_controls(branch)}' with ${to_spawn_result_message(
				upstream
			)}: ${escape_output(upstream.stderr.trim())}`
		);
	}
	const upstream_ref = upstream.stdout.trim();
	if (!upstream_ref.startsWith('refs/remotes/')) {
		return { kind: 'local_upstream', branch, upstream: upstream_ref.replace(/^refs\/heads\//, '') };
	}
	const count = await git_out(git, ['rev-list', '--count', '@{upstream}..HEAD', '--'], options);
	const ahead = count.stdout.trim();
	if (!spawn_result_is_ok(count) || !/^\d+$/.test(ahead)) {
		throw new TaskError(
			`git rev-list --count failed for branch '${escape_controls(branch)}' with ${to_spawn_result_message(
				count
			)}: ${escape_output(count.stderr.trim())}`
		);
	}
	return {
		kind: 'tracking',
		branch,
		upstream: upstream_ref.slice('refs/remotes/'.length),
		ahead: Number(ahead)
	};
};

/**
 * Whether `HEAD` is on a branch whose remote upstream has every one of its commits,
 * as of the last fetch.
 */
export const git_head_is_on_upstream = (status: GitUpstreamStatus): boolean =>
	status.kind === 'tracking' && status.ahead === 0;

export const git_upstream_status_message = (status: GitUpstreamStatus): string => {
	switch (status.kind) {
		case 'detached':
			return 'HEAD is detached, on no branch';
		case 'no_upstream':
			return `branch '${escape_controls(status.branch)}' has no upstream`;
		case 'gone':
			return `branch '${escape_controls(status.branch)}' has an upstream with no remote-tracking ref, gone from the remote, never fetched, or misconfigured`;
		case 'local_upstream':
			return `branch '${escape_controls(status.branch)}' has the local branch '${escape_controls(status.upstream)}' as its upstream, not a remote's`;
		case 'tracking':
			return status.ahead === 0
				? `branch '${escape_controls(status.branch)}' is on ${escape_controls(status.upstream)}`
				: `branch '${escape_controls(status.branch)}' has ${status.ahead} commit(s) not on ${escape_controls(status.upstream)}`;
	}
};

const run_git_fetch = async (
	git: SpawnProgram,
	origin: GitOrigin,
	refspec: string | undefined,
	options: SpawnCallOptions | undefined
): Promise<void> => {
	const args = ['fetch', '--end-of-options', origin];
	if (refspec !== undefined) args.push(refspec);
	const result = await git.run(args, options);
	if (!spawn_result_is_ok(result)) {
		const target = refspec === undefined ? '' : ` and branch '${refspec}'`;
		throw Error(
			`git_fetch failed for origin '${escape_controls(origin)}'${target} with ${to_spawn_result_message(result)}`
		);
	}
};

/**
 * Calls `git fetch`, for `branch` alone when it's given, whose local branch stays where it is
 * (`git_fetch_force` moves it). Contacts the remote, so it may prompt.
 * @throws `TaskError` - if `branch` isn't one plain ref name
 * @throws Error - if the underlying git command fails
 */
export const git_fetch = async (
	git: SpawnProgram,
	origin: GitOrigin = 'origin',
	branch?: GitBranch,
	options?: SpawnCallOptions
): Promise<void> => {
	if (branch !== undefined) assert_git_ref_name(branch, 'branch');
	await run_git_fetch(git, origin, branch, options);
};

/**
 * Sets the local `branch` to the remote's, even when that drops commits only the local one has,
 * as the refspec `+branch:branch`. Contacts the remote, so it may prompt.
 * @throws `TaskError` - if `branch` isn't one plain ref name
 * @throws Error - if the underlying git command fails, as when `branch` is checked out
 */
export const git_fetch_force = async (
	git: SpawnProgram,
	origin: GitOrigin,
	branch: GitBranch,
	options?: SpawnCallOptions
): Promise<void> => {
	assert_git_ref_name(branch, 'branch');
	await run_git_fetch(git, origin, `+${branch}:${branch}`, options);
};

/**
 * Calls `git checkout`. By git's default, a `branch` that isn't local and is on exactly one
 * remote is created, tracking the remote's.
 * @returns the previous branch's name, `HEAD` if it was detached, or `null` if `branch` was
 * checked out already
 * @throws `TaskError` - if `branch` isn't one plain ref name, or the current branch is unborn
 * @throws Error - if the underlying git command fails, as for a name that's no ref, even if it's a path
 */
export const git_checkout = async (
	git: SpawnProgram,
	branch: GitBranch,
	options?: SpawnCallOptions
): Promise<GitBranch | null> => {
	assert_git_ref_name(branch, 'branch');
	const current_branch = await git_current_branch_name(git, options);
	if (branch === current_branch) return null;
	// `--`, or a name that's no ref but is a path restores that path, losing its edits
	const result = await git.run(['checkout', '--end-of-options', branch, '--'], options);
	if (!spawn_result_is_ok(result)) {
		throw Error(
			`git_checkout failed for branch '${branch}' with ${to_spawn_result_message(result)}`
		);
	}
	return current_branch;
};

/**
 * Calls `git pull`. Contacts the remote, so it may prompt.
 * @throws `TaskError` - if `branch` isn't one plain ref name
 * @throws Error - if the underlying git command fails, or `origin` begins with `-`
 */
export const git_pull = async (
	git: SpawnProgram,
	origin: GitOrigin = 'origin',
	branch?: GitBranch,
	options?: SpawnCallOptions
): Promise<void> => {
	if (origin.startsWith('-')) {
		throw Error(`git_pull refuses the origin '${escape_controls(origin)}' for beginning with -`);
	}
	if (branch !== undefined) assert_git_ref_name(branch, 'branch');
	const args = ['pull', origin];
	if (branch !== undefined) args.push(branch);
	const result = await git.run(args, options);
	if (!spawn_result_is_ok(result)) {
		const target = branch === undefined ? '' : ` for branch '${branch}'`;
		throw Error(`git_pull failed${target} with ${to_spawn_result_message(result)}`);
	}
};

/**
 * Calls `git push`. Contacts the remote, so it may prompt.
 * @param branch - defaults to the current branch
 * @throws `TaskError` - if `branch` isn't one plain ref name, or without it, when the current
 * branch is unborn or `HEAD` is detached
 * @throws Error - if the underlying git command fails
 */
export const git_push = async (
	git: SpawnProgram,
	origin: GitOrigin,
	branch?: GitBranch,
	options?: SpawnCallOptions,
	set_upstream = false
): Promise<void> => {
	const final_branch = await to_final_branch(git, branch, options);
	const args = ['push'];
	if (set_upstream) args.push('-u');
	args.push('--end-of-options', origin, final_branch);
	const result = await git.run(args, options);
	if (!spawn_result_is_ok(result)) {
		throw Error(
			`git_push failed for branch '${final_branch}' with ${to_spawn_result_message(result)}`
		);
	}
};

/**
 * Calls `git push`, setting upstream if the remote branch does not yet exist.
 * Contacts the remote, so it may prompt.
 * @param branch - defaults to the current branch
 * @throws `TaskError` - if `branch` isn't one plain ref name, or without it, when the current
 * branch is unborn or `HEAD` is detached
 * @throws Error - if the underlying git command fails
 */
export const git_push_to_create = async (
	git: SpawnProgram,
	origin: GitOrigin = 'origin',
	branch?: GitBranch,
	options?: SpawnCallOptions
): Promise<void> => {
	const final_branch = await to_final_branch(git, branch, options);
	const set_upstream = !(await git_remote_branch_exists(git, origin, final_branch, options));
	await git_push(git, origin, final_branch, options, set_upstream);
};

/**
 * Deletes a branch locally, even one that isn't merged.
 * @throws `TaskError` - if `branch` isn't one plain ref name
 * @throws Error - if the underlying git command fails
 */
export const git_delete_local_branch = async (
	git: SpawnProgram,
	branch: GitBranch,
	options?: SpawnCallOptions
): Promise<void> => {
	assert_git_ref_name(branch, 'branch');
	const result = await git.run(['branch', '-D', '--end-of-options', branch], options);
	if (!spawn_result_is_ok(result)) {
		throw Error(
			`git_delete_local_branch failed for branch '${branch}' with ${to_spawn_result_message(
				result
			)}`
		);
	}
};

/**
 * Returns the hash of the commit `HEAD` points at, or `null` when git gives none: on an unborn
 * branch, outside a repo, or in a repo git can't read.
 * @throws Error - if `git` was stopped rather than exiting, or its output was truncated
 */
export const git_current_commit_hash = async (
	git: SpawnProgram,
	options?: SpawnCallOptions
): Promise<string | null> => {
	const { stdout } = await git_out(
		git,
		['rev-parse', '--verify', '--quiet', 'HEAD^{commit}'],
		options
	);
	return stdout.trim() || null;
};

/**
 * Returns the abbreviated hash of the current branch's first commit. With several,
 * as after merging an unrelated history, it's the one `git rev-list` lists last, usually the oldest.
 * @throws Error - if there are no commits, or outside a repo
 */
export const git_current_branch_first_commit_hash = async (
	git: SpawnProgram,
	options?: SpawnCallOptions
): Promise<string> => {
	const { stdout } = await git_out(
		git,
		// `--`, or a file named `HEAD` makes the argument ambiguous
		['rev-list', '--max-parents=0', '--abbrev-commit', 'HEAD', '--'],
		options
	);
	const hash = stdout.trim().split('\n').at(-1);
	if (!hash) throw Error('git_current_branch_first_commit_hash failed');
	return hash;
};

/**
 * Whether the global git config, with the files it includes, sets `pull.rebase` to a value
 * git reads as true, like `true` or `yes`. The rebase modes, like `merges`, are `false`.
 */
export const git_check_setting_pull_rebase = async (
	git: SpawnProgram,
	options?: SpawnCallOptions
): Promise<boolean> => {
	const { stdout } = await git_out(
		git,
		['config', '--global', '--type=bool', '--includes', 'pull.rebase'],
		options
	);
	return stdout.trim() === 'true';
};
