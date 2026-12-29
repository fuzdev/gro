import { describe, test, assert } from 'vitest';

import {
	git_check_clean_workspace,
	git_check_fully_staged_workspace,
	git_check_setting_pull_rebase,
	git_check_upstream,
	git_check_workspace,
	git_head_is_on_upstream,
	git_head_subject,
	git_tag_exists,
	git_checkout,
	git_current_branch_first_commit_hash,
	git_current_branch_name,
	git_current_commit_hash,
	git_delete_local_branch,
	git_fetch,
	git_fetch_force,
	git_local_branch_exists,
	git_pull,
	git_push,
	git_push_to_create,
	git_remote_branch_exists,
	git_upstream_status_message,
	GIT_LOCAL_PASS_ENV,
	to_git_program,
	type GitUpstreamStatus
} from '#lib/git.ts';
import type { SpawnOutput, SpawnProgram, SpawnResult } from '#lib/spawn.ts';
import { TaskError } from '#lib/task_error.ts';

import { create_mock_spawn } from './spawn_mocks.ts';

interface Call {
	method: 'run' | 'out';
	args: ReadonlyArray<string>;
}

const EXITED_OK: SpawnResult = { kind: 'exited', code: 0 };

const to_output = (result: SpawnResult, stdout = ''): SpawnOutput => ({
	...result,
	stdout,
	stderr: '',
	truncated: false
});

/**
 * A program that records how it was called, resolving `run` to `run_result`
 * and `out` to `out_output`.
 */
const create_recording_program = (
	run_result: SpawnResult = EXITED_OK,
	out_output: SpawnOutput = to_output(EXITED_OK, 'main\n')
): { program: SpawnProgram; calls: Array<Call> } => {
	const calls: Array<Call> = [];
	return {
		calls,
		program: {
			name: 'git',
			path: '/mock/git',
			run: async (args) => {
				calls.push({ method: 'run', args });
				return run_result;
			},
			out: async (args) => {
				calls.push({ method: 'out', args });
				return out_output;
			},
			out_bytes: () => {
				throw Error('no out_bytes');
			},
			start: () => {
				throw Error('no start');
			}
		}
	};
};

