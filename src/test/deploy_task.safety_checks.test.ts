import { describe, test, expect, vi, beforeEach, afterEach } from 'vitest';
import { mkdtempSync, realpathSync, rmSync, symlinkSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

import { task as deploy_task, DEPLOY_CLONE_CONFIG_KEY, type Args } from '#lib/deploy.task.ts';
import { TaskError } from '#lib/task_error.ts';

import {
	create_mock_deploy_task_context,
	setup_successful_git_mocks,
	setup_successful_fs_mocks,
	setup_successful_spawn_mock,
	to_spawn_result,
	ORIGIN_URL
} from './deploy_task_test_helpers.ts';
import { create_mock_fs_dir, get_mock_project, to_mock_file_info } from './fs_mocks.ts';
import { git_ops } from './git_mocks.ts';

// Mock dependencies
vi.mock('#lib/spawn.ts', async () =>
	(await import('./git_mocks.ts')).create_mock_git_spawn_module()
);

vi.mock('#lib/fs.ts', async () => (await import('./fs_mocks.ts')).create_mock_fs_module());

describe('deploy_task safety checks', () => {
	beforeEach(async () => {
		vi.clearAllMocks();
		await setup_successful_git_mocks();
		await setup_successful_fs_mocks();
		await setup_successful_spawn_mock();
	});

	afterEach(() => {
		vi.resetAllMocks();
	});

	describe('deploy dir validation', () => {
		const assert_refused_before_git = async (deploy_dir: string): Promise<void> => {
			const git = git_ops;
			const { git_command: spawn, git_command_out: spawn_out } = git_ops;
			const { remove } = await get_mock_project();

			const ctx = create_mock_deploy_task_context({ deploy_dir, dry: true });

			await expect(deploy_task.run(ctx)).rejects.toThrow(
				'the project, the working directory, the home directory, or one of their ancestors'
			);
			for (const fn of [
				git.git_check_clean_workspace,
				git.git_checkout,
				git.git_pull,
				git.git_remote_branch_exists,
				spawn,
				spawn_out,
				remove
			]) {
				expect(fn).not.toHaveBeenCalled();
			}
		};

		test('refuses the project before any git call', async () => {
			await assert_refused_before_git('.');
		});

		test('refuses an ancestor of the project before any git call', async () => {
			// the mock fs opens a directory outside the project as a mock handle
			const { fs } = vi.mocked(await import('#lib/fs.ts'));
			vi.mocked(fs.open_dir).mockImplementation(async (path) => create_mock_fs_dir(path) as any);
			await assert_refused_before_git('..');
		});

		test('refuses a symlink resolving to the project before any git call', async () => {
			// the mock fs follows no symlink, so this test resolves with the real one
			const { fs } = vi.mocked(await import('#lib/fs.ts'));
			const actual = await vi.importActual<typeof import('#lib/fs.ts')>('#lib/fs.ts');
			vi.mocked(fs.real_path).mockImplementation(actual.fs.real_path);
			const dir = realpathSync(mkdtempSync(join(tmpdir(), 'gro-deploy-dir-')));
			try {
				symlinkSync(process.cwd(), join(dir, 'link'));
				await assert_refused_before_git(join(dir, 'link'));
			} finally {
				rmSync(dir, { recursive: true, force: true });
			}
		});
	});

	describe('deploy dir ownership', () => {
		const assert_refused = async (
			deploy_dir: string,
			message: string,
			args: Partial<Args> = {}
		): Promise<void> => {
			const git = git_ops;
			const { git_command: spawn } = git_ops;
			const { remove, mkdir } = await get_mock_project();

			const ctx = create_mock_deploy_task_context({ deploy_dir, dry: true, ...args });

			await expect(deploy_task.run(ctx)).rejects.toThrow(message);
			for (const fn of [
				git.git_check_clean_workspace,
				git.git_checkout,
				git.git_pull,
				git.git_remote_branch_exists,
				git.git_current_branch_name,
				spawn,
				remove,
				mkdir
			]) {
				expect(fn).not.toHaveBeenCalled();
			}
		};

		test('refuses a deploy dir inside the project but not beneath `.gro/`', async () => {
			for (const deploy_dir of ['build', 'src/deploy', '.gro', '.gro/', 'deploy']) {
				await assert_refused(deploy_dir, 'inside the project but not beneath `.gro/`');
			}
		});

		test('escapes the real path of a deploy dir it refuses', async () => {
			await assert_refused(
				'src/de\u001bploy',
				`resolves to ${process.cwd()}/src/de\\u{1b}ploy, inside the project`
			);
			// the real path of `$HOME` is one of the directories Gro never owns
			const { fs } = vi.mocked(await import('#lib/fs.ts'));
			vi.mocked(fs.open_dir).mockImplementation(async (path) => create_mock_fs_dir(path) as any);
			vi.mocked(fs.real_path).mockImplementation(async (path) =>
				path === process.env.HOME ? '/ho\u001bme' : path
			);
			await assert_refused('/ho\u001bme', 'resolves to /ho\\u{1b}me,');
		});

		// `tag` is what `git config --get` prints for the deploy-clone tag, `null` failing as unset
		const mock_git_out = async (
			out: (args: ReadonlyArray<string>, cwd: string | undefined) => string | null,
			tag: string | null = 'true\n',
			git_dir: (cwd: string | undefined) => string | null = (cwd) => cwd + '/.git\n'
		): Promise<void> => {
			const { git_command_out: spawn_out } = git_ops;
			vi.mocked(spawn_out).mockImplementation(async (_command, args = [], options) => {
				// no cwd is the project, spawn's default
				const cwd = options?.cwd === undefined ? process.cwd() : String(options.cwd);
				const stdout =
					args[0] === 'config'
						? tag
						: args[1] === '--absolute-git-dir'
							? git_dir(cwd)
							: out(args, cwd);
				return stdout === null
					? { result: to_spawn_result(128), stdout: '', stderr: 'fatal: boom\n' }
					: { result: to_spawn_result(0), stdout, stderr: '' };
			});
		};

		// both the remote-branch-exists path and the missing one, which remove the deploy dir
		for (const remote_target_exists of [true, false]) {
			describe(
				remote_target_exists ? 'with the remote target' : 'without the remote target',
				() => {
					beforeEach(async () => {
						const { git_remote_branch_exists } = git_ops;
						vi.mocked(git_remote_branch_exists).mockResolvedValue(remote_target_exists);
					});

					test('refuses an existing deploy dir inside another repo, removing nothing', async () => {
						await mock_git_out((args) =>
							args[0] === 'rev-parse' ? process.cwd() + '\n' : ORIGIN_URL
						);
						await assert_refused('.gro/deploy', `inside the git repo at ${process.cwd()}`);
					});

					test('escapes the paths and URLs git prints in a refusal', async () => {
						await mock_git_out((args) =>
							args[0] === 'rev-parse' ? '/else\u001bwhere\n' : ORIGIN_URL
						);
						await assert_refused('.gro/deploy', 'inside the git repo at /else\\u{1b}where.');
						const own = (args: ReadonlyArray<string>, cwd: string | undefined) =>
							args[0] === 'rev-parse'
								? cwd + '\n'
								: cwd === process.cwd()
									? 'git@a\u001b:b.git'
									: 'git@c\u001b:d.git';
						await mock_git_out(own, 'true\n', () => '/else\u001bwhere.git\n');
						await assert_refused('.gro/deploy', 'its git dir is /else\\u{1b}where.git,');
						await assert_refused(
							'.gro/de\u001bploy',
							`not its own ${process.cwd()}/.gro/de\\u{1b}ploy/.git`
						);
						await mock_git_out(own);
						await assert_refused(
							'.gro/deploy',
							"remote is git@c\\u{1b}:d.git, not the project's git@a\\u{1b}:b.git"
						);
					});

					test('refuses an existing deploy dir in no repo', async () => {
						await mock_git_out((args) => (args[0] === 'rev-parse' ? null : ORIGIN_URL));
						await assert_refused('.gro/deploy', 'it is not in a git repo');
					});

					test("refuses an existing deploy dir whose origin is not the project's", async () => {
						await mock_git_out((args, cwd) =>
							args[0] === 'rev-parse'
								? cwd + '\n'
								: cwd === process.cwd()
									? ORIGIN_URL
									: 'git@example.com:someone/else.git'
						);
						await assert_refused('.gro/deploy', 'remote is git@example.com:someone/else.git');
					});

					test("hides the user info of remotes that differ, but for the scp form's and an SSH user", async () => {
						for (const [actual, expected, printed] of [
							[
								'https://me:secret@example.com/a.git',
								'https://token@example.com/b.git',
								"https://<redacted>@example.com/a.git, not the project's https://<redacted>@example.com/b.git."
							],
							[
								'https://me:se@cret@example.com/a@b.git',
								'https://example.com/@me/b.git',
								"https://<redacted>@example.com/a@b.git, not the project's https://example.com/@me/b.git."
							],
							[
								'ssh://git@example.com/a.git',
								'git@example.com:a.git',
								"ssh://git@example.com/a.git, not the project's git@example.com:a.git."
							],
							[
								'git+ssh://git@example.com/a.git',
								'ssh+git://git@example.com/b.git',
								"git+ssh://git@example.com/a.git, not the project's ssh+git://git@example.com/b.git."
							],
							[
								'ssh://git:secret@example.com/a.git',
								'ext::HTTPS://token@example.com/a.git',
								"ssh://<redacted>@example.com/a.git, not the project's ext::HTTPS://<redacted>@example.com/a.git."
							],
							[
								'https://me:se/cr@et@example.com/a.git',
								'https://example.com:8443/@me/b.git',
								"https://<redacted>@example.com/a.git, not the project's https://example.com:8443/@me/b.git."
							],
							[
								'ssh://git%3Asecret@example.com/a.git',
								'example.com:@scope/a.git',
								"ssh://<redacted>@example.com/a.git, not the project's example.com:@scope/a.git."
							],
							[
								'example.com:me/a@b.git',
								'/srv/me:a@b/c.git',
								"example.com:me/a@b.git, not the project's /srv/me:a@b/c.git."
							],
							[
								'https://old@example.com/a.git',
								'https://new@example.com/a.git',
								"https://<redacted>@example.com/a.git, not the project's https://<redacted>@example.com/a.git, and only their user info differs."
							],
							[
								'https://example.com/a.git',
								'https://token@example.com/a.git',
								"https://example.com/a.git, not the project's https://<redacted>@example.com/a.git, and only their user info differs."
							]
						] as const) {
							await mock_git_out((args, cwd) =>
								args[0] === 'rev-parse' ? cwd + '\n' : cwd === process.cwd() ? expected : actual
							);
							await assert_refused('.gro/deploy', `its \`origin\` remote is ${printed} Gro never`);
						}
					});

					test('refuses an existing deploy dir with no origin', async () => {
						await mock_git_out((args, cwd) =>
							args[0] === 'rev-parse' ? cwd + '\n' : cwd === process.cwd() ? ORIGIN_URL : null
						);
						await assert_refused('.gro/deploy', 'it has no `origin` remote', { dry: false });
					});

					test('refuses a same-origin checkout without the deploy-clone tag', async () => {
						const same_origin = (args: ReadonlyArray<string>, cwd: string | undefined) =>
							args[0] === 'rev-parse' ? cwd + '\n' : ORIGIN_URL;
						for (const tag of [null, 'false\n', '']) {
							await mock_git_out(same_origin, tag);
							await assert_refused(
								'.gro/deploy',
								`lacks the local git config \`${DEPLOY_CLONE_CONFIG_KEY} true\``
							);
						}
					});

					test('refuses a deploy dir whose git dir is not its own `.git` directory', async () => {
						const same_origin = (args: ReadonlyArray<string>, cwd: string | undefined) =>
							args[0] === 'rev-parse' ? cwd + '\n' : ORIGIN_URL;
						// a bare repo elsewhere, its `core.worktree` pointing here
						await mock_git_out(same_origin, 'true\n', () => '/elsewhere/bare.git\n');
						await assert_refused('.gro/deploy', 'its git dir is /elsewhere/bare.git');
						// `.git` a file, as for a linked worktree, though git names the path
						const { stat } = await get_mock_project();
						vi.mocked(stat).mockImplementation(async (path) =>
							path.endsWith('/.git')
								? to_mock_file_info()
								: { ...to_mock_file_info(), kind: 'directory' }
						);
						await mock_git_out(same_origin);
						await assert_refused('.gro/deploy', 'its .git is not a directory');
					});

					test('refuses a deploy dir that is a file, before any git call', async () => {
						const { stat } = await get_mock_project();
						const { git_command_out: spawn_out } = git_ops;
						vi.mocked(stat).mockResolvedValue(to_mock_file_info());
						await assert_refused('.gro/deploy', 'it is not a directory');
						expect(spawn_out).not.toHaveBeenCalled();
					});

					test('the refusal tells the user to remove it themselves', async () => {
						await mock_git_out(() => null);
						await assert_refused('.gro/deploy', 'remove it yourself');
					});
				}
			);
		}

		test('a missing deploy dir is never checked with git', async () => {
			const { git_command_out: spawn_out } = git_ops;
			const { exists } = await get_mock_project();
			vi.mocked(exists).mockImplementation(async (path) => path !== '.gro/deploy');

			await deploy_task.run(create_mock_deploy_task_context({ dry: true }));

			expect(spawn_out).not.toHaveBeenCalledWith(
				'git',
				['rev-parse', '--show-toplevel'],
				expect.anything()
			);
		});

		test("a tagged clone with the project's origin is accepted and synced", async () => {
			const { git_pull } = git_ops;
			const { git_command_out: spawn_out } = git_ops;

			await deploy_task.run(create_mock_deploy_task_context({ dry: true }));

			expect(spawn_out).toHaveBeenCalledWith(
				'git',
				['config', '--local', '--get', DEPLOY_CLONE_CONFIG_KEY],
				{ cwd: resolve('.gro/deploy') }
			);
			expect(git_pull).toHaveBeenCalledWith('origin', 'deploy', { cwd: resolve('.gro/deploy') });
		});
	});

	describe('custom target branch validation', () => {
		test('throws TaskError when target is custom and force=false', async () => {
			const ctx = create_mock_deploy_task_context({
				target: 'custom-branch',
				force: false
			});

			await expect(deploy_task.run(ctx)).rejects.toThrow(TaskError);
			await expect(deploy_task.run(ctx)).rejects.toThrow(/custom target branch/);
			await expect(deploy_task.run(ctx)).rejects.toThrow(/custom-branch/);
			await expect(deploy_task.run(ctx)).rejects.toThrow(/--force/);
		});

		test('the refusal prints the target with its controls escaped', async () => {
			const ctx = create_mock_deploy_task_context({ target: 'cu\u001bstom' });
			await expect(deploy_task.run(ctx)).rejects.toThrow(
				"Warning! You are deploying to a custom target branch 'cu\\u{1b}stom', " +
					"instead of the default 'deploy' branch. This is destructive to your 'cu\\u{1b}stom' branch! " +
					"If you understand and are OK with deleting your branch 'cu\\u{1b}stom',"
			);
		});

		test('allows custom target branch with force=true', async () => {
			const { exists } = await get_mock_project();
			vi.mocked(exists).mockResolvedValue(true);

			const ctx = create_mock_deploy_task_context({
				target: 'custom-branch',
				force: true,
				dry: true // Skip push
			});

			// Should not throw
			await expect(deploy_task.run(ctx)).resolves.toBeUndefined();
		});
	});

	describe('branch name validation', () => {
		test('refuses a target or source git would read as more than one name before any git call', async () => {
			const { git_command: spawn, git_command_out: spawn_out } = git_ops;
			const { remove } = await get_mock_project();
			for (const [args, name] of [
				[{ target: 'a..b', force: true }, 'a..b'],
				[{ source: 'a..b' }, 'a..b'],
				[{ target: '-x', force: true }, '-x']
			] as const) {
				vi.clearAllMocks();
				const ctx = create_mock_deploy_task_context({ ...args, dry: true });
				await expect(deploy_task.run(ctx)).rejects.toThrow(
					`gro refuses the git branch '${name}': it must be legal by \`git check-ref-format\`,`
				);
				for (const fn of [
					git_ops.git_check_clean_workspace,
					git_ops.git_local_branch_exists,
					git_ops.git_checkout,
					git_ops.git_pull,
					git_ops.git_remote_branch_exists,
					spawn,
					spawn_out,
					remove
				]) {
					expect(fn).not.toHaveBeenCalled();
				}
			}
		});
	});

	describe('dangerous branch validation', () => {
		test('throws TaskError when target is main and dangerous=false', async () => {
			const ctx = create_mock_deploy_task_context({
				target: 'main',
				force: true, // Need force for custom target
				dangerous: false
			});

			await expect(deploy_task.run(ctx)).rejects.toThrow(TaskError);
			await expect(deploy_task.run(ctx)).rejects.toThrow(/appears very dangerous/);
			await expect(deploy_task.run(ctx)).rejects.toThrow(/main/);
			await expect(deploy_task.run(ctx)).rejects.toThrow(/--dangerous/);
		});

		test('throws TaskError when target is master and dangerous=false', async () => {
			const ctx = create_mock_deploy_task_context({
				target: 'master',
				force: true, // Need force for custom target
				dangerous: false
			});

			await expect(deploy_task.run(ctx)).rejects.toThrow(TaskError);
			await expect(deploy_task.run(ctx)).rejects.toThrow(/appears very dangerous/);
			await expect(deploy_task.run(ctx)).rejects.toThrow(/master/);
			await expect(deploy_task.run(ctx)).rejects.toThrow(/--dangerous/);
		});

		test('allows dangerous branch with dangerous=true', async () => {
			const { exists } = await get_mock_project();
			vi.mocked(exists).mockResolvedValue(true);

			const ctx = create_mock_deploy_task_context({
				target: 'main',
				force: true, // Also need force for custom target
				dangerous: true,
				dry: true
			});

			// Should not throw
			await expect(deploy_task.run(ctx)).resolves.toBeUndefined();
		});

		test('requires both force and dangerous for dangerous custom branches', async () => {
			// Missing force
			const ctx1 = create_mock_deploy_task_context({
				target: 'main',
				force: false,
				dangerous: true
			});

			await expect(deploy_task.run(ctx1)).rejects.toThrow(TaskError);
			await expect(deploy_task.run(ctx1)).rejects.toThrow(/--force/);

			// Missing dangerous
			const ctx2 = create_mock_deploy_task_context({
				target: 'main',
				force: true,
				dangerous: false
			});

			await expect(deploy_task.run(ctx2)).rejects.toThrow(TaskError);
			await expect(deploy_task.run(ctx2)).rejects.toThrow(/--dangerous/);
		});
	});

	describe('workspace cleanliness check', () => {
		test('throws TaskError when workspace has uncommitted changes', async () => {
			const { git_check_clean_workspace } = git_ops;

			vi.mocked(git_check_clean_workspace).mockResolvedValue(
				'Modified files:\n  src/lib/foo.ts\n  src/lib/bar.ts'
			);

			const ctx = create_mock_deploy_task_context();

			await expect(deploy_task.run(ctx)).rejects.toThrow(TaskError);
			await expect(deploy_task.run(ctx)).rejects.toThrow(/uncommitted changes/);
		});

		test('throws TaskError when workspace has untracked files', async () => {
			const { git_check_clean_workspace } = git_ops;

			vi.mocked(git_check_clean_workspace).mockResolvedValue('Untracked files:\n  temp.ts');

			const ctx = create_mock_deploy_task_context();

			await expect(deploy_task.run(ctx)).rejects.toThrow(TaskError);
			await expect(deploy_task.run(ctx)).rejects.toThrow(/uncommitted changes/);
		});
	});

	describe('git pull.rebase setting check', () => {
		test('throws TaskError when pull.rebase is not configured', async () => {
			const { git_check_setting_pull_rebase } = git_ops;

			vi.mocked(git_check_setting_pull_rebase).mockResolvedValue(false);

			const ctx = create_mock_deploy_task_context();

			await expect(deploy_task.run(ctx)).rejects.toThrow(TaskError);
			await expect(deploy_task.run(ctx)).rejects.toThrow(/pull\.rebase/);
			await expect(deploy_task.run(ctx)).rejects.toThrow(/git config --global pull\.rebase true/);
		});
	});

	describe('post-pull workspace check', () => {
		test('throws TaskError when workspace is dirty after pull', async () => {
			const { git_check_clean_workspace } = git_ops;

			// Clean initially, dirty after pull
			let call_count = 0;
			vi.mocked(git_check_clean_workspace).mockImplementation(async () => {
				call_count++;
				// First call: clean
				// Second call (after pull): dirty (rebase conflict!)
				return call_count === 1 ? null : 'Rebasing... conflicts detected';
			});

			const ctx = create_mock_deploy_task_context();

			let error: TaskError | undefined;
			try {
				await deploy_task.run(ctx);
			} catch (e) {
				error = e as TaskError;
			}
			expect(error).toBeInstanceOf(TaskError);
			expect(error!.message).toContain('out of sync with the remote');
			expect(error!.message).toContain('git rebase --abort');
		});
	});

	describe('combined safety checks', () => {
		test('checks are performed in correct order (custom target checked first)', async () => {
			const { git_check_clean_workspace } = git_ops;

			// Set dirty workspace
			vi.mocked(git_check_clean_workspace).mockResolvedValue('Modified: src/foo.ts');

			const ctx = create_mock_deploy_task_context({
				target: 'custom',
				force: false
			});

			// Should fail on custom target check, not workspace check
			await expect(deploy_task.run(ctx)).rejects.toThrow(/custom target branch/);
		});

		test('checks dangerous branch before workspace check', async () => {
			const { git_check_clean_workspace } = git_ops;

			// Set dirty workspace
			vi.mocked(git_check_clean_workspace).mockResolvedValue('Modified: src/foo.ts');

			const ctx = create_mock_deploy_task_context({
				target: 'main',
				force: true,
				dangerous: false
			});

			// Should fail on dangerous branch check, not workspace check
			await expect(deploy_task.run(ctx)).rejects.toThrow(/appears very dangerous/);
		});

		test('all safety checks pass in normal scenario', async () => {
			const { exists } = await get_mock_project();
			vi.mocked(exists).mockResolvedValue(true);

			const ctx = create_mock_deploy_task_context({
				target: 'deploy', // default, safe
				force: false, // not needed for default
				dangerous: false, // not needed for safe branch
				dry: true
			});

			// All checks should pass
			await expect(deploy_task.run(ctx)).resolves.toBeUndefined();
		});
	});
});
