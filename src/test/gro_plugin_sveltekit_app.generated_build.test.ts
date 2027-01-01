import { afterEach, assert, beforeEach, describe, test } from 'vitest';
import {
	existsSync,
	mkdirSync,
	readdirSync,
	readFileSync,
	symlinkSync,
	writeFileSync
} from 'node:fs';
import { dirname, join } from 'node:path';

import { gro_plugin_sveltekit_app } from '#lib/gro_plugin_sveltekit_app.ts';
import { FsError } from '#lib/fs_error.ts';
import { TaskError } from '#lib/task_error.ts';
import {
	create_fs_sandbox,
	create_project_fs_paths,
	remove_fs_sandbox,
	type FsSandbox
} from './fs_test_helpers.ts';
import { create_mock_fs_dir, create_mock_project_fs_paths, to_mock_file_info } from './fs_mocks.ts';
import { create_mock_spawn } from './spawn_mocks.ts';
import { create_mock_plugin_context } from './test_helpers.ts';

const GENERATED = '.svelte-kit/generated/build';
const PLANTED = `${GENERATED}/client-optimized/nodes/2.mjs`;

const spawn = create_mock_spawn();
let sandbox: FsSandbox;

beforeEach(async () => {
	sandbox = await create_fs_sandbox();
});

afterEach(() => {
	spawn.reset();
	remove_fs_sandbox(sandbox);
});

const write = (path: string, text = ''): void => {
	const to = join(sandbox.root, path);
	mkdirSync(dirname(to), { recursive: true });
	writeFileSync(to, text);
};

const exists = (path: string): boolean => existsSync(join(sandbox.root, path));

const setup = async (dev: boolean, raw_rest_args: ReadonlyArray<string> = []): Promise<void> => {
	const fs_paths = await create_project_fs_paths(sandbox.root);
	await gro_plugin_sveltekit_app().setup!(
		create_mock_plugin_context({ dev, watch: true, host: { spawn, fs_paths }, raw_rest_args })
	);
};

const assert_fails = async (promise: Promise<void>, expected: string): Promise<void> => {
	let thrown: unknown;
	try {
		await promise;
	} catch (error) {
		thrown = error;
	}
	assert(thrown instanceof TaskError);
	assert.strictEqual(
		thrown.message,
		`Failed to clear \`${GENERATED}\` before \`vite build\`: ${expected}`
	);
	assert.lengthOf(spawn.calls, 0, 'vite never starts');
};

describe('before `vite build`', () => {
	test('deletes `generated/build` alone', async () => {
		const kept = [
			'.svelte-kit/generated/dev/nodes/0.js',
			'.svelte-kit/generated/root.js',
			'.svelte-kit/output/client/a.js',
			'.svelte-kit/types/route_meta_data.json',
			'build/index.html'
		];
		for (const path of [PLANTED, `${GENERATED}/root.js`, ...kept]) write(path);
		await setup(false);
		assert.isFalse(exists(GENERATED));
		for (const path of kept) assert.isTrue(exists(path), path);
		assert.deepEqual(spawn.calls[0]!.args, ['build']);
	});

	test('a missing directory at any depth is fine', async () => {
		await setup(false);
		mkdirSync(join(sandbox.root, '.svelte-kit'));
		await setup(false);
		mkdirSync(join(sandbox.root, '.svelte-kit/generated'));
		await setup(false);
		assert.lengthOf(spawn.calls, 3);
	});

	test('is done by the time vite starts', async () => {
		const ops: Array<string> = [];
		const project = create_mock_fs_dir('/project');
		project.stat.mockResolvedValue({ ...to_mock_file_info(), kind: 'directory' });
		project.remove.mockImplementation(async (path, options) => {
			ops.push(`remove ${path} ${JSON.stringify(options)}`);
			assert.lengthOf(spawn.calls, 0);
		});
		await gro_plugin_sveltekit_app().setup!(
			create_mock_plugin_context({
				dev: false,
				watch: false,
				host: { spawn, fs_paths: create_mock_project_fs_paths(project) }
			})
		);
		assert.deepEqual(ops, [`remove ${GENERATED} {"recursive":true,"missing_ok":true}`]);
		assert.lengthOf(spawn.calls, 1);
	});

	test('a failed removal fails the build, naming the path', async () => {
		const project = create_mock_fs_dir('/project');
		project.stat.mockResolvedValue({ ...to_mock_file_info(), kind: 'directory' });
		project.remove.mockRejectedValue(
			new FsError('permission_denied', `/project/${GENERATED}/root.js`)
		);
		await assert_fails(
			Promise.resolve(
				gro_plugin_sveltekit_app().setup!(
					create_mock_plugin_context({
						dev: false,
						watch: false,
						host: { spawn, fs_paths: create_mock_project_fs_paths(project) }
					})
				)
			),
			`permission_denied: /project/${GENERATED}/root.js`
		);
	});

	test('a symlink at `build` is removed, and what it leads to kept', async () => {
		write('src/a.ts', 'a');
		for (const target of [join(sandbox.root, 'src'), sandbox.outside]) {
			mkdirSync(join(sandbox.root, '.svelte-kit/generated'), { recursive: true });
			symlinkSync(target, join(sandbox.root, GENERATED));
			await setup(false);
			assert.deepEqual(readdirSync(join(sandbox.root, '.svelte-kit/generated')), []);
		}
		assert.isTrue(exists('src/a.ts'));
		assert.strictEqual(readFileSync(join(sandbox.outside, 'secret.txt'), 'utf8'), 'secret');
		assert.lengthOf(spawn.calls, 2);
	});

	// one inside the project is a link a handle would follow
	for (const where of ['inside', 'outside']) {
		for (const [link, rest] of [
			['.svelte-kit', 'generated/build/a.ts'],
			['.svelte-kit/generated', 'build/a.ts']
		] as const) {
			test(`a symlink at \`${link}\` leading ${where} the project fails the build, nothing deleted`, async () => {
				const target = where === 'inside' ? join(sandbox.root, 'src') : sandbox.outside;
				const file = join(target, rest);
				mkdirSync(dirname(file), { recursive: true });
				writeFileSync(file, '');
				mkdirSync(dirname(join(sandbox.root, link)), { recursive: true });
				symlinkSync(target, join(sandbox.root, link));
				await assert_fails(
					setup(false),
					`\`${link}\` is a symlink, which Gro doesn't follow to remove files`
				);
				assert.isTrue(existsSync(file));
			});
		}
	}

	test('nothing is deleted when forwarded args are refused', async () => {
		write(PLANTED);
		let refused = false;
		try {
			await setup(false, ['--', 'vite', '--help']);
		} catch {
			refused = true;
		}
		assert.isTrue(refused);
		assert.isTrue(exists(PLANTED));
	});
});

test('`vite dev` deletes nothing', async () => {
	write(PLANTED);
	await setup(true);
	assert.isTrue(exists(PLANTED));
	assert.deepEqual(spawn.calls[0]!.args, ['dev']);
});