describe('git argv and how each command runs', () => {
	test('a command that reaches a remote or deletes a branch runs with `run`', async () => {
		const cases: Array<[(git: SpawnProgram) => Promise<unknown>, ReadonlyArray<string>]> = [
			[(git) => git_fetch(git, 'origin', 'main'), ['fetch', '--end-of-options', 'origin', 'main']],
			[
				(git) => git_fetch_force(git, 'origin', 'deploy'),
				['fetch', '--end-of-options', 'origin', '+deploy:deploy']
			],
			[(git) => git_pull(git, 'origin', 'main'), ['pull', 'origin', 'main']],
			[(git) => git_push(git, 'origin', 'main'), ['push', '--end-of-options', 'origin', 'main']],
			[
				(git) => git_push(git, 'origin', 'main', undefined, true),
				['push', '-u', '--end-of-options', 'origin', 'main']
			],
			[
				(git) => git_remote_branch_exists(git, 'origin', 'main'),
				['ls-remote', '--exit-code', '--heads', '--end-of-options', 'origin', 'refs/heads/main']
			],
			[(git) => git_delete_local_branch(git, 'old'), ['branch', '-D', '--end-of-options', 'old']]
		];
		for (const [call, args] of cases) {
			const { program, calls } = create_recording_program();
			await call(program);
			assert.deepEqual(calls, [{ method: 'run', args }]);
		}
	});

	test('git_checkout reads the branch with `out` and checks out with `run`', async () => {
		const { program, calls } = create_recording_program();
		assert.strictEqual(await git_checkout(program, 'other'), 'main');
		assert.deepEqual(calls, [
			{ method: 'out', args: ['rev-parse', '--symbolic-full-name', 'HEAD'] },
			{ method: 'run', args: ['checkout', '--end-of-options', 'other', '--'] }
		]);
	});

	test('git_push_to_create runs the existence check and the push with `run`', async () => {
		const { program, calls } = create_recording_program({ kind: 'exited', code: 2 });
		await git_push_to_create(program, 'origin', 'deploy').catch(() => undefined);
		assert.deepEqual(calls[0], {
			method: 'run',
			args: [
				'ls-remote',
				'--exit-code',
				'--heads',
				'--end-of-options',
				'origin',
				'refs/heads/deploy'
			]
		});
		assert.deepEqual(calls[1], {
			method: 'run',
			args: ['push', '-u', '--end-of-options', 'origin', 'deploy']
		});
	});

	test('a local read captures with `out`', async () => {
		const cases: Array<[(git: SpawnProgram) => Promise<unknown>, ReadonlyArray<string>]> = [
			[git_current_branch_name, ['rev-parse', '--symbolic-full-name', 'HEAD']],
			[git_check_workspace, ['status', '--porcelain', '-z', '--untracked-files=normal']],
			[git_head_subject, ['log', '-1', '--no-show-signature', '--format=%s']],
			[
				(git) => git_tag_exists(git, 'v1.0.0'),
				['show-ref', '--quiet', '--end-of-options', 'refs/tags/v1.0.0']
			],
			[
				(git) => git_local_branch_exists(git, 'main'),
				['show-ref', '--quiet', '--end-of-options', 'refs/heads/main']
			],
			[git_current_commit_hash, ['rev-parse', '--verify', '--quiet', 'HEAD^{commit}']],
			[
				git_current_branch_first_commit_hash,
				['rev-list', '--max-parents=0', '--abbrev-commit', 'HEAD', '--']
			],
			[
				git_check_setting_pull_rebase,
				['config', '--global', '--type=bool', '--includes', 'pull.rebase']
			]
		];
		for (const [call, args] of cases) {
			const { program, calls } = create_recording_program();
			await call(program);
			assert.deepEqual(calls, [{ method: 'out', args }]);
		}
	});
});

describe('git_pull origins beginning with -', () => {
	test('refuses one without running git', async () => {
		const { program, calls } = create_recording_program();
		let error: unknown;
		try {
			await git_pull(program, '--upload-pack=touch /tmp/x', 'main');
		} catch (e) {
			error = e;
		}
		assert.instanceOf(error, Error);
		assert.include(error.message, 'beginning with -');
		assert.deepEqual(calls, []);
	});
});

