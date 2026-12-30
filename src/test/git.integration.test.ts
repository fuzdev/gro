import { describe, test, assert, beforeEach, afterEach, vi } from 'vitest';

import { fs, type FsDir } from '#lib/fs.ts';
import {
	git_check_clean_workspace,
	git_check_setting_pull_rebase,
	git_check_upstream,
	git_check_workspace,
	git_checkout,
	git_current_branch_first_commit_hash,
	git_current_branch_name,
	git_current_commit_hash,
	git_delete_local_branch,
	git_fetch,
	git_head_subject,
	git_local_branch_exists,
	git_pull,
	git_push,
	git_push_to_create,
	git_remote_branch_exists,
	git_tag_exists
} from '#lib/git.ts';
import { create_fs_paths } from '#lib/fs_paths.ts';
import { to_fs_paths_options } from './fs_test_helpers.ts';
import { library_cache_key } from '#lib/library_load.ts';
import { spawn, type SpawnProgram } from '#lib/spawn.ts';

/*

Real git, in temporary directories only: a bare repo as the remote, a work repo, and a second
clone of the remote. User config can't leak in, as `GIT_CONFIG_GLOBAL` and `GIT_CONFIG_SYSTEM`
are `/dev/null` and the identity comes from `env`, set when the handle is made.
`GIT_CEILING_DIRECTORIES` stops git's search for a repo at the sandbox, so a directory that's no
repo is one wherever the temporary directory sits, even inside a repo.

*/

const IDENTITY = {
	GIT_CONFIG_GLOBAL: '/dev/null',
	GIT_CONFIG_SYSTEM: '/dev/null',
	GIT_AUTHOR_NAME: 'Fixture',
	GIT_AUTHOR_EMAIL: 'fixture@example.com',
	GIT_COMMITTER_NAME: 'Fixture',
	GIT_COMMITTER_EMAIL: 'fixture@example.com'
};

// each test runs many `git` processes, slow to start on a loaded machine
vi.setConfig({ testTimeout: 30_000, hookTimeout: 30_000 });

let base: FsDir & AsyncDisposable;
let git: SpawnProgram;
let work: FsDir;
let remote_path: string;

const run_ok = async (dir: FsDir, args: ReadonlyArray<string>): Promise<string> => {
	const output = await git.out(args, { cwd: dir });
	assert.strictEqual(output.kind, 'exited');
	assert.strictEqual(
		(output as { code: number }).code,
		0,
		`git ${args.join(' ')} failed: ${output.stderr}`
	);
	return output.stdout;
};

const create_git = (extra_env?: Record<string, string>): SpawnProgram =>
	spawn.program('git', {
		env: { ...IDENTITY, GIT_CEILING_DIRECTORIES: base.path, ...extra_env }
	});

const write_commit = async (dir: FsDir, name: string, message: string): Promise<void> => {
	await dir.write(name, message);
	await run_ok(dir, ['add', '--', name]);
	await run_ok(dir, ['commit', '-q', '-m', message]);
};

const to_message = async (promise: Promise<unknown>): Promise<string> => {
	try {
		await promise;
	} catch (error) {
		return (error as Error).message;
	}
	throw Error('expected a rejection');
};

beforeEach(async () => {
	base = await fs.temp_dir('gro-git-integration-');
	git = create_git();
	await base.mkdir('remote.git');
	await base.mkdir('work');
	remote_path = base.path + '/remote.git';
	await run_ok(base.dir('remote.git'), ['init', '-q', '--bare', '-b', 'main']);
	work = base.dir('work');
	await run_ok(work, ['init', '-q', '-b', 'main']);
	await run_ok(work, ['remote', 'add', 'origin', remote_path]);
	await write_commit(work, 'a.txt', 'first');
});

afterEach(async () => {
	await base[Symbol.asyncDispose]();
});

