import { test, assert, onTestFinished } from 'vitest';
import { chmod, mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { watch_dir } from '#lib/internal/watch_dir.ts';

import { require_modes_bind } from '../fs_test_helpers.ts';

test('a chokidar error goes to `on_error`, not thrown', async () => {
	require_modes_bind();
	const dir = await mkdtemp(join(tmpdir(), 'gro_watch_dir_error_'));
	const locked = join(dir, 'locked');
	onTestFinished(async () => {
		await chmod(locked, 0o755).catch(() => {}); // absent when `mkdir` failed
		await rm(dir, { recursive: true, force: true });
	});
	await mkdir(locked);
	await writeFile(join(locked, 'x.ts'), '');
	await chmod(locked, 0o000);
	const errors: Array<unknown> = [];
	const watcher = watch_dir({
		dir,
		on_change: () => {},
		on_error: (error) => errors.push(error)
	});
	await watcher.init();
	await watcher.close();
	assert.equal(errors.length, 1);
	assert.equal((errors[0] as NodeJS.ErrnoException).code, 'EACCES');
});

test('a `.tmp.` in the path of the directory ignores nothing, only one beneath it', async () => {
	const base = await mkdtemp(join(tmpdir(), 'gro_watch_dir_tmp_'));
	onTestFinished(() => rm(base, { recursive: true, force: true }));
	const dir = join(base, 'my.tmp.project');
	await mkdir(join(dir, 'sub.tmp.dir'), { recursive: true });
	await writeFile(join(dir, 'a.ts'), '');
	await writeFile(join(dir, 'b.tmp.ts'), '');
	await writeFile(join(dir, 'sub.tmp.dir', 'c.ts'), '');
	const added: Array<string> = [];
	const watcher = watch_dir({
		dir,
		on_change: ({ type, path }) => {
			if (type === 'add') added.push(path);
		}
	});
	await watcher.init();
	await watcher.close();
	assert.deepEqual(added.sort(), [dir, join(dir, 'a.ts')]);
});

test('`close` before `init` settles resolves it, and a later `init` watches again', async () => {
	const dir = await mkdtemp(join(tmpdir(), 'gro_watch_dir_close_'));
	onTestFinished(() => rm(dir, { recursive: true, force: true }));
	await writeFile(join(dir, 'a.ts'), '');
	const added: Array<string> = [];
	const watcher = watch_dir({
		dir,
		on_change: ({ type, path }) => {
			if (type === 'add') added.push(path);
		}
	});
	const initing = watcher.init();
	await watcher.close();
	await initing;
	added.length = 0;
	await watcher.init();
	await watcher.close();
	assert.deepEqual(added.sort(), [dir, join(dir, 'a.ts')]);
});