describe('ref names from a caller', () => {
	const REFUSED: ReadonlyArray<string> = [
		':deploy',
		'a:b',
		'ma*',
		'-x',
		'--force',
		'+x',
		'+a:b',
		'refs/heads/x',
		'refs/tags/v1',
		'HEAD',
		'@',
		'@{-1}',
		'a..b',
		'a b',
		'a\x7fb',
		// what gro's printer escapes: a C0 and a C1 control, a format character, a line separator
		'a\x1bb',
		'a\x85b',
		'a\u202eb',
		'a\u2028b',
		'a~1',
		'a^',
		'a?b',
		'a[b',
		'a\\b',
		'a.lock',
		'a.lock/b',
		'a/.b',
		'.a',
		'a.',
		'/a',
		'a/',
		'a//b',
		''
	];
	const ALLOWED: ReadonlyArray<string> = [
		'main',
		'feature/a.b',
		'a@b',
		'a./b',
		'v1.0.0+build',
		'a+b',
		'a-b',
		'a.locked',
		'x/refs/y',
		'日本語',
		'café'
	];
	type Call = (git: SpawnProgram, name: string) => Promise<unknown>;
	const CALLS: ReadonlyArray<[string, Call]> = [
		['git_push', (git, name) => git_push(git, 'origin', name)],
		['git_push_to_create', (git, name) => git_push_to_create(git, 'origin', name)],
		['git_pull', (git, name) => git_pull(git, 'origin', name)],
		['git_fetch', (git, name) => git_fetch(git, 'origin', name)],
		['git_fetch_force', (git, name) => git_fetch_force(git, 'origin', name)],
		['git_checkout', (git, name) => git_checkout(git, name)],
		['git_delete_local_branch', (git, name) => git_delete_local_branch(git, name)],
		['git_remote_branch_exists', (git, name) => git_remote_branch_exists(git, 'origin', name)],
		['git_local_branch_exists', (git, name) => git_local_branch_exists(git, name)],
		['git_tag_exists', (git, name) => git_tag_exists(git, name)]
	];

	test.each(CALLS)('%s refuses every non-plain name without running git', async (_, call) => {
		for (const name of REFUSED) {
			const { program, calls } = create_recording_program();
			let error: unknown;
			try {
				await call(program, name);
			} catch (e) {
				error = e;
			}
			assert.instanceOf(error, TaskError, `expected a refusal of '${name}'`);
			assert.deepEqual(calls, [], `expected no git call for '${name}'`);
		}
	});

	test.each(CALLS)('%s runs git for a legal name', async (_, call) => {
		for (const name of ALLOWED) {
			const { program, calls } = create_recording_program();
			await call(program, name);
			assert.isAbove(calls.length, 0, `expected a git call for '${name}'`);
		}
	});

	test('the refusal holds for a name `git check-ref-format --branch` accepts', async () => {
		const { program } = create_recording_program();
		let error: unknown;
		try {
			await git_checkout(program, '@');
		} catch (e) {
			error = e;
		}
		assert.instanceOf(error, TaskError);
		assert.include(error.message, 'not `HEAD` or `@`');
	});

	test('a name holding a character gro escapes is refused naming the class, the name escaped', async () => {
		for (const [name, printed] of [
			['a\u202eb', 'a\\u{202e}b'],
			['a\x85b', 'a\\u{85}b'],
			['a\x1bb', 'a\\u{1b}b']
		] as const) {
			const { program } = create_recording_program();
			let error: unknown;
			try {
				await git_checkout(program, name);
			} catch (e) {
				error = e;
			}
			assert.instanceOf(error, TaskError);
			assert.strictEqual(
				error.message,
				`gro refuses the git branch '${printed}': it holds a control or format character, ` +
					'shown here as its escape, which a terminal would act on if printed as it is'
			);
		}
	});

	test('git_push refuses the current branch on a detached HEAD', async () => {
		const { program, calls } = create_recording_program(EXITED_OK, to_output(EXITED_OK, 'HEAD\n'));
		let error: unknown;
		try {
			await git_push(program, 'origin');
		} catch (e) {
			error = e;
		}
		assert.instanceOf(error, TaskError);
		assert.include(error.message, 'detached');
		assert.deepEqual(calls, [
			{ method: 'out', args: ['rev-parse', '--symbolic-full-name', 'HEAD'] }
		]);
	});
});

describe('an origin a failure names', () => {
	test('prints its controls escaped, as no gate checks an origin', async () => {
		const failed_run: SpawnResult = { kind: 'exited', code: 128 };
		for (const [name, call, expected] of [
			[
				'git_remote_branch_exists',
				(program: SpawnProgram) => git_remote_branch_exists(program, 'o\u001b', 'main'),
				"git_remote_branch_exists failed for origin 'o\\u{1b}' and branch 'main'"
			],
			[
				'git_fetch',
				(program: SpawnProgram) => git_fetch(program, 'o\u001b', 'main'),
				"git_fetch failed for origin 'o\\u{1b}' and branch 'main'"
			]
		] as const) {
			const { program } = create_recording_program(failed_run, to_output(failed_run));
			let error: unknown;
			try {
				await call(program);
			} catch (e) {
				error = e;
			}
			assert.instanceOf(error, Error, name);
			assert.include(error.message, expected, name);
		}
	});
});