describe('git over a real repo', () => {
	test('reads the branch, the commit, and the first commit', async () => {
		const head = (await run_ok(work, ['rev-parse', 'HEAD'])).trim();
		assert.strictEqual(await git_current_branch_name(git, { cwd: work }), 'main');
		assert.strictEqual(await git_current_commit_hash(git, { cwd: work }), head);
		await write_commit(work, 'b.txt', 'second');
		assert.isTrue(head.startsWith(await git_current_branch_first_commit_hash(git, { cwd: work })));
	});

	test('a directory that is no repo reports no status and no commit', async () => {
		await base.mkdir('plain');
		const plain = base.dir('plain');
		assert.isNull(await git_check_workspace(git, { cwd: plain }));
		assert.strictEqual(await git_current_commit_hash(git, { cwd: plain }), null);
		assert.include(
			await to_message(git_current_branch_name(git, { cwd: plain })),
			'git_current_branch_name failed'
		);
	});

	test('an unborn branch throws naming the case and the fix', async () => {
		await base.mkdir('unborn');
		const unborn = base.dir('unborn');
		await run_ok(unborn, ['init', '-q', '-b', 'main']);
		const message = await to_message(git_current_branch_name(git, { cwd: unborn }));
		assert.include(message, 'unborn');
		assert.include(message, 'make a first commit');
		assert.strictEqual(await git_current_commit_hash(git, { cwd: unborn }), null);
	});

	test('a detached HEAD reads as the literal HEAD', async () => {
		await run_ok(work, ['checkout', '-q', '--detach']);
		assert.strictEqual(await git_current_branch_name(git, { cwd: work }), 'HEAD');
	});

	test('reads the workspace status', async () => {
		assert.isNull(await git_check_clean_workspace(git, { cwd: work }));
		await work.write('a.txt', 'changed');
		await work.write('new.txt', 'new');
		const status = await git_check_workspace(git, { cwd: work });
		assert.ok(status);
		assert.isTrue(status.unstaged_changes);
		assert.isTrue(status.untracked_files);
		assert.isFalse(status.staged_changes);
		assert.include((await git_check_clean_workspace(git, { cwd: work })) ?? '', 'unstaged changes');
	});

	test('untracked files count when the config hides them from `git status`', async () => {
		await base.write('gitconfig', '[status]\n\tshowUntrackedFiles = no\n');
		const hiding = create_git({ GIT_CONFIG_GLOBAL: base.path + '/gitconfig' });
		await work.write('new.txt', 'new');
		const status = await git_check_workspace(hiding, { cwd: work });
		assert.ok(status);
		assert.isTrue(status.untracked_files);
	});

	test('git_check_upstream reads each kind against the local tracking ref', async () => {
		assert.deepEqual(await git_check_upstream(git, { cwd: work }), {
			kind: 'no_upstream',
			branch: 'main'
		});
		await git_push(git, 'origin', 'main', { cwd: work });
		await run_ok(work, ['branch', '-q', '--set-upstream-to=origin/main']);
		assert.deepEqual(await git_check_upstream(git, { cwd: work }), {
			kind: 'tracking',
			branch: 'main',
			upstream: 'origin/main',
			ahead: 0
		});
		await write_commit(work, 'b.txt', 'second');
		await write_commit(work, 'c.txt', 'third');
		assert.deepEqual(await git_check_upstream(git, { cwd: work }), {
			kind: 'tracking',
			branch: 'main',
			upstream: 'origin/main',
			ahead: 2
		});
		// a tag named like the branch makes its short name `heads/main`, which must not leak
		await run_ok(work, ['tag', 'main']);
		assert.deepEqual(await git_check_upstream(git, { cwd: work }), {
			kind: 'tracking',
			branch: 'main',
			upstream: 'origin/main',
			ahead: 2
		});
		await run_ok(work, ['tag', '-d', 'main']);
		await run_ok(work, ['update-ref', '-d', 'refs/remotes/origin/main']);
		assert.deepEqual(await git_check_upstream(git, { cwd: work }), {
			kind: 'gone',
			branch: 'main'
		});
		// as in a `--single-branch` clone, whose refspec leaves the upstream out
		await run_ok(work, ['config', 'branch.main.merge', 'refs/heads/other']);
		await run_ok(work, [
			'config',
			'remote.origin.fetch',
			'+refs/heads/main:refs/remotes/origin/main'
		]);
		assert.deepEqual(await git_check_upstream(git, { cwd: work }), {
			kind: 'gone',
			branch: 'main'
		});
		await run_ok(work, ['branch', '-q', 'base']);
		await run_ok(work, ['branch', '-q', '--set-upstream-to=base']);
		assert.deepEqual(await git_check_upstream(git, { cwd: work }), {
			kind: 'local_upstream',
			branch: 'main',
			upstream: 'base'
		});
		await run_ok(work, ['checkout', '-q', '--detach']);
		assert.deepEqual(await git_check_upstream(git, { cwd: work }), { kind: 'detached' });
		await base.mkdir('plain');
		assert.isNull(await git_check_upstream(git, { cwd: base.dir('plain') }));
	});

	test('git_check_upstream throws on an unborn branch, naming it', async () => {
		await base.mkdir('unborn');
		const unborn = base.dir('unborn');
		await run_ok(unborn, ['init', '-q', '-b', 'main']);
		assert.include(await to_message(git_check_upstream(git, { cwd: unborn })), 'unborn');
	});

	test('git_check_upstream throws on an unborn branch with a fetched upstream', async () => {
		await base.mkdir('unborn');
		const unborn = base.dir('unborn');
		await run_ok(unborn, ['init', '-q', '-b', 'main']);
		await run_ok(unborn, ['fetch', '-q', work.path, 'main:refs/remotes/origin/main']);
		await run_ok(unborn, ['remote', 'add', 'origin', remote_path]);
		await run_ok(unborn, ['config', 'branch.main.remote', 'origin']);
		await run_ok(unborn, ['config', 'branch.main.merge', 'refs/heads/main']);
		assert.include(
			await to_message(git_check_upstream(git, { cwd: unborn })),
			"git rev-list --count failed for branch 'main'"
		);
	});

	test('git_checkout switches branches and reports the previous one', async () => {
		await run_ok(work, ['branch', 'other']);
		assert.strictEqual(await git_checkout(git, 'other', { cwd: work }), 'main');
		assert.strictEqual(await git_current_branch_name(git, { cwd: work }), 'other');
		assert.isNull(await git_checkout(git, 'other', { cwd: work }));
	});

	test('git_checkout fails with the branch named', async () => {
		assert.include(
			await to_message(git_checkout(git, 'missing', { cwd: work })),
			"git_checkout failed for branch 'missing'"
		);
	});

	test('git_checkout refuses a name that is only a path, keeping its edits', async () => {
		await work.write('a.txt', 'edited');
		assert.include(
			await to_message(git_checkout(git, 'a.txt', { cwd: work })),
			"git_checkout failed for branch 'a.txt'"
		);
		assert.strictEqual(await work.read_text('a.txt'), 'edited');
		// a branch of that name still checks out
		await run_ok(work, ['branch', 'a.txt']);
		assert.strictEqual(await git_checkout(git, 'a.txt', { cwd: work }), 'main');
		assert.strictEqual(await git_current_branch_name(git, { cwd: work }), 'a.txt');
	});

	test('git_current_branch_name reads a branch that shares its name with a tag', async () => {
		await run_ok(work, ['tag', 'main']);
		assert.strictEqual(await git_current_branch_name(git, { cwd: work }), 'main');
		assert.isNull(await git_checkout(git, 'main', { cwd: work }));
	});

	test('git_current_branch_first_commit_hash reads the oldest of several roots', async () => {
		const date = '2001-01-01T00:00:00Z';
		const old_git = create_git({ GIT_AUTHOR_DATE: date, GIT_COMMITTER_DATE: date });
		await run_ok(work, ['checkout', '-q', '--orphan', 'other']);
		const committed = await old_git.out(['commit', '-q', '-m', 'older root'], { cwd: work });
		assert.strictEqual(committed.kind, 'exited', committed.stderr);
		const older = (await run_ok(work, ['rev-parse', '--short', 'HEAD'])).trim();
		await run_ok(work, ['checkout', '-q', 'main']);
		await run_ok(work, ['merge', '-q', '--allow-unrelated-histories', '-m', 'merge', 'other']);
		assert.strictEqual(await git_current_branch_first_commit_hash(git, { cwd: work }), older);
	});

	test('git_current_branch_first_commit_hash reads HEAD beside a file of that name', async () => {
		const first = (await run_ok(work, ['rev-parse', '--short', 'HEAD'])).trim();
		await work.write('HEAD', '');
		assert.strictEqual(await git_current_branch_first_commit_hash(git, { cwd: work }), first);
	});

	test('git_local_branch_exists and git_delete_local_branch', async () => {
		await run_ok(work, ['branch', 'old']);
		assert.isTrue(await git_local_branch_exists(git, 'old', { cwd: work }));
		await git_delete_local_branch(git, 'old', { cwd: work });
		assert.isFalse(await git_local_branch_exists(git, 'old', { cwd: work }));
	});

	test('git_delete_local_branch fails with the branch named', async () => {
		assert.include(
			await to_message(git_delete_local_branch(git, 'missing', { cwd: work })),
			"git_delete_local_branch failed for branch 'missing'"
		);
	});

	test('git_check_setting_pull_rebase reads the global config', async () => {
		assert.isFalse(await git_check_setting_pull_rebase(git, { cwd: work }));
		await base.write('gitconfig', '[pull]\n\trebase = true\n');
		const configured = create_git({ GIT_CONFIG_GLOBAL: base.path + '/gitconfig' });
		assert.isTrue(await git_check_setting_pull_rebase(configured, { cwd: work }));
	});

	test('git_check_setting_pull_rebase reads the values git reads as true, and an included file', async () => {
		const configured = create_git({ GIT_CONFIG_GLOBAL: base.path + '/gitconfig' });
		const cases: Array<[value: string, expected: boolean]> = [
			['yes', true],
			['on', true],
			['1', true],
			['True', true],
			['false', false],
			['no', false],
			// rebase modes, which are no boolean
			['merges', false],
			['interactive', false]
		];
		for (const [value, expected] of cases) {
			await base.write('gitconfig', `[pull]\n\trebase = ${value}\n`);
			assert.strictEqual(
				await git_check_setting_pull_rebase(configured, { cwd: work }),
				expected,
				value
			);
		}
		await base.write('included', '[pull]\n\trebase = true\n');
		await base.write('gitconfig', '[include]\n\tpath = included\n');
		assert.isTrue(await git_check_setting_pull_rebase(configured, { cwd: work }));
	});
});

