import { test, assert, vi, beforeEach } from 'vitest';
import { join, resolve } from 'node:path';

import { resolve_gro_module_path } from '#lib/internal/node_gro_module_path.ts';
import { TaskError } from '#lib/task_error.ts';

import { paths } from '../test_helpers.ts';

// the files the cwd holds, by absolute path, and its `package.json`'s text, null for none
const fs_state = vi.hoisted(() => ({
	files: new Set<string>(),
	package_json: null as string | null
}));

// only the cwd's `package.json` is faked, as the modules under test load through the real one
vi.mock('node:fs', async (import_original) => {
	const original = await import_original<typeof import('node:fs')>();
	const { resolve: resolve_path } = await import('node:path');
	return {
		...original,
		existsSync: (path: string) => fs_state.files.has(resolve_path(path)),
		readFileSync: ((path: string, ...rest: Array<unknown>) => {
			if (path !== 'package.json') {
				return (original.readFileSync as (...args: Array<unknown>) => unknown)(path, ...rest);
			}
			if (fs_state.package_json === null) {
				throw Object.assign(new Error('ENOENT: no such file or directory'), { code: 'ENOENT' });
			}
			return fs_state.package_json;
		}) as typeof original.readFileSync
	};
});

const set_cwd = (files: Array<string>, package_json: unknown = null): void => {
	fs_state.files = new Set(files.map((f) => resolve(f)));
	fs_state.package_json = package_json === null ? null : JSON.stringify(package_json);
};

// the running Gro's own directory, the one holding its modules
const running = (path: string): string => join(paths.root, 'src/lib', path);

beforeEach(() => {
	set_cwd([]);
});

test("falls back to the running Gro's directory, the one holding its modules", () => {
	assert.strictEqual(resolve_gro_module_path('loader.ts'), running('loader.ts'));
	assert.strictEqual(resolve_gro_module_path(), join(paths.root, 'src/lib'));
});

test('a checkout of Gro with `dist/src/gro.js` runs its own `dist/`', () => {
	set_cwd(['dist/src/gro.js', 'dist/src/invoke.js'], { name: '@fuzdev/gro' });
	assert.strictEqual(resolve_gro_module_path('invoke.js'), resolve('dist/src/invoke.js'));
});

test('a checkout of Gro whose `dist/` lacks the file throws, naming it and the rebuild', () => {
	set_cwd(['dist/src/gro.js'], { name: '@fuzdev/gro' });
	let error: unknown;
	try {
		resolve_gro_module_path('invoke.js');
	} catch (e) {
		error = e;
	}
	assert.instanceOf(error, TaskError);
	assert.strictEqual(
		error.message,
		`${resolve('dist/src/invoke.js')} is missing, so this checkout of @fuzdev/gro is partly built:` +
			' rebuild it with `npm run bootstrap`'
	);
});

test('a checkout of Gro with no `dist/src/gro.js` falls through, unbuilt', () => {
	set_cwd(['dist/src/invoke.js'], { name: '@fuzdev/gro' });
	assert.strictEqual(resolve_gro_module_path('invoke.js'), running('invoke.js'));
});

test('another project with `dist/src/gro.js` falls through, its `dist/` never run', () => {
	set_cwd(['dist/src/gro.js'], { name: '@fuzdev/other' });
	assert.strictEqual(resolve_gro_module_path('invoke.js'), running('invoke.js'));
	set_cwd(['dist/src/gro.js', 'dist/src/invoke.js'], { name: '@fuzdev/other' });
	assert.strictEqual(resolve_gro_module_path('invoke.js'), running('invoke.js'));
});

test('a `dist/src/gro.js` with no readable `package.json` falls through', () => {
	set_cwd(['dist/src/gro.js']);
	assert.strictEqual(resolve_gro_module_path('invoke.js'), running('invoke.js'));
	set_cwd(['dist/src/gro.js']);
	fs_state.package_json = '{"name": "@fuzdev/gro"';
	assert.strictEqual(resolve_gro_module_path('invoke.js'), running('invoke.js'));
	set_cwd(['dist/src/gro.js'], ['@fuzdev/gro']);
	assert.strictEqual(resolve_gro_module_path('invoke.js'), running('invoke.js'));
});

test("the refusal escapes the cwd's control characters", () => {
	const cwd = vi.spyOn(process, 'cwd').mockReturnValue('/p/a\u001b[2Jb');
	try {
		set_cwd(['dist/src/gro.js'], { name: '@fuzdev/gro' });
		assert.throws(
			() => resolve_gro_module_path('invoke.js'),
			/^\/p\/a\\u\{1b\}\[2Jb\/dist\/src\/invoke\.js is missing/
		);
	} finally {
		cwd.mockRestore();
	}
});