describe('a fetch or pull of no branch', () => {
	test.each([
		['git_fetch', git_fetch, "git_fetch failed for origin 'origin' with code 1"],
		['git_pull', git_pull, 'git_pull failed with code 1']
	] as const)('%s fails naming no branch', async (_, call, expected) => {
		const { program } = create_recording_program({ kind: 'exited', code: 1 });
		let error: unknown;
		try {
			await call(program);
		} catch (e) {
			error = e;
		}
		assert.instanceOf(error, Error);
		assert.strictEqual(error.message, expected);
	});
});

describe('how a stopped git reads', () => {
	const TIMED_OUT: SpawnResult = {
		kind: 'timed_out',
		code: null,
		signal: 'SIGTERM',
		signal_number: 15
	};

	test('a stopped local read throws instead of passing partial output as an answer', async () => {
		const { program } = create_recording_program(EXITED_OK, to_output(TIMED_OUT));
		for (const call of [
			() => git_check_workspace(program),
			() => git_current_commit_hash(program),
			() => git_current_branch_name(program)
		]) {
			let error: unknown;
			try {
				await call();
			} catch (e) {
				error = e;
			}
			assert.instanceOf(error, Error);
			assert.include(error.message, 'timed out');
		}
	});

	test('a truncated local read throws, an exit of 0 notwithstanding', async () => {
		const { program } = create_recording_program(EXITED_OK, {
			...to_output(EXITED_OK, ' M a.ts\0'),
			truncated: true
		});
		for (const call of [
			() => git_check_workspace(program),
			() => git_current_commit_hash(program),
			() => git_current_branch_name(program)
		]) {
			let error: unknown;
			try {
				await call();
			} catch (e) {
				error = e;
			}
			assert.instanceOf(error, Error);
			assert.include(error.message, 'truncated');
			assert.notInclude(error.message, 'code 0');
		}
	});

	test('a stopped fetch fails with the reason', async () => {
		const { program } = create_recording_program(TIMED_OUT);
		let error: unknown;
		try {
			await git_fetch(program, 'origin', 'main');
		} catch (e) {
			error = e;
		}
		assert.instanceOf(error, Error);
		assert.include(error.message, 'timed out');
	});

	test('a non-repo reads as no status and no commit, and as clean to the clean checks', async () => {
		const { program } = create_recording_program(EXITED_OK, {
			...to_output({ kind: 'exited', code: 128 }),
			stderr: 'fatal: not a git repository (or any of the parent directories): .git\n'
		});
		assert.isNull(await git_check_workspace(program));
		assert.isNull(await git_check_clean_workspace(program));
		assert.isNull(await git_check_fully_staged_workspace(program));
		assert.strictEqual(await git_current_commit_hash(program), null);
	});

	test('any other non-zero status throws rather than reading as clean', async () => {
		const stderrs = [
			'fatal: .git/index: index file smaller than expected\n',
			"fatal: detected dubious ownership in repository at '/repo'\n" +
				'To add an exception for this directory, call:\n\n\tgit config --global --add safe.directory /repo\n',
			'fatal: bad config line 1 in file .git/config\n',
			"fatal: cannot read 'a\u202eb'\n",
			// a broken submodule's gitfile, in the wording git 2.47 uses
			'fatal: not a git repository: sub/../.git/modules/sub\n'
		];
		for (const stderr of stderrs) {
			const { program } = create_recording_program(EXITED_OK, {
				...to_output({ kind: 'exited', code: 128 }),
				stderr
			});
			let error: unknown;
			try {
				await git_check_workspace(program);
			} catch (e) {
				error = e;
			}
			assert.instanceOf(error, Error);
			assert.include(error.message, 'git status failed with code 128');
			assert.include(error.message, stderr.trim().replace('\u202e', '\\u{202e}'));
		}
	});

	test('git_remote_branch_exists reads exit 2 as false and other failures as a throw', async () => {
		assert.strictEqual(
			await git_remote_branch_exists(
				create_recording_program({ kind: 'exited', code: 2 }).program,
				'origin',
				'main'
			),
			false
		);
		let error: unknown;
		try {
			await git_remote_branch_exists(
				create_recording_program({ kind: 'exited', code: 128 }).program,
				'origin',
				'main'
			);
		} catch (e) {
			error = e;
		}
		assert.instanceOf(error, Error);
		assert.include(error.message, 'code 128');
	});
});