describe('the release commit reads', () => {
	test('`git_head_subject` reads the subject of `HEAD`, with no body', async () => {
		await run_ok(work, ['commit', '-q', '--allow-empty', '-m', 'publish v1.0.0', '-m', 'body']);
		assert.strictEqual(await git_head_subject(git, { cwd: work }), 'publish v1.0.0');
	});

	test('`git_head_subject` reads only the subject when the config shows signatures', async () => {
		// a commit holding a signature no key checks, so the test needs no signing tool
		const commit = await run_ok(work, ['cat-file', 'commit', 'HEAD']);
		await work.write(
			'signed',
			commit.replace(
				'\n\n',
				'\ngpgsig -----BEGIN SSH SIGNATURE-----\n AAAA\n -----END SSH SIGNATURE-----\n\n'
			)
		);
		const signed = await run_ok(work, ['hash-object', '-t', 'commit', '-w', 'signed']);
		await run_ok(work, ['reset', '-q', signed.trim()]);
		await run_ok(work, ['config', 'log.showSignature', 'true']);
		// the signature's status reaches a plain `log`, so the read below has one to leave out
		assert.notStrictEqual((await run_ok(work, ['log', '-1', '--format=%s'])).trim(), 'first');
		assert.strictEqual(await git_head_subject(git, { cwd: work }), 'first');
	});

	test('`git_head_subject` is null on an unborn branch', async () => {
		await base.mkdir('unborn');
		const unborn = base.dir('unborn');
		await run_ok(unborn, ['init', '-q', '-b', 'main']);
		assert.isNull(await git_head_subject(git, { cwd: unborn }));
	});

	test('`git_tag_exists` sees a tag and not a branch of that name', async () => {
		await run_ok(work, ['branch', 'v2.0.0']);
		assert.isFalse(await git_tag_exists(git, 'v2.0.0', { cwd: work }));
		await run_ok(work, ['tag', 'v2.0.0', '-m', 'v2.0.0']);
		assert.isTrue(await git_tag_exists(git, 'v2.0.0', { cwd: work }));
	});
});

