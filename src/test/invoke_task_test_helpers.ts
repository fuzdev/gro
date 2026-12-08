import { afterEach, beforeEach, vi } from 'vitest';
import { mkdtempSync, mkdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';

import { resolve_task, type ResolveTaskResult } from '#lib/invoke_task.ts';
import { create_empty_gro_config, type GroConfig } from '#lib/gro_config.ts';
import type { CliTaskArgs } from '#lib/task_args.ts';
import { create_project_fs_paths } from './fs_test_helpers.ts';

/**
 * The running test's temp project, a fresh directory per test in a file that calls
 * `setup_invoke_task_dir`.
 */
export let dir: string;

/**
 * Gives each test of the calling file a fresh temp project as `dir`, removed after the test,
 * and clears every mock after each test.
 */
export const setup_invoke_task_dir = (): void => {
	beforeEach(() => {
		dir = mkdtempSync(join(tmpdir(), 'gro_invoke_task_'));
	});

	afterEach(() => {
		rmSync(dir, { recursive: true, force: true });
		vi.clearAllMocks();
	});
};

/**
 * Writes a task module at each of `files`, relative to `dir`.
 */
export const write_tasks = (files: Array<string>): void => {
	for (const file of files) {
		const id = join(dir, file);
		mkdirSync(dirname(id), { recursive: true });
		writeFileSync(id, `export const task = {summary: 'does ${file}', run: () => {}};\n`);
	}
};

export const config: GroConfig = create_empty_gro_config();

export const cli_task_args = (
	task_name: string,
	task_path: string | null = null,
	args: CliTaskArgs['args'] = {}
): CliTaskArgs => ({ task_name, task_path, args });

// resolves through a real `FsPaths` whose project is `root`, the temp project by default
export const resolve = async (task_name: string, root: string = dir): Promise<ResolveTaskResult> =>
	resolve_task(await create_project_fs_paths(root), task_name);
