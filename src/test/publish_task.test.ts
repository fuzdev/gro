import { describe, test, assert, vi, beforeEach } from 'vitest';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { task as publish_task, type Args } from '#lib/publish.task.ts';
import type { TaskContext } from '#lib/task.ts';
import { TaskError } from '#lib/task_error.ts';
import { stderr } from '#lib/stderr.ts';

import { create_mock_task_context } from './test_helpers.ts';
import { get_mock_spawn } from './spawn_mocks.ts';
import { answer_git_call, git_ops, install_mock_git } from './git_mocks.ts';

vi.mock('#lib/package_json.ts', async (import_original) => {
	const actual = await import_original<typeof import('#lib/package_json.ts')>();
	return {
		...actual,
		package_json_load: vi.fn()
	};
});

vi.mock('#lib/spawn.ts', async () =>
	(await import('./git_mocks.ts')).create_mock_git_spawn_module()
);

vi.mock('#lib/sveltekit_helpers.ts', async (import_original) => ({
	...(await import_original<typeof import('#lib/sveltekit_helpers.ts')>()),
	has_sveltekit_library: vi.fn(),
	sveltekit_sync: vi.fn()
}));

vi.mock('#lib/npm_install_helpers.ts', async (import_original) => ({
	...(await import_original<typeof import('#lib/npm_install_helpers.ts')>()),
	install_with_cache_healing_or_throw: vi.fn()
}));

vi.mock('#lib/changeset_helpers.ts', async (import_original) => ({
	...(await import_original<typeof import('#lib/changeset_helpers.ts')>()),
	changeset_has_pending: vi.fn()
}));

vi.mock('#lib/env_files.ts', () => ({ load_from_env: vi.fn() }));

vi.mock('#lib/changelog.ts', () => ({
	update_changelog: vi.fn()
}));

const create_mock_publish_task_context = (args: Partial<Args> = {}): TaskContext<Args> =>
	create_mock_task_context(
		args,
		{},
		{
			branch: 'main',
			origin: 'origin',
			changelog: 'CHANGELOG.md',
			preserve_changelog: true,
			optional: false,
			dry: false,
			force_build: false,
			check: false,
			'no-check': true,
			build: false,
			'no-build': true,
			pull: false,
			'no-pull': true,
			sync: true,
			'no-sync': false,
			install: true,
			'no-install': false
		}
	);

const VERSION_BEFORE = '1.0.0';
const VERSION_AFTER = '1.1.0';

const to_package_json = (version: string) => ({
	name: '@fuzdev/test_pkg',
	version,
	repository: 'https://github.com/fuzdev/test_pkg'
});