describe('git_current_commit_hash follows HEAD', () => {
	test('a clone with a new local commit reads that commit, not origin/HEAD', async () => {
		await git_push_to_create(git, 'origin', 'main', { cwd: work });
		await base.mkdir('clone');
		const clone = base.dir('clone');
		await run_ok(clone, ['clone', '-q', remote_path, '.']);
		await write_commit(clone, 'b.txt', 'local');
		const head = (await run_ok(clone, ['rev-parse', 'HEAD'])).trim();
		const origin_head = (await run_ok(clone, ['rev-parse', 'refs/remotes/origin/HEAD'])).trim();
		assert.notStrictEqual(head, origin_head);
		assert.strictEqual(await git_current_commit_hash(git, { cwd: clone }), head);
	});

	test('a branch whose name ends like the current one does not shadow it', async () => {
		const first = (await run_ok(work, ['rev-parse', 'HEAD'])).trim();
		await write_commit(work, 'b.txt', 'second');
		// `a/main` at the older commit, what a tail-matching ref lookup could pick
		await run_ok(work, ['branch', 'a/main', first]);
		const head = (await run_ok(work, ['rev-parse', 'HEAD'])).trim();
		assert.notStrictEqual(head, first);
		assert.strictEqual(await git_current_commit_hash(git, { cwd: work }), head);
	});

	test('a detached HEAD reads as its commit', async () => {
		const first = (await run_ok(work, ['rev-parse', 'HEAD'])).trim();
		await write_commit(work, 'b.txt', 'second');
		await run_ok(work, ['checkout', '-q', first]);
		assert.strictEqual(await git_current_commit_hash(git, { cwd: work }), first);
	});

	test('an unborn branch reads as null, and does not throw', async () => {
		await base.mkdir('unborn');
		const unborn = base.dir('unborn');
		await run_ok(unborn, ['init', '-q', '-b', 'main']);
		assert.strictEqual(await git_current_commit_hash(git, { cwd: unborn }), null);
	});
});