describe('to_git_program', () => {
	test('finds git by its bare name, with the given environment', () => {
		const mock_spawn = create_mock_spawn();
		mock_spawn.available = (name) => name === 'git';
		const git = to_git_program(mock_spawn, { pass_env: GIT_LOCAL_PASS_ENV });
		assert.strictEqual(git.name, 'git');
		assert.deepEqual(mock_spawn.finds, ['git']);
	});

	test('passes the root spawn the options, and a host its one-argument find', () => {
		const find = (name: 'git' | 'git_cli', options?: unknown) => {
			calls.push([name, options]);
			return { name } as SpawnProgram;
		};
		const calls: Array<Array<unknown>> = [];
		to_git_program({ find } as never, { pass_env: ['GIT_*'] });
		to_git_program({ find });
		// the root's spawn finds the program by name, a host's programs by the `git_cli` role
		assert.deepEqual(calls, [
			['git', { pass_env: ['GIT_*'] }],
			['git_cli', undefined]
		]);
		// @ts-expect-error a host's programs take no options, their grant fixes the environment
		to_git_program({ find }, { pass_env: 'all' });
		const no_options = (): SpawnProgram =>
			// @ts-expect-error a root's spawn takes the options, or it would be asked for the role
			to_git_program(create_mock_spawn());
		assert.typeOf(no_options, 'function');
	});

	test('throws a TaskError when git is not on PATH, never looking in node_modules', () => {
		const mock_spawn = create_mock_spawn();
		mock_spawn.available = (name) => name === 'node_modules/.bin/git';
		let error: unknown;
		try {
			to_git_program(mock_spawn, {});
		} catch (e) {
			error = e;
		}
		assert.instanceOf(error, TaskError);
		assert.include(error.message, 'git not found on PATH');
		assert.deepEqual(mock_spawn.finds, ['git']);
	});
});

