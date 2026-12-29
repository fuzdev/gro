import { test, expect } from 'vitest';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';

import { find_genfiles } from '#lib/gen.ts';
import { create_empty_gro_config } from '#lib/gro_config.ts';
import { create_project_fs_paths } from './fs_test_helpers.ts';
import { paths } from './test_helpers.ts';

test('find_genfiles_result finds gen modules in a directory', async () => {
	const find_genfiles_result = await find_genfiles(
		await create_project_fs_paths(paths.root),
		['../docs'],
		[paths.lib],
		create_empty_gro_config()
	);
	if (!find_genfiles_result.ok) {
		throw new Error('Expected find_genfiles to succeed');
	}
	expect(find_genfiles_result.value.resolved_input_paths.length).toBeTruthy();
});

test('find_genfiles finds gen modules in a project under a dot-directory', async () => {
	const tmp = mkdtempSync(join(tmpdir(), 'gro_gen_'));
	try {
		const dir = join(tmp, '.cache/project');
		for (const file of ['src/lib/a.gen.ts', 'src/.hidden/b.gen.ts', 'src/dist/c.gen.ts']) {
			mkdirSync(dirname(join(dir, file)), { recursive: true });
			writeFileSync(join(dir, file), 'export const gen = () => "";\n');
		}
		const result = await find_genfiles(
			await create_project_fs_paths(dir),
			[join(dir, 'src')],
			[dir],
			create_empty_gro_config()
		);
		if (!result.ok) throw new Error('Expected find_genfiles to succeed');
		expect(result.value.resolved_input_files.map((f) => f.id)).toEqual([
			join(dir, 'src/lib/a.gen.ts')
		]);
	} finally {
		rmSync(tmp, { recursive: true, force: true });
	}
});

test('find_genfiles finds gen modules outside the root under a dot-directory', async () => {
	const tmp = mkdtempSync(join(tmpdir(), 'gro_gen_'));
	try {
		const root = join(tmp, 'project');
		const other = join(tmp, '.cache/other');
		mkdirSync(root, { recursive: true });
		for (const file of ['src/lib/a.gen.ts', 'src/.hidden/b.gen.ts']) {
			mkdirSync(dirname(join(other, file)), { recursive: true });
			writeFileSync(join(other, file), 'export const gen = () => "";\n');
		}
		const result = await find_genfiles(
			await create_project_fs_paths(root),
			[join(other, 'src')],
			[root],
			create_empty_gro_config()
		);
		if (!result.ok) throw new Error('Expected find_genfiles to succeed');
		expect(result.value.resolved_input_files.map((f) => f.id)).toEqual([
			join(other, 'src/lib/a.gen.ts')
		]);
	} finally {
		rmSync(tmp, { recursive: true, force: true });
	}
});

test('find_genfiles filters relative to the root, whichever directory it searches', async () => {
	const dir = mkdtempSync(join(tmpdir(), 'gro_gen_'));
	try {
		for (const file of ['src/lib/a.gen.ts', 'src/lib/fixtures/b.gen.ts', 'src/test/c.gen.ts']) {
			mkdirSync(dirname(join(dir, file)), { recursive: true });
			writeFileSync(join(dir, file), 'export const gen = () => "";\n');
		}
		const config = create_empty_gro_config();
		config.search_filters = [
			(p) => !p.startsWith('src/lib/fixtures'),
			(p) => !/^src\/(test|spec)\//.test(p) // a root-anchored regexp
		];
		for (const input of ['src', 'src/lib']) {
			const result = await find_genfiles(
				await create_project_fs_paths(dir),
				[join(dir, input)],
				[dir],
				config
			);
			if (!result.ok) throw new Error('Expected find_genfiles to succeed');
			expect(result.value.resolved_input_files.map((f) => f.id)).toEqual([
				join(dir, 'src/lib/a.gen.ts')
			]);
		}
	} finally {
		rmSync(dir, { recursive: true, force: true });
	}
});

test('find_genfiles in a project under a `.gen.` directory finds only genfiles', async () => {
	const tmp = mkdtempSync(join(tmpdir(), 'gro_gen_'));
	try {
		const dir = join(tmp, 'my.gen.x/proj');
		for (const file of ['src/lib/a.gen.ts', 'src/lib/b.ts']) {
			mkdirSync(dirname(join(dir, file)), { recursive: true });
			writeFileSync(join(dir, file), 'export const gen = () => "";\n');
		}
		const result = await find_genfiles(
			await create_project_fs_paths(dir),
			[join(dir, 'src')],
			[dir],
			create_empty_gro_config()
		);
		if (!result.ok) throw new Error('Expected find_genfiles to succeed');
		expect(result.value.resolved_input_files.map((f) => f.id)).toEqual([
			join(dir, 'src/lib/a.gen.ts')
		]);
	} finally {
		rmSync(tmp, { recursive: true, force: true });
	}
});

test('find_genfiles takes an input path as it is, trying no other name', async () => {
	const dir = mkdtempSync(join(tmpdir(), 'gro_gen_'));
	try {
		mkdirSync(join(dir, 'src/foo'), { recursive: true });
		for (const file of ['src/foo/a.gen.ts', 'src/foo.gen.', 'src/bar.gen.']) {
			writeFileSync(join(dir, file), 'export const gen = () => "";\n');
		}
		const fs_paths = await create_project_fs_paths(dir);
		const config = create_empty_gro_config();
		const found = await find_genfiles(fs_paths, [join(dir, 'src/foo')], [dir], config);
		if (!found.ok) throw new Error('Expected find_genfiles to succeed');
		expect(found.value.resolved_input_files.map((f) => f.id)).toEqual([
			join(dir, 'src/foo/a.gen.ts')
		]);
		const missing = await find_genfiles(fs_paths, ['src/bar'], [dir], config);
		if (missing.ok) throw new Error('Expected find_genfiles to fail');
		expect(missing.type).toBe('unmapped_input_paths');
	} finally {
		rmSync(dir, { recursive: true, force: true });
	}
});