describe('a repo git can not read', () => {
	const assert_status_throws = async (program: SpawnProgram, expected: string): Promise<void> => {
		const message = await to_message(git_check_workspace(program, { cwd: work }));
		assert.include(message, 'git status failed');
		assert.include(message, expected);
	};

	test('a corrupted index throws rather than reading as clean', async () => {
		await work.write('.git/index', 'garbage');
		await assert_status_throws(git, 'index file');
		assert.include(
			await to_message(git_check_clean_workspace(git, { cwd: work })),
			'git status failed'
		);
	});

	test('dubious ownership throws rather than reading as clean', async () => {
		const dubious = create_git({ GIT_TEST_ASSUME_DIFFERENT_OWNER: '1' });
		await assert_status_throws(dubious, 'dubious ownership');
	});

	test('a bad config throws rather than reading as clean', async () => {
		await work.write('.git/config', '[core\nbroken');
		await assert_status_throws(git, 'bad config');
	});

	test('a broken submodule throws rather than reading as not a repo', async () => {
		await run_ok(work, ['-c', 'protocol.file.allow=always', 'submodule', 'add', work.path, 'sub']);
		await work.remove('.git/modules/sub', { recursive: true });
		// the submodule's gitfile names a directory that's gone, so git fails on the repo it
		// found, in wording that varies by version, never discovery's "or any of the parents"
		assert.strictEqual((await work.read_text('sub/.git')).trim(), 'gitdir: ../.git/modules/sub');
		await assert_status_throws(git, 'git status failed with code 128: fatal: ');
	});

	test('the library cache key is null over a corrupted index, not a thrown error', async () => {
		await work.write('.git/index', 'garbage');
		assert.isNull(
			await library_cache_key(
				{ fs_paths: create_fs_paths(fs, to_fs_paths_options()), git },
				work.path
			)
		);
	});
});

describe('git against a local bare remote', () => {
	test('pushes, creating the branch with upstream, then fetches and pulls', async () => {
		assert.isFalse(await git_remote_branch_exists(git, 'origin', 'main', { cwd: work }));
		await git_push_to_create(git, 'origin', 'main', { cwd: work });
		assert.isTrue(await git_remote_branch_exists(git, 'origin', 'main', { cwd: work }));
		assert.strictEqual(
			(await run_ok(work, ['rev-parse', '--abbrev-ref', '--symbolic-full-name', '@{u}'])).trim(),
			'origin/main'
		);

		// a second clone advances the remote, which the first fetches and pulls
		await base.mkdir('other');
		const other = base.dir('other');
		await run_ok(other, ['clone', '-q', remote_path, '.']);
		await write_commit(other, 'b.txt', 'second');
		await git_push(git, 'origin', 'main', { cwd: other });

		await git_fetch(git, 'origin', 'main', { cwd: work });
		assert.isFalse(await work.exists('b.txt'));
		await git_pull(git, 'origin', 'main', { cwd: work });
		assert.isTrue(await work.exists('b.txt'));

		// a repeat push finds the branch and doesn't reset its upstream
		await git_push_to_create(git, 'origin', 'main', { cwd: work });
		assert.isTrue(await git_remote_branch_exists(git, 'origin', 'main', { cwd: work }));
	});

	test('git_fetch fails naming the origin and branch', async () => {
		const message = await to_message(git_fetch(git, 'nope', 'main', { cwd: work }));
		assert.include(message, "git_fetch failed for origin 'nope'");
	});

	test('git_push fails naming the branch', async () => {
		const message = await to_message(git_push(git, 'nope', 'main', { cwd: work }));
		assert.include(message, "git_push failed for branch 'main'");
	});

	test('git_remote_branch_exists throws on a remote it cannot read', async () => {
		const message = await to_message(git_remote_branch_exists(git, 'nope', 'main', { cwd: work }));
		assert.include(message, 'git_remote_branch_exists failed');
	});
});

