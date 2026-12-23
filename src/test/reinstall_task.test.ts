import { test, assert, vi, beforeEach, afterEach } from 'vitest';
import { existsSync, mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { create_mock_task_context } from './test_helpers.ts';

/*

Hermetic: the cwd moves to a sandbox project and the modules reload,
so `fs.project` is the sandbox, and no deletion reaches the repo. The install is mocked.
`process.chdir` needs Vitest's default `forks` pool.

*/

vi.mock('#lib/npm_install_helpers.ts', async (import_original) => ({
	...(await import_original<typeof import('#lib/npm_install_helpers.ts')>()),
	install_with_cache_healing_or_throw: vi.fn()
}));

vi.mock('#lib/spawn.ts', async () => (await import('./spawn_mocks.ts')).create_mock_spawn_module());

let project: string;
let cwd: string;

beforeEach(() => {
	cwd = process.cwd();
	project = realpathSync(mkdtempSync(join(tmpdir(), 'gro-reinstall-')));
	process.chdir(project);
	vi.resetModules();
});

afterEach(() => {
	process.chdir(cwd);
	rmSync(project, { recursive: true, force: true });
});

const LOCKFILE = 'package-lock.json';
const NODE_MODULES = 'node_modules';

/**
 * Runs the task with an install that writes only `written`,
 * returning which of the two paths each install found, before it wrote.
 */
const run_reinstall = async (written: Array<string>): Promise<Array<Array<string>>> => {
	const { install_with_cache_healing_or_throw } = vi.mocked(
		await import('#lib/npm_install_helpers.ts')
	);
	const found: Array<Array<string>> = [];
	install_with_cache_healing_or_throw.mockReset();
	install_with_cache_healing_or_throw.mockImplementation(async () => {
		found.push([LOCKFILE, NODE_MODULES].filter((name) => existsSync(join(project, name))));
		if (written.includes(LOCKFILE)) writeFileSync(join(project, LOCKFILE), '{}');
		if (written.includes(NODE_MODULES)) {
			mkdirSync(join(project, NODE_MODULES, 'a'), { recursive: true });
		}
	});
	const { task } = await import('#lib/reinstall.task.ts');
	assert.strictEqual((await import('#lib/fs.ts')).fs.project.path, project);
	await task.run(create_mock_task_context());
	return found;
};

test('installs, installs with neither the lockfile nor `node_modules`, then with no lockfile', async () => {
	assert.deepEqual(await run_reinstall([LOCKFILE, NODE_MODULES]), [[], [], [NODE_MODULES]]);
});

test('a project whose install makes no `node_modules`, having no deps, reinstalls', async () => {
	assert.deepEqual(await run_reinstall([LOCKFILE]), [[], [], []]);
});

test('a project whose install writes no lockfile reinstalls', async () => {
	assert.deepEqual(await run_reinstall([NODE_MODULES]), [[], [], [NODE_MODULES]]);
});