describe('git_check_upstream', () => {
	/**
	 * A program answering each `out` call with the next of `outputs`, recording the argv.
	 */
	const create_scripted_program = (
		outputs: Array<SpawnOutput>
	): { program: SpawnProgram; calls: Array<ReadonlyArray<string>> } => {
		const calls: Array<ReadonlyArray<string>> = [];
		const { program } = create_recording_program();
		return {
			calls,
			program: {
				...program,
				out: async (args) => {
					calls.push(args);
					const output = outputs.shift();
					if (!output) throw Error(`unscripted git ${args.join(' ')}`);
					return output;
				}
			}
		};
	};
	const failed = (code: number, stderr: string): SpawnOutput => ({
		...to_output({ kind: 'exited', code }),
		stderr
	});

	test('a branch with every commit on its upstream reads as tracking, 0 ahead', async () => {
		const { program, calls } = create_scripted_program([
			to_output(EXITED_OK, 'refs/heads/main\n'),
			to_output(EXITED_OK, 'refs/remotes/origin/main\n'),
			to_output(EXITED_OK, '0\n')
		]);
		const status = await git_check_upstream(program);
		assert.ok(status);
		assert.deepEqual(status, {
			kind: 'tracking',
			branch: 'main',
			upstream: 'origin/main',
			ahead: 0
		});
		assert.isTrue(git_head_is_on_upstream(status));
		assert.deepEqual(calls, [
			['symbolic-ref', '--quiet', 'HEAD'],
			['rev-parse', '--symbolic-full-name', '@{upstream}'],
			['rev-list', '--count', '@{upstream}..HEAD', '--']
		]);
	});

	test('commits the upstream lacks are counted', async () => {
		const { program } = create_scripted_program([
			to_output(EXITED_OK, 'refs/heads/main\n'),
			to_output(EXITED_OK, 'refs/remotes/origin/main\n'),
			to_output(EXITED_OK, '3\n')
		]);
		const status = await git_check_upstream(program);
		assert.ok(status);
		assert.isFalse(git_head_is_on_upstream(status));
		assert.strictEqual(
			git_upstream_status_message(status),
			"branch 'main' has 3 commit(s) not on origin/main"
		);
	});

	test('a detached HEAD reads as its own kind, without asking for an upstream', async () => {
		const { program, calls } = create_scripted_program([failed(1, '')]);
		const status = await git_check_upstream(program);
		assert.deepEqual(status, { kind: 'detached' });
		assert.isFalse(git_head_is_on_upstream(status!));
		assert.strictEqual(calls.length, 1);
	});

	test('a branch with no upstream reads as its own kind, without counting', async () => {
		const { program, calls } = create_scripted_program([
			to_output(EXITED_OK, 'refs/heads/feature\n'),
			failed(128, "fatal: no upstream configured for branch 'feature'\n")
		]);
		const status = await git_check_upstream(program);
		assert.deepEqual(status, { kind: 'no_upstream', branch: 'feature' });
		assert.isFalse(git_head_is_on_upstream(status!));
		assert.strictEqual(git_upstream_status_message(status!), "branch 'feature' has no upstream");
		assert.strictEqual(calls.length, 2);
	});

	test('an upstream with no remote-tracking ref reads as gone, without counting', async () => {
		const { program, calls } = create_scripted_program([
			to_output(EXITED_OK, 'refs/heads/main\n'),
			failed(
				128,
				"fatal: ambiguous argument '@{upstream}': unknown revision or path not in the working tree.\n"
			)
		]);
		const status = await git_check_upstream(program);
		assert.deepEqual(status, { kind: 'gone', branch: 'main' });
		assert.isFalse(git_head_is_on_upstream(status!));
		assert.strictEqual(calls.length, 2);
	});

	test('a local branch as the upstream is not on a remote, without counting', async () => {
		const { program, calls } = create_scripted_program([
			to_output(EXITED_OK, 'refs/heads/feature\n'),
			to_output(EXITED_OK, 'refs/heads/base\n')
		]);
		const status = await git_check_upstream(program);
		assert.deepEqual(status, { kind: 'local_upstream', branch: 'feature', upstream: 'base' });
		assert.isFalse(git_head_is_on_upstream(status!));
		assert.strictEqual(calls.length, 2);
	});

	test('any other upstream failure throws, an unborn branch named as one', async () => {
		const cases: Array<[string, string]> = [
			["fatal: no such branch: 'main'\n", 'unborn'],
			[
				"fatal: upstream branch 'refs/heads/main' not stored as a remote-tracking branch\n",
				'not stored as a remote-tracking branch'
			]
		];
		for (const [stderr, expected] of cases) {
			const { program } = create_scripted_program([
				to_output(EXITED_OK, 'refs/heads/main\n'),
				failed(128, stderr)
			]);
			let error: unknown;
			try {
				await git_check_upstream(program);
			} catch (e) {
				error = e;
			}
			assert.instanceOf(error, TaskError);
			assert.include(error.message, expected);
		}
	});

	test('a directory that is no repo reads as null', async () => {
		const { program } = create_scripted_program([
			failed(128, 'fatal: not a git repository (or any of the parent directories): .git\n')
		]);
		assert.isNull(await git_check_upstream(program));
	});

	test('a repo git refuses throws rather than reading as detached', async () => {
		const { program } = create_scripted_program([
			failed(128, "fatal: detected dubious ownership in repository at '/repo'\n")
		]);
		let error: unknown;
		try {
			await git_check_upstream(program);
		} catch (e) {
			error = e;
		}
		assert.instanceOf(error, TaskError);
		assert.include(error.message, 'dubious ownership');
	});

	test('a count that fails or is not a number throws', async () => {
		for (const count of [failed(128, 'fatal: bad revision\n'), to_output(EXITED_OK, 'x\n')]) {
			const { program } = create_scripted_program([
				to_output(EXITED_OK, 'refs/heads/main\n'),
				to_output(EXITED_OK, 'refs/remotes/origin/main\n'),
				count
			]);
			let error: unknown;
			try {
				await git_check_upstream(program);
			} catch (e) {
				error = e;
			}
			assert.instanceOf(error, TaskError);
			assert.include(error.message, "git rev-list --count failed for branch 'main'");
		}
	});

	test('a branch name read from git prints its controls escaped, as git accepts them', async () => {
		const name = 'a\u202eb';
		const printed = 'a\\u{202e}b';
		const throws = async (
			outputs: Parameters<typeof create_scripted_program>[0]
		): Promise<string> => {
			const { program } = create_scripted_program(outputs);
			try {
				await git_check_upstream(program);
			} catch (error) {
				assert.instanceOf(error, TaskError);
				return error.message;
			}
			return assert.fail('expected a TaskError');
		};
		const head = to_output(EXITED_OK, `refs/heads/${name}\n`);
		assert.include(
			await throws([head, failed(128, `fatal: no such branch: '${name}'\n`)]),
			`the git branch '${printed}' is unborn`
		);
		assert.include(
			await throws([head, failed(128, 'fatal: something else\n')]),
			`git rev-parse @{upstream} failed for branch '${printed}'`
		);
		// git's own words too, each line kept
		const stderr = `warning: ${name}\nfatal: ${name}\n`;
		const printed_stderr = `failed with code 128: warning: ${printed}\nfatal: ${printed}`;
		assert.include(await throws([failed(128, stderr)]), `git symbolic-ref ${printed_stderr}`);
		for (const outputs of [
			[head, failed(128, stderr)],
			[head, to_output(EXITED_OK, 'refs/remotes/origin/x\n'), failed(128, stderr)]
		]) {
			assert.include(await throws(outputs), printed_stderr.slice('failed '.length));
		}
		assert.include(
			await throws([
				head,
				to_output(EXITED_OK, 'refs/remotes/origin/x\n'),
				to_output(EXITED_OK, 'x\n')
			]),
			`git rev-list --count failed for branch '${printed}'`
		);
		const cases: Array<[GitUpstreamStatus, string]> = [
			[{ kind: 'no_upstream', branch: name }, `branch '${printed}' has no upstream`],
			[
				{ kind: 'gone', branch: name },
				`branch '${printed}' has an upstream with no remote-tracking ref`
			],
			[
				{ kind: 'local_upstream', branch: name, upstream: name },
				`branch '${printed}' has the local branch '${printed}' as its upstream`
			],
			[
				{ kind: 'tracking', branch: name, upstream: `origin/${name}`, ahead: 0 },
				`branch '${printed}' is on origin/${printed}`
			],
			[
				{ kind: 'tracking', branch: name, upstream: `origin/${name}`, ahead: 2 },
				`branch '${printed}' has 2 commit(s) not on origin/${printed}`
			]
		];
		for (const [status, message] of cases) {
			assert.include(git_upstream_status_message(status), message);
		}
	});

	test('each kind has a message', () => {
		const cases: Array<[GitUpstreamStatus, string]> = [
			[{ kind: 'detached' }, 'HEAD is detached, on no branch'],
			[{ kind: 'no_upstream', branch: 'main' }, "branch 'main' has no upstream"],
			[
				{ kind: 'gone', branch: 'main' },
				"branch 'main' has an upstream with no remote-tracking ref, gone from the remote, never fetched, or misconfigured"
			],
			[
				{ kind: 'local_upstream', branch: 'main', upstream: 'base' },
				"branch 'main' has the local branch 'base' as its upstream, not a remote's"
			],
			[
				{ kind: 'tracking', branch: 'main', upstream: 'origin/main', ahead: 0 },
				"branch 'main' is on origin/main"
			]
		];
		for (const [status, message] of cases) {
			assert.strictEqual(git_upstream_status_message(status), message);
		}
	});
});