describe('names beginning with -', () => {
	const MARKER_NAME = 'pwned';

	const assert_no_marker = async (): Promise<void> => {
		assert.isFalse(await base.exists(MARKER_NAME), 'expected git not to run the option');
	};

	test('an origin beginning with - runs nothing in fetch, push, or ls-remote', async () => {
		const marker = base.path + '/' + MARKER_NAME;
		await to_message(git_fetch(git, `--upload-pack=touch ${marker}`, 'main', { cwd: work }));
		await to_message(git_push(git, `--receive-pack=touch ${marker}`, 'main', { cwd: work }));
		await to_message(
			git_remote_branch_exists(git, `--upload-pack=touch ${marker}`, 'main', { cwd: work })
		);
		await assert_no_marker();
	});

	test('git_pull refuses an origin beginning with -', async () => {
		const marker = base.path + '/' + MARKER_NAME;
		assert.include(
			await to_message(git_pull(git, `--upload-pack=touch ${marker}`, 'main', { cwd: work })),
			'beginning with -'
		);
		await assert_no_marker();
	});

	test('a refspec, a pattern, and a leading - are refused before git runs', async () => {
		await git_push(git, 'origin', 'main', { cwd: work });
		await run_ok(work, ['branch', 'other']);
		for (const name of [':main', 'ma*', 'main:other', '--force']) {
			assert.include(
				await to_message(git_push(git, 'origin', name, { cwd: work })),
				'gro refuses the git branch'
			);
		}
		// the refused origin prints its controls escaped
		assert.include(
			await to_message(git_pull(git, '-x\u001b', 'main', { cwd: work })),
			"git_pull refuses the origin '-x\\u{1b}'"
		);
		// the refused name prints its controls escaped
		assert.include(
			await to_message(git_push(git, 'origin', ':ma\u001bin', { cwd: work })),
			"gro refuses the git branch ':ma\\u{1b}in'"
		);
		await to_message(git_checkout(git, '--orphan=x', { cwd: work }));
		await to_message(git_delete_local_branch(git, '--force', { cwd: work }));
		assert.strictEqual(await git_current_branch_name(git, { cwd: work }), 'main');
		assert.isTrue(await git_local_branch_exists(git, 'other', { cwd: work }));
		assert.isTrue(await git_remote_branch_exists(git, 'origin', 'main', { cwd: work }));
	});

	test('the refused names match git except where a command reads more into one', async () => {
		const check = async (name: string): Promise<boolean> => {
			const output = await git.out(['check-ref-format', '--branch', name], { cwd: work });
			return output.kind === 'exited' && output.code === 0;
		};
		// `git check-ref-format --branch` accepts these, which is why they're refused here
		for (const name of ['+x', 'refs/heads/x', '@', 'a\u202eb', 'a\u0085b', 'a\u2028b']) {
			assert.isTrue(await check(name), `expected git to accept '${name}'`);
			assert.include(
				await to_message(git_local_branch_exists(git, name, { cwd: work })),
				'gro refuses'
			);
		}
		for (const name of ['feature/a.b', 'a@b', 'a./b', 'v1.0.0+build', '日本語', 'café']) {
			assert.isTrue(await check(name), `expected git to accept '${name}'`);
			assert.isFalse(await git_local_branch_exists(git, name, { cwd: work }));
		}
		for (const name of [':a', 'ma*', 'a:b', '-x', 'HEAD', 'a..b', 'a.lock', 'a/.b', 'a.', 'a//b']) {
			assert.isFalse(await check(name), `expected git to refuse '${name}'`);
		}
	});
});