describe('publish_task version bump', () => {
	beforeEach(async () => {
		vi.clearAllMocks();

		const { package_json_load } = vi.mocked(await import('#lib/package_json.ts'));
		// a resume loads once, so a queued answer mustn't outlive its test
		package_json_load.mockReset();
		package_json_load
			.mockResolvedValueOnce(to_package_json(VERSION_BEFORE))
			.mockResolvedValueOnce(to_package_json(VERSION_AFTER));

		const mock_spawn = await get_mock_spawn();
		mock_spawn.reset();
		install_mock_git(mock_spawn);
		mock_spawn.available = (name) => name === 'changeset' || name === 'git'; // on `PATH`, not installed locally

		const { has_sveltekit_library } = vi.mocked(await import('#lib/sveltekit_helpers.ts'));
		has_sveltekit_library.mockResolvedValue({ ok: true });

		// a queued answer mustn't outlive its test
		git_ops.git_checkout.mockReset();
		git_ops.git_pull.mockReset();
		git_ops.git_check_clean_workspace.mockReset();
		git_ops.git_command.mockResolvedValue({ kind: 'exited', code: 0 });
		git_ops.git_head_subject.mockResolvedValue('feat: something');
		git_ops.git_tag_exists.mockResolvedValue(false);
		git_ops.git_remote_tag_exists.mockResolvedValue(false);

		const { changeset_has_pending } = vi.mocked(await import('#lib/changeset_helpers.ts'));
		changeset_has_pending.mockResolvedValue(true);
	});

	test('re-syncs SvelteKit after the post-bump install and before gen', async () => {
		const ctx = create_mock_publish_task_context();

		await publish_task.run(ctx);

		assert.deepEqual(vi.mocked(ctx.log.error).mock.calls, []);
		const { install_with_cache_healing_or_throw } = vi.mocked(
			await import('#lib/npm_install_helpers.ts')
		);
		const { sveltekit_sync } = vi.mocked(await import('#lib/sveltekit_helpers.ts'));
		const invoke_task = vi.mocked(ctx.invoke_task);

		assert.strictEqual(install_with_cache_healing_or_throw.mock.calls.length, 1);
		assert.deepEqual(install_with_cache_healing_or_throw.mock.calls[0]![1], {
			log: ctx.log,
			stderr,
			context: 'after version bump'
		});
		assert.strictEqual(sveltekit_sync.mock.calls.length, 1);
		assert.strictEqual(sveltekit_sync.mock.calls[0]!.length, 1);
		// the root's spawn, finding the project's SvelteKit CLI with the whole environment, never on `PATH`
		const mock_spawn = await get_mock_spawn();
		const finds = mock_spawn.finds.length;
		const find = mock_spawn.find.bind(mock_spawn);
		const find_options: Array<unknown> = [];
		mock_spawn.find = (name, options) => {
			find_options.push(options);
			return find(name, options);
		};
		sveltekit_sync.mock.calls[0]![0].find('svelte-kit');
		mock_spawn.find = find;
		assert.deepEqual(mock_spawn.finds.slice(finds), ['node_modules/.bin/svelte-kit']);
		assert.deepEqual(find_options, [{ pass_env: 'all' }]);

		const gen_call_index = invoke_task.mock.calls.findIndex(([name]) => name === 'gen');
		assert.ok(gen_call_index !== -1, 'expected gen to run after the version bump');

		const install_order = install_with_cache_healing_or_throw.mock.invocationCallOrder[0]!;
		const sync_order = sveltekit_sync.mock.invocationCallOrder[0]!;
		const gen_order = invoke_task.mock.invocationCallOrder[gen_call_index]!;
		assert.ok(install_order < sync_order, 'SvelteKit must re-sync after the install');
		assert.ok(sync_order < gen_order, 'SvelteKit must re-sync before gen');
	});

	test('skips the post-bump install and re-sync with --no-install', async () => {
		const ctx = create_mock_publish_task_context({ install: false, 'no-install': true });

		await publish_task.run(ctx);

		const { install_with_cache_healing_or_throw } = vi.mocked(
			await import('#lib/npm_install_helpers.ts')
		);
		const { sveltekit_sync } = vi.mocked(await import('#lib/sveltekit_helpers.ts'));
		const invoke_task = vi.mocked(ctx.invoke_task);

		assert.strictEqual(install_with_cache_healing_or_throw.mock.calls.length, 0);
		assert.strictEqual(sveltekit_sync.mock.calls.length, 0);
		assert.ok(invoke_task.mock.calls.some(([name]) => name === 'gen'));
	});

	test('with --no-sync and an install, warns that it ignores the sync option, and syncs to install', async () => {
		const ctx = create_mock_publish_task_context({ sync: false, 'no-sync': true });

		await publish_task.run(ctx);

		assert.deepEqual(vi.mocked(ctx.log.warn).mock.calls, [
			['sync is false but install is true, so ignoring the sync option']
		]);
		assert.deepEqual(
			vi.mocked(ctx.invoke_task).mock.calls.find(([name]) => name === 'sync'),
			['sync', { install: true, gen: false }]
		);
	});

	test('fails loud when the final git push is rejected', async () => {
		const spawn = git_ops.git_command;
		spawn.mockImplementation(async (_command, args) =>
			args?.[0] === 'push' ? { kind: 'exited', code: 1 } : { kind: 'exited', code: 0 }
		);
		const ctx = create_mock_publish_task_context();

		let error;
		try {
			await publish_task.run(ctx);
		} catch (e) {
			error = e;
		}

		assert(error instanceof TaskError, 'expected a rejected push to throw a TaskError');
		assert.include(error.message, `tag v${VERSION_AFTER} are local only`);
		assert.include(error.message, 'already published to the registry');
		assert.include(error.message, '`git push --follow-tags origin main`');
		assert.deepEqual(spawn.mock.calls.at(-1)!.slice(0, 2), [
			'git',
			['push', '--follow-tags', '--end-of-options', 'origin', 'main']
		]);
	});

	test('the recovery message quotes an origin and a branch a shell would split, controls escaped', async () => {
		const spawn = git_ops.git_command;
		spawn.mockImplementation(async (_command, args) =>
			args?.[0] === 'push' ? { kind: 'exited', code: 1 } : { kind: 'exited', code: 0 }
		);
		const ctx = create_mock_publish_task_context({
			origin: 'my remote\u001b',
			branch: 'rel;ease'
		});

		let error;
		try {
			await publish_task.run(ctx);
		} catch (e) {
			error = e;
		}

		assert(error instanceof TaskError, 'expected a rejected push to throw a TaskError');
		assert.include(error.message, "`git push --follow-tags 'my remote\\u{1b}' 'rel;ease'`");
	});

	test('the release push and its recovery message honor --origin and --branch', async () => {
		const spawn = git_ops.git_command;
		spawn.mockImplementation(async (_command, args) =>
			args?.[0] === 'push' ? { kind: 'exited', code: 1 } : { kind: 'exited', code: 0 }
		);
		const ctx = create_mock_publish_task_context({ origin: 'upstream', branch: 'release' });

		let error;
		try {
			await publish_task.run(ctx);
		} catch (e) {
			error = e;
		}

		assert(error instanceof TaskError, 'expected a rejected push to throw a TaskError');
		assert.include(error.message, '`git push --follow-tags upstream release`');
		assert.deepEqual(spawn.mock.calls.at(-1)!.slice(0, 2), [
			'git',
			['push', '--follow-tags', '--end-of-options', 'upstream', 'release']
		]);
	});

	test('forwards force_build to the build', async () => {
		const ctx = create_mock_publish_task_context({
			build: true,
			'no-build': false,
			force_build: true
		});

		await publish_task.run(ctx);

		assert.deepEqual(
			vi.mocked(ctx.invoke_task).mock.calls.find(([name]) => name === 'build'),
			['build', { sync: false, install: false, gen: false, force_build: true }]
		);
	});

	test('fails loud when the release commit fails, without pushing', async () => {
		const spawn = git_ops.git_command;
		spawn.mockImplementation(async (_command, args) =>
			args?.[0] === 'commit' ? { kind: 'exited', code: 1 } : { kind: 'exited', code: 0 }
		);
		const ctx = create_mock_publish_task_context();

		let error;
		try {
			await publish_task.run(ctx);
		} catch (e) {
			error = e;
		}

		assert(error instanceof TaskError, 'expected a failed commit to throw a TaskError');
		assert.include(error.message, 'the release commit failed');
		assert.include(error.message, `v${VERSION_AFTER} is not published`);
		assert.ok(!spawn.mock.calls.some(([, args]) => args?.[0] === 'push'), 'expected no push');
		assert.ok(
			!(await get_mock_spawn()).calls.some(
				({ name, args }) => name === 'changeset' && args[0] === 'publish'
			),
			'expected no publish'
		);
	});

	const to_steps = (calls: ReadonlyArray<{ name: string; args: ReadonlyArray<string> }>) =>
		calls.map(({ name, args }) => `${name} ${args[0]}`);

	test('commits the release before building, and tags and pushes after', async () => {
		const mock_spawn = await get_mock_spawn();
		const ctx = create_mock_publish_task_context({ build: true, 'no-build': false });
		let steps_before_gen: Array<string> = [];
		let steps_before_build: Array<string> = [];
		vi.mocked(ctx.invoke_task).mockImplementation(async (name) => {
			if (name === 'gen') steps_before_gen = to_steps(mock_spawn.calls);
			if (name === 'build') steps_before_build = to_steps(mock_spawn.calls);
		});
		let steps_before_install: Array<string> = [];
		const { install_with_cache_healing_or_throw } = vi.mocked(
			await import('#lib/npm_install_helpers.ts')
		);
		install_with_cache_healing_or_throw.mockImplementationOnce(async () => {
			steps_before_install = to_steps(mock_spawn.calls);
		});

		await publish_task.run(ctx);

		assert.deepEqual(
			to_steps(mock_spawn.calls).filter((step) =>
				['changeset version', 'git commit', 'changeset publish', 'git push'].includes(step)
			),
			['changeset version', 'git commit', 'changeset publish', 'git push']
		);
		assert.include(steps_before_build, 'git commit');
		assert.notInclude(steps_before_build, 'changeset publish');
		// what the commit has to contain is written before it
		assert.include(steps_before_gen, 'changeset version');
		assert.notInclude(steps_before_gen, 'git commit');
		assert.include(steps_before_install, 'changeset version');
		assert.notInclude(steps_before_install, 'git commit');
	});

	test('stages a changelog the bump created, before the release commit', async () => {
		const mock_spawn = await get_mock_spawn();
		const dir = mkdtempSync(join(tmpdir(), 'gro-publish-changelog-'));
		try {
			const changelog = join(dir, 'CHANGELOG.md');
			mock_spawn.result = ({ name, args }) => {
				if (name === 'changeset' && args[0] === 'version') writeFileSync(changelog, '# changes\n');
				return { kind: 'exited', code: 0 };
			};

			await publish_task.run(create_mock_publish_task_context({ changelog }));

			const steps = mock_spawn.calls.filter(({ name }) => name === 'git').map(({ args }) => args);
			const add_index = steps.findIndex((args) => args[0] === 'add');
			assert.deepEqual([...steps[add_index]!], ['add', '--', changelog]);
			assert.ok(
				add_index < steps.findIndex((args) => args[0] === 'commit'),
				'expected the changelog staged before the commit'
			);
		} finally {
			rmSync(dir, { recursive: true });
		}
	});

	test('stages an untracked changelog that an earlier bump left, before the release commit', async () => {
		const mock_spawn = await get_mock_spawn();
		const dir = mkdtempSync(join(tmpdir(), 'gro-publish-changelog-'));
		try {
			const changelog = join(dir, 'CHANGELOG.md');
			writeFileSync(changelog, '# left by a bump whose gen failed\n');

			await publish_task.run(create_mock_publish_task_context({ changelog }));

			const steps = mock_spawn.calls.map(({ name, args }) => `${name} ${args.join(' ')}`);
			const add_index = steps.indexOf(`git add -- ${changelog}`);
			assert.ok(add_index !== -1, 'expected the changelog staged');
			assert.ok(add_index < steps.findIndex((step) => step.startsWith('git commit')));
		} finally {
			rmSync(dir, { recursive: true });
		}
	});

	test('adds no changelog where the bump wrote none', async () => {
		const mock_spawn = await get_mock_spawn();
		const dir = mkdtempSync(join(tmpdir(), 'gro-publish-changelog-'));
		try {
			await publish_task.run(
				create_mock_publish_task_context({ changelog: join(dir, 'CHANGELOG.md') })
			);

			assert.notInclude(to_steps(mock_spawn.calls), 'git add');
		} finally {
			rmSync(dir, { recursive: true });
		}
	});

	test('--no-build still commits before publishing', async () => {
		const mock_spawn = await get_mock_spawn();
		const ctx = create_mock_publish_task_context();

		await publish_task.run(ctx);

		assert.ok(!vi.mocked(ctx.invoke_task).mock.calls.some(([name]) => name === 'build'));
		const steps = to_steps(mock_spawn.calls);
		assert.ok(steps.indexOf('git commit') < steps.indexOf('changeset publish'));
	});

	test('--dry leaves gen to the build, having skipped the bump', async () => {
		const ctx = create_mock_publish_task_context({ dry: true, build: true, 'no-build': false });

		await publish_task.run(ctx);

		const calls = vi.mocked(ctx.invoke_task).mock.calls;
		assert.ok(!calls.some(([name]) => name === 'gen'));
		assert.strictEqual(
			(calls.find(([name]) => name === 'build')![1] as { gen: boolean }).gen,
			true
		);
	});

	test('a failed --dry build names no release commit to undo', async () => {
		const ctx = create_mock_publish_task_context({ dry: true, build: true, 'no-build': false });
		const build_error = new TaskError('build failed');
		vi.mocked(ctx.invoke_task).mockImplementation(async (name) => {
			if (name === 'build') throw build_error;
		});
		const log_error = vi.spyOn(ctx.log, 'error');

		const error = await Promise.resolve(publish_task.run(ctx)).catch((e: unknown) => e);

		assert.strictEqual(error, build_error);
		assert.strictEqual(log_error.mock.calls.length, 0);
	});

	test('no version change without --optional throws before any commit', async () => {
		const { package_json_load } = vi.mocked(await import('#lib/package_json.ts'));
		package_json_load.mockReset();
		package_json_load.mockResolvedValue(to_package_json(VERSION_BEFORE));
		const mock_spawn = await get_mock_spawn();

		const error = await Promise.resolve(publish_task.run(create_mock_publish_task_context())).catch(
			(e: unknown) => e
		);

		assert(error instanceof TaskError, 'expected no version change to throw a TaskError');
		assert.include(error.message, 'are there any changes?');
		assert.notInclude(to_steps(mock_spawn.calls), 'git commit');
	});

	test('--optional with no version change still builds', async () => {
		const { package_json_load } = vi.mocked(await import('#lib/package_json.ts'));
		package_json_load.mockReset();
		package_json_load.mockResolvedValue(to_package_json(VERSION_BEFORE));
		const ctx = create_mock_publish_task_context({
			optional: true,
			build: true,
			'no-build': false
		});

		await publish_task.run(ctx);

		assert.ok(vi.mocked(ctx.invoke_task).mock.calls.some(([name]) => name === 'build'));
	});

	test('a failed build publishes nothing and says how to undo the release commit', async () => {
		const mock_spawn = await get_mock_spawn();
		const ctx = create_mock_publish_task_context({ build: true, 'no-build': false });
		const build_error = new TaskError('build failed');
		vi.mocked(ctx.invoke_task).mockImplementation(async (name) => {
			if (name === 'build') throw build_error;
		});
		const log_error = vi.spyOn(ctx.log, 'error');

		let error;
		try {
			await publish_task.run(ctx);
		} catch (e) {
			error = e;
		}

		assert.strictEqual(error, build_error);
		assert.include(String(log_error.mock.calls[0]![0]), '`git reset --hard HEAD~1`');
		assert.notInclude(to_steps(mock_spawn.calls), 'changeset publish');
	});

	test('a failed `changeset publish` keeps the commit local and names both ways out', async () => {
		const mock_spawn = await get_mock_spawn();
		mock_spawn.result = ({ name, args }) => ({
			kind: 'exited',
			code: name === 'changeset' && args[0] === 'publish' ? 1 : 0
		});
		const ctx = create_mock_publish_task_context();

		let error;
		try {
			await publish_task.run(ctx);
		} catch (e) {
			error = e;
		}

		assert(error instanceof TaskError, 'expected a failed publish to throw a TaskError');
		assert.include(error.message, 'run `gro publish` to resume');
		assert.include(error.message, '`git reset --hard HEAD~1`');
		assert.include(to_steps(mock_spawn.calls), 'git commit');
		assert.notInclude(to_steps(mock_spawn.calls), 'git push');
	});

	describe('a failure between the bump and the release commit', () => {
		const STOPPED =
			'publishing stopped before the release commit, so nothing is committed or published' +
			' - fix it and publish again, after undoing the ';
		const RESET = STOPPED + 'uncommitted changes with `git reset --hard`';
		const RESET_AND_DELETE = RESET + ' and then deleting the untracked files `git status` lists';
		const BY_HAND =
			STOPPED +
			'version bump by hand, since `git reset --hard` would also discard' +
			' the uncommitted changes you already had';

		const BUMPED = ' M package.json\0 D .changeset/a.md\0';
		const BUMPED_WITH_UNTRACKED = BUMPED + '?? CHANGELOG.md\0';

		/**
		 * Publishes with `git status` answering `before` until the bump and `after` from then on.
		 */
		const run_failing = async (
			ctx: TaskContext<Args>,
			{ before = null, after = BUMPED }: { before?: string | null; after?: string | null } = {}
		): Promise<{ error: unknown; logged: Array<unknown> }> => {
			const mock_spawn = await get_mock_spawn();
			git_ops.git_check_clean_workspace.mockImplementation(async () =>
				to_steps(mock_spawn.calls).includes('changeset version') ? after : before
			);
			const log_error = vi.spyOn(ctx.log, 'error');
			const error = await Promise.resolve(publish_task.run(ctx)).catch((e: unknown) => e);
			assert.notInclude(to_steps(mock_spawn.calls), 'changeset publish');
			return { error, logged: log_error.mock.calls.map(([message]) => message) };
		};

		const create_gen_failure = (args?: Partial<Args>) => {
			const ctx = create_mock_publish_task_context(args);
			const gen_error = new TaskError('gen failed');
			vi.mocked(ctx.invoke_task).mockImplementation(async (name) => {
				if (name === 'gen') throw gen_error;
			});
			return { ctx, gen_error };
		};

		test('a rejected GitHub request says how to undo the bump', async () => {
			const { update_changelog } = vi.mocked(await import('#lib/changelog.ts'));
			const { update_changelog: actual_update_changelog } =
				await vi.importActual<typeof import('#lib/changelog.ts')>('#lib/changelog.ts');
			const fetch_error = new TypeError('fetch failed');
			const dir = mkdtempSync(join(tmpdir(), 'gro-publish-changelog-'));
			try {
				const changelog = join(dir, 'CHANGELOG.md');
				writeFileSync(changelog, '- abcdef0: fix: a\n');
				update_changelog.mockImplementationOnce((owner, repo, _fetch, ...rest) =>
					actual_update_changelog(
						owner,
						repo,
						async () => {
							throw fetch_error;
						},
						...rest
					)
				);

				const { error, logged } = await run_failing(
					create_mock_publish_task_context({ preserve_changelog: false, changelog })
				);

				assert.strictEqual(error, fetch_error);
				assert.deepEqual(logged, [RESET]);
			} finally {
				rmSync(dir, { recursive: true });
			}
		});

		test('a failed install says how to undo the bump', async () => {
			const { install_with_cache_healing_or_throw } = vi.mocked(
				await import('#lib/npm_install_helpers.ts')
			);
			const install_error = new TaskError('install failed');
			install_with_cache_healing_or_throw.mockRejectedValueOnce(install_error);

			const { error, logged } = await run_failing(create_mock_publish_task_context());

			assert.strictEqual(error, install_error);
			assert.deepEqual(logged, [RESET]);
		});

		test('a failed gen says how to undo the bump', async () => {
			const { ctx, gen_error } = create_gen_failure();

			const { error, logged } = await run_failing(ctx);

			assert.strictEqual(error, gen_error);
			assert.deepEqual(logged, [RESET]);
		});

		test('names the untracked files a reset leaves, like a changelog the bump created', async () => {
			const { ctx, gen_error } = create_gen_failure();

			const { error, logged } = await run_failing(ctx, { after: BUMPED_WITH_UNTRACKED });

			assert.strictEqual(error, gen_error);
			assert.deepEqual(logged, [RESET_AND_DELETE]);
		});

		test.each([
			['modified', ' M src/mine.ts\0'],
			['untracked', '?? .changeset/mine.md\0']
		])('recommends no reset over %s files from before the bump', async (_label, before) => {
			const { ctx, gen_error } = create_gen_failure();

			const { error, logged } = await run_failing(ctx, {
				before,
				after: before + BUMPED_WITH_UNTRACKED
			});

			assert.strictEqual(error, gen_error);
			assert.deepEqual(logged, [BY_HAND]);
		});

		test.each([
			['a clean workspace', null, RESET],
			['uncommitted changes', ' M src/mine.ts\0', BY_HAND]
		])('a failed release commit says the same, from %s', async (_label, before, expected) => {
			git_ops.git_command.mockImplementation(async (_command, args) => ({
				kind: 'exited',
				code: args?.[0] === 'commit' ? 1 : 0
			}));

			const { error, logged } = await run_failing(create_mock_publish_task_context(), { before });

			assert(error instanceof TaskError, 'expected a failed commit to throw a TaskError');
			assert.strictEqual(
				error.message,
				`the release commit failed, and v${VERSION_AFTER} is not published`
			);
			assert.deepEqual(logged, [expected]);
		});

		test('a `git status` that fails keeps the original error and the reset', async () => {
			const { ctx, gen_error } = create_gen_failure();
			const mock_spawn = await get_mock_spawn();
			git_ops.git_check_clean_workspace.mockImplementation(async () => {
				if (to_steps(mock_spawn.calls).includes('changeset version')) throw Error('status failed');
				return null;
			});
			const log_error = vi.spyOn(ctx.log, 'error');

			const error = await Promise.resolve(publish_task.run(ctx)).catch((e: unknown) => e);

			assert.strictEqual(error, gen_error);
			assert.deepEqual(log_error.mock.calls, [[RESET]]);
		});

		test('says nothing where the bump changed nothing', async () => {
			const { package_json_load } = vi.mocked(await import('#lib/package_json.ts'));
			package_json_load.mockReset();
			package_json_load.mockResolvedValue(to_package_json(VERSION_BEFORE));

			const { error, logged } = await run_failing(create_mock_publish_task_context(), {
				after: null
			});

			assert(error instanceof TaskError, 'expected no version change to throw a TaskError');
			assert.include(error.message, 'are there any changes?');
			assert.deepEqual(logged, []);
		});
	});

	describe('the changelog token', () => {
		const run_with_changelog = async (env_token: string | undefined) => {
			const { load_from_env } = vi.mocked(await import('#lib/env_files.ts'));
			const { update_changelog } = vi.mocked(await import('#lib/changelog.ts'));
			load_from_env.mockReset();
			load_from_env.mockResolvedValue(env_token);
			const ctx = create_mock_publish_task_context({ preserve_changelog: false });
			await publish_task.run(ctx);
			return { ctx, load_from_env, token: update_changelog.mock.calls.at(-1)![5] };
		};

		test("reads the key from the env, `.env`, then the parent's `.env`", async () => {
			const { ctx, load_from_env, token } = await run_with_changelog('the_token');
			assert.strictEqual(token, 'the_token');
			assert.deepEqual(load_from_env.mock.calls[0]!.slice(2), [
				'SECRET_GITHUB_API_TOKEN',
				['.env', '../.env']
			]);
			assert.strictEqual(vi.mocked(ctx.log.warn).mock.calls.length, 0);
		});

		test('warns and goes on with no token', async () => {
			const { ctx, token } = await run_with_changelog(undefined);
			assert.isUndefined(token);
			const warning = String(vi.mocked(ctx.log.warn).mock.calls[0]![0]);
			assert.include(warning, '`../.env`');
		});
	});

	const stub_no_changesets = async () => {
		const { changeset_has_pending } = vi.mocked(await import('#lib/changeset_helpers.ts'));
		changeset_has_pending.mockResolvedValue(false);
	};

	describe('reads the project as the checkout and pull leave it', () => {
		test('a bump that changes nothing the pull brought is refused, before any commit', async () => {
			const { package_json_load } = vi.mocked(await import('#lib/package_json.ts'));
			package_json_load.mockReset();
			package_json_load.mockResolvedValue(to_package_json(VERSION_BEFORE));
			git_ops.git_pull.mockImplementationOnce(async () => {
				package_json_load.mockResolvedValue(to_package_json(VERSION_AFTER));
			});
			const mock_spawn = await get_mock_spawn();

			const error = await Promise.resolve(
				publish_task.run(create_mock_publish_task_context({ pull: true, 'no-pull': false }))
			).catch((e: unknown) => e);

			assert(error instanceof TaskError, 'expected no version change to throw a TaskError');
			assert.include(error.message, 'are there any changes?');
			assert.notInclude(to_steps(mock_spawn.calls), 'git commit');
		});

		test('resumes an untagged release commit the checkout brings', async () => {
			const { package_json_load } = vi.mocked(await import('#lib/package_json.ts'));
			package_json_load.mockReset();
			package_json_load.mockResolvedValue(to_package_json(VERSION_BEFORE));
			git_ops.git_checkout.mockImplementationOnce(async () => {
				package_json_load.mockResolvedValue(to_package_json(VERSION_AFTER));
				return null;
			});
			git_ops.git_head_subject.mockResolvedValue(`publish v${VERSION_AFTER}`);
			await stub_no_changesets();
			const mock_spawn = await get_mock_spawn();

			await publish_task.run(create_mock_publish_task_context());

			const steps = to_steps(mock_spawn.calls);
			assert.notInclude(steps, 'changeset version');
			assert.include(steps, 'changeset publish');
		});

		const LOCAL_CHANGESET = 'node_modules/.bin/changeset';

		test.each([
			['adds', true, LOCAL_CHANGESET],
			['removes', false, 'changeset']
		])(
			"runs the project's Changesets, or else the one on `PATH`, where the install %s one",
			async (_label, installed, expected) => {
				const mock_spawn = await get_mock_spawn();
				let has_local = !installed;
				mock_spawn.available = (name) =>
					name === LOCAL_CHANGESET ? has_local : name === 'changeset' || name === 'git';
				const ctx = create_mock_publish_task_context();
				vi.mocked(ctx.invoke_task).mockImplementation(async (name) => {
					if (name === 'sync') has_local = installed;
				});

				await publish_task.run(ctx);

				assert.deepEqual(
					to_steps(mock_spawn.calls).filter((step) => step.includes('changeset')),
					[`${expected} version`, `${expected} publish`]
				);
			}
		);

		test('accepts Changesets that only the install brings', async () => {
			const mock_spawn = await get_mock_spawn();
			let has_local = false;
			mock_spawn.available = (name) => name === 'git' || (name === LOCAL_CHANGESET && has_local);
			const ctx = create_mock_publish_task_context();
			vi.mocked(ctx.invoke_task).mockImplementation(async (name) => {
				if (name === 'sync') has_local = true;
			});

			await publish_task.run(ctx);

			assert.include(to_steps(mock_spawn.calls), `${LOCAL_CHANGESET} publish`);
		});

		test('refuses with no Changesets, before the check and the bump', async () => {
			(await get_mock_spawn()).available = (name) => name === 'git';
			const ctx = create_mock_publish_task_context({ check: true, 'no-check': false });

			const error = await Promise.resolve(publish_task.run(ctx)).catch((e: unknown) => e);

			assert(error instanceof TaskError, 'expected no changeset command to throw a TaskError');
			assert.include(error.message, 'changeset command not found');
			assert.deepEqual(
				vi.mocked(ctx.invoke_task).mock.calls.map(([name]) => name),
				['sync']
			);
		});

		test('checks for a library in the branch it checks out', async () => {
			const { has_sveltekit_library } = vi.mocked(await import('#lib/sveltekit_helpers.ts'));
			has_sveltekit_library.mockResolvedValue({ ok: false, message: 'not a library' });
			git_ops.git_checkout.mockImplementationOnce(async () => {
				has_sveltekit_library.mockResolvedValue({ ok: true });
				return null;
			});
			const mock_spawn = await get_mock_spawn();

			await publish_task.run(create_mock_publish_task_context());

			assert.include(to_steps(mock_spawn.calls), 'changeset publish');
		});

		test('stages a changelog the bump created where the branch had none', async () => {
			const mock_spawn = await get_mock_spawn();
			const dir = mkdtempSync(join(tmpdir(), 'gro-publish-changelog-'));
			try {
				const changelog = join(dir, 'CHANGELOG.md');
				writeFileSync(changelog, '# of the branch before the checkout\n');
				git_ops.git_checkout.mockImplementationOnce(async () => {
					rmSync(changelog);
					return null;
				});
				const { result } = mock_spawn;
				assert(typeof result === 'function');
				mock_spawn.result = (call) => {
					if (call.name === 'changeset' && call.args[0] === 'version') {
						writeFileSync(changelog, '# changes\n');
					}
					return result(call);
				};

				await publish_task.run(create_mock_publish_task_context({ changelog }));

				assert.include(
					mock_spawn.calls.map(({ name, args }) => `${name} ${args.join(' ')}`),
					`git add -- ${changelog}`
				);
			} finally {
				rmSync(dir, { recursive: true });
			}
		});
	});

	test('resumes an untagged release commit, skipping the bump and the commit', async () => {
		git_ops.git_head_subject.mockResolvedValue(`publish v${VERSION_BEFORE}`);
		await stub_no_changesets();
		const mock_spawn = await get_mock_spawn();
		const ctx = create_mock_publish_task_context({ build: true, 'no-build': false });

		await publish_task.run(ctx);

		const steps = to_steps(mock_spawn.calls);
		assert.notInclude(steps, 'changeset version');
		assert.notInclude(steps, 'git commit');
		assert.deepEqual(
			steps.filter((step) => ['changeset publish', 'git push'].includes(step)),
			['changeset publish', 'git push']
		);
		assert.deepEqual(
			vi.mocked(ctx.invoke_task).mock.calls.find(([name]) => name === 'build'),
			['build', { sync: false, install: false, gen: false, force_build: false }]
		);
	});

	test('--optional resumes rather than treating the release as nothing to do', async () => {
		git_ops.git_head_subject.mockResolvedValue(`publish v${VERSION_BEFORE}`);
		await stub_no_changesets();
		const mock_spawn = await get_mock_spawn();

		await publish_task.run(create_mock_publish_task_context({ optional: true }));

		assert.include(to_steps(mock_spawn.calls), 'changeset publish');
	});

	test('a resumed publish that fails again still says how to resume', async () => {
		git_ops.git_head_subject.mockResolvedValue(`publish v${VERSION_BEFORE}`);
		const mock_spawn = await get_mock_spawn();
		mock_spawn.result = (call) =>
			call.name === 'git'
				? answer_git_call(call)
				: { kind: 'exited', code: call.args[0] === 'publish' ? 1 : 0 };

		const error = await Promise.resolve(publish_task.run(create_mock_publish_task_context())).catch(
			(e: unknown) => e
		);

		assert(error instanceof TaskError, 'expected a failed publish to throw a TaskError');
		assert.include(error.message, 'run `gro publish` to resume');
		assert.notInclude(to_steps(mock_spawn.calls), 'changeset version');
	});

	test('a release commit that has its tag is not resumed', async () => {
		git_ops.git_head_subject.mockResolvedValue(`publish v${VERSION_BEFORE}`);
		git_ops.git_tag_exists.mockResolvedValue(true);
		const mock_spawn = await get_mock_spawn();

		await publish_task.run(create_mock_publish_task_context());

		assert.include(to_steps(mock_spawn.calls), 'changeset version');
	});

	describe('a release another machine finished, whose tag the pull leaves on the remote', () => {
		beforeEach(async () => {
			const { package_json_load } = vi.mocked(await import('#lib/package_json.ts'));
			package_json_load.mockReset();
			package_json_load.mockResolvedValue(to_package_json(VERSION_BEFORE));
			git_ops.git_pull.mockImplementation(async () => {
				package_json_load.mockResolvedValue(to_package_json(VERSION_AFTER));
				git_ops.git_head_subject.mockResolvedValue(`publish v${VERSION_AFTER}`);
			});
			git_ops.git_remote_tag_exists.mockResolvedValue(true);
			await stub_no_changesets();
		});

		const PULL = { pull: true, 'no-pull': false } as const;

		test.each([
			['', {}],
			[' with --dry', { dry: true }]
		])('is refused as nothing to publish%s', async (_label, args) => {
			const mock_spawn = await get_mock_spawn();

			const error = await Promise.resolve(
				publish_task.run(create_mock_publish_task_context({ ...PULL, ...args }))
			).catch((e: unknown) => e);

			assert(error instanceof TaskError, 'expected nothing to publish to throw a TaskError');
			assert.include(error.message, 'no changesets to publish');
			assert.notInclude(to_steps(mock_spawn.calls), 'changeset publish');
			assert.deepEqual(git_ops.git_remote_tag_exists.mock.calls, [['origin', `v${VERSION_AFTER}`]]);
		});

		test('builds and stops with --optional', async () => {
			const mock_spawn = await get_mock_spawn();
			const ctx = create_mock_publish_task_context({
				...PULL,
				optional: true,
				build: true,
				'no-build': false
			});

			await publish_task.run(ctx);

			assert.ok(vi.mocked(ctx.invoke_task).mock.calls.some(([name]) => name === 'build'));
			const steps = to_steps(mock_spawn.calls);
			assert.notInclude(steps, 'changeset publish');
			assert.notInclude(steps, 'git push');
		});
	});

	test('a remote that fails to say whether it has the tag fails the publish', async () => {
		git_ops.git_head_subject.mockResolvedValue(`publish v${VERSION_BEFORE}`);
		const mock_spawn = await get_mock_spawn();
		mock_spawn.result = (call) =>
			call.name === 'git' && call.args[0] !== 'ls-remote'
				? answer_git_call(call)
				: { kind: 'exited', code: call.name === 'git' ? 128 : 0 };

		const error = await Promise.resolve(publish_task.run(create_mock_publish_task_context())).catch(
			(e: unknown) => e
		);

		assert(error instanceof TaskError, 'expected an unreachable remote to throw a TaskError');
		assert.include(error.message, `v${VERSION_BEFORE}`);
		assert.include(error.message, 'code 128');
		const steps = to_steps(mock_spawn.calls);
		assert.notInclude(steps, 'changeset version');
		assert.notInclude(steps, 'changeset publish');
	});

	test('a release commit of another version is not resumed', async () => {
		git_ops.git_head_subject.mockResolvedValue('publish v0.9.0');
		const mock_spawn = await get_mock_spawn();

		await publish_task.run(create_mock_publish_task_context());

		assert.include(to_steps(mock_spawn.calls), 'changeset version');
	});

	test('no changesets without --optional refuses before running Changesets', async () => {
		await stub_no_changesets();
		const mock_spawn = await get_mock_spawn();

		const error = await Promise.resolve(publish_task.run(create_mock_publish_task_context())).catch(
			(e: unknown) => e
		);

		assert(error instanceof TaskError, 'expected no changesets to throw a TaskError');
		assert.include(error.message, 'no changesets to publish');
		assert.notInclude(to_steps(mock_spawn.calls), 'changeset version');
	});

	test('--dry refuses no changesets, as a real publish would', async () => {
		await stub_no_changesets();

		const error = await Promise.resolve(
			publish_task.run(create_mock_publish_task_context({ dry: true }))
		).catch((e: unknown) => e);

		assert(error instanceof TaskError, 'expected no changesets to throw a TaskError');
	});

	test('--optional with no changesets builds with gen and never runs Changesets', async () => {
		await stub_no_changesets();
		const mock_spawn = await get_mock_spawn();
		const ctx = create_mock_publish_task_context({
			optional: true,
			build: true,
			'no-build': false
		});

		await publish_task.run(ctx);

		assert.deepEqual(
			mock_spawn.calls.filter(({ name }) => name === 'changeset'),
			[]
		);
		assert.notInclude(to_steps(mock_spawn.calls), 'git commit');
		assert.notInclude(to_steps(mock_spawn.calls), 'git push');
		assert.deepEqual(
			vi.mocked(ctx.invoke_task).mock.calls.find(([name]) => name === 'build'),
			['build', { sync: false, install: false, gen: true, force_build: false }]
		);
	});

	test('--optional with no version change makes no release commit', async () => {
		const { package_json_load } = vi.mocked(await import('#lib/package_json.ts'));
		package_json_load.mockReset();
		package_json_load.mockResolvedValue(to_package_json(VERSION_BEFORE));
		const mock_spawn = await get_mock_spawn();

		await publish_task.run(create_mock_publish_task_context({ optional: true }));

		assert.notInclude(to_steps(mock_spawn.calls), 'git commit');
		assert.notInclude(to_steps(mock_spawn.calls), 'changeset publish');
	});

	test('--dry makes no release commit', async () => {
		const mock_spawn = await get_mock_spawn();

		await publish_task.run(create_mock_publish_task_context({ dry: true }));

		assert.notInclude(to_steps(mock_spawn.calls), 'git commit');
		assert.notInclude(to_steps(mock_spawn.calls), 'changeset publish');
	});

	test('a failed `changeset version` is a TaskError, before anything is committed', async () => {
		(await get_mock_spawn()).result = ({ args }) =>
			args[0] === 'version' ? { kind: 'exited', code: 1 } : { kind: 'exited', code: 0 };
		const ctx = create_mock_publish_task_context();

		let error;
		try {
			await publish_task.run(ctx);
		} catch (e) {
			error = e;
		}

		assert(error instanceof TaskError, 'expected a failed version bump to throw a TaskError');
		assert.include(error.message, 'changeset version failed: no commits were made');
		assert.deepEqual(vi.mocked(ctx.log.error).mock.calls, []);
		const { calls } = await get_mock_spawn();
		assert.ok(
			!calls.some(({ name, args }) => name === 'git' && args[0] === 'commit'),
			'expected no commit'
		);
	});

	const to_dry_error = async (package_json: object): Promise<unknown> => {
		const { package_json_load } = vi.mocked(await import('#lib/package_json.ts'));
		package_json_load.mockReset();
		package_json_load.mockResolvedValue(package_json as never);
		try {
			await publish_task.run(create_mock_publish_task_context({ dry: true }));
		} catch (e) {
			return e;
		}
		return undefined;
	};

	test('--dry refuses a package with no parseable repository url', async () => {
		const error = await to_dry_error({ name: 'a', version: '1.0.0' });
		assert(error instanceof TaskError, 'expected a TaskError');
		assert.include(error.message, 'must contain a repo url');
	});

	test('--dry refuses a package with no version', async () => {
		const error = await to_dry_error({
			name: 'a',
			repository: 'https://github.com/fuzdev/test_pkg'
		});
		assert(error instanceof TaskError, 'expected a TaskError');
		assert.include(error.message, 'Failed to find package.json version');
	});

	test('--dry passes a package a real publish would accept', async () => {
		assert.strictEqual(await to_dry_error(to_package_json(VERSION_BEFORE)), undefined);
	});
});
