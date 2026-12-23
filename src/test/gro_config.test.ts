import { test, expect, assert } from 'vitest';
import { stripVTControlCharacters } from 'node:util';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { hash_blake3 } from '@fuzdev/fuz_util/hash_blake3.ts';
import { json_stringify_deterministic } from '@fuzdev/fuz_util/json.ts';

import {
	type GroConfig,
	SEARCH_EXCLUDER_DEFAULT,
	EMPTY_BUILD_CACHE_CONFIG_HASH,
	cook_gro_config,
	create_empty_gro_config,
	load_gro_config
} from '#lib/gro_config.ts';
import { fs } from '#lib/fs.ts';
import { create_fs_paths } from '#lib/fs_paths.ts';
import { import_module_node } from '#lib/internal/node_import_module.ts';
import { create_project_fs_paths, to_fs_paths_options } from './fs_test_helpers.ts';
import { paths } from './test_helpers.ts';
import { is_task_error } from '#lib/task_error.ts';

test('load_gro_config', async () => {
	const config = await load_gro_config(
		create_fs_paths(fs, to_fs_paths_options()),
		import_module_node
	);
	expect(config).toBeTruthy();
	expect(config.plugins).toBeDefined();
	expect('task_root_dirs' in config).toBe(false);
});

test('SEARCH_EXCLUDER_DEFAULT', () => {
	const assert_includes = (path: string, exclude: boolean) => {
		const b = (v: boolean) => (exclude ? !v : v);
		expect(b(SEARCH_EXCLUDER_DEFAULT.test(`a/${path}/c`))).toBeTruthy();
		expect(b(SEARCH_EXCLUDER_DEFAULT.test(`a/${path}/c/d.js`))).toBeTruthy();
		expect(b(SEARCH_EXCLUDER_DEFAULT.test(`a/${path}/c/d.e.js`))).toBeTruthy();
		expect(b(SEARCH_EXCLUDER_DEFAULT.test(`a/${path}/`))).toBeTruthy();
		expect(b(SEARCH_EXCLUDER_DEFAULT.test(`a/${path}`))).toBeTruthy();
		expect(b(SEARCH_EXCLUDER_DEFAULT.test(`/a/${path}/c`))).toBeTruthy();
		expect(b(SEARCH_EXCLUDER_DEFAULT.test(`/a/${path}/c/d.js`))).toBeTruthy();
		expect(b(SEARCH_EXCLUDER_DEFAULT.test(`/a/${path}/c/d.e.js`))).toBeTruthy();
		expect(b(SEARCH_EXCLUDER_DEFAULT.test(`/a/${path}/`))).toBeTruthy();
		expect(b(SEARCH_EXCLUDER_DEFAULT.test(`/a/${path}`))).toBeTruthy();
		expect(b(SEARCH_EXCLUDER_DEFAULT.test(`/${path}/a`))).toBeTruthy();
		expect(b(SEARCH_EXCLUDER_DEFAULT.test(`/${path}/a/b.js`))).toBeTruthy();
		expect(b(SEARCH_EXCLUDER_DEFAULT.test(`/${path}/a/b.e.js`))).toBeTruthy();
		expect(b(SEARCH_EXCLUDER_DEFAULT.test(`/${path}/`))).toBeTruthy();
		expect(b(SEARCH_EXCLUDER_DEFAULT.test(`/${path}`))).toBeTruthy();
		expect(b(SEARCH_EXCLUDER_DEFAULT.test(`./${path}/a`))).toBeTruthy();
		expect(b(SEARCH_EXCLUDER_DEFAULT.test(`./${path}/a/b.js`))).toBeTruthy();
		expect(b(SEARCH_EXCLUDER_DEFAULT.test(`./${path}/a/b.c.js`))).toBeTruthy();
		expect(b(SEARCH_EXCLUDER_DEFAULT.test(`./${path}/`))).toBeTruthy();
		expect(b(SEARCH_EXCLUDER_DEFAULT.test(`./${path}`))).toBeTruthy();
		expect(b(SEARCH_EXCLUDER_DEFAULT.test(`${path}/a`))).toBeTruthy();
		expect(b(SEARCH_EXCLUDER_DEFAULT.test(`${path}/a/b.js`))).toBeTruthy();
		expect(b(SEARCH_EXCLUDER_DEFAULT.test(`${path}/a/b.c.js`))).toBeTruthy();
		expect(b(SEARCH_EXCLUDER_DEFAULT.test(`${path}/`))).toBeTruthy();
		expect(b(SEARCH_EXCLUDER_DEFAULT.test(path))).toBeTruthy();
	};

	assert_includes('node_modules', false);
	assert_includes('dist', false);
	assert_includes('build', false);
	assert_includes('.git', false);
	assert_includes('.gro', false);
	assert_includes('.svelte-kit', false);
	assert_includes('a', true);
	assert_includes('test', true);
	assert_includes('testing', true);
	assert_includes('benchmark', true);
	assert_includes('benchmarks', true);
	assert_includes('nodemodules', true);
	assert_includes('src/lib/dist_helpers.ts', true);
	assert_includes('gro/dist', false);
	assert_includes('node_modules/@someuser/gro/dist', false);
	assert_includes('Ebuild', true);
	assert_includes('buildE', true);
	assert_includes('grobuild', true);
	assert_includes('distE', true);
	assert_includes('Edist', true);
	assert_includes('grodist', true);
});

test('EMPTY_BUILD_CACHE_CONFIG_HASH matches hash of empty string', () => {
	const computed_hash = hash_blake3('');
	expect(EMPTY_BUILD_CACHE_CONFIG_HASH).toBe(computed_hash);
});

test('create_empty_gro_config watches the relative `src/`, which cooking resolves against the root', () => {
	const empty = create_empty_gro_config();
	assert.strictEqual(empty.watch.dir, 'src/');
	// a root apart from the working directory, so a cook that reads the process fails
	const root = '/gro_config_test/project';
	assert.strictEqual(cook_gro_config(empty, root).watch.dir, root + '/src');
	assert.strictEqual(cook_gro_config({}, root).watch.dir, root + '/src');
});

test('cook_gro_config defaults each `watch` field and resolves a relative `dir`', () => {
	const defaults = cook_gro_config({}, paths.root);
	expect(defaults.watch).toEqual({ dir: resolve(paths.source), filter: null });

	const filter = (path: string) => !path.endsWith('.md');
	const with_filter = cook_gro_config({ watch: { filter } }, paths.root);
	expect(with_filter.watch).toEqual({ dir: resolve(paths.source), filter });

	const with_dir = cook_gro_config({ watch: { dir: 'lib/' } }, paths.root);
	expect(with_dir.watch).toEqual({ dir: resolve('lib'), filter: null });
});

test('cook_gro_config hashes `build_cache_config` as deterministic JSON, its result without the raw value', async () => {
	const expected = hash_blake3(json_stringify_deterministic({ a: '1', m: '2', z: '3' }));
	for (const build_cache_config of [
		{ z: '3', a: '1', m: '2' },
		{ a: '1', m: '2', z: '3' }
	]) {
		const cooked = cook_gro_config({ build_cache_config }, paths.root);
		expect(await cooked.load_build_cache_config_hash()).toBe(expected);
		expect('build_cache_config' in cooked).toBe(false);
	}
});

test("cook_gro_config leaves the caller's config alone, so it can be frozen and cooked again", async () => {
	const expected = hash_blake3(json_stringify_deterministic({ a: '1' }));
	const raw = { build_cache_config: { a: '1' } };
	for (const config of [raw, raw, Object.freeze({ ...raw })]) {
		const cooked = cook_gro_config(config, paths.root);
		expect(await cooked.load_build_cache_config_hash()).toBe(expected);
	}
	expect(raw).toEqual({ build_cache_config: { a: '1' } });
});

test('cook_gro_config keeps the hash of a known `build_cache_config` byte for byte', async () => {
	// the key stored in `.gro/build.json`, so a change here invalidates every existing cache
	const cooked = cook_gro_config(
		{
			build_cache_config: {
				target: 'x86_64-unknown-linux-musl',
				features: ['a', 'b'],
				spine: true
			}
		},
		paths.root
	);
	expect(await cooked.load_build_cache_config_hash()).toBe(
		'74dea89551f075188e60bf2c51a36e949de0e4c5bde5e7ad456fad12d41dd07d'
	);
});

test('cook_gro_config hashes what a `build_cache_config` function resolves to', async () => {
	const cooked = cook_gro_config(
		{
			build_cache_config: async () => ({ feature_flag: true })
		},
		paths.root
	);
	expect(await cooked.load_build_cache_config_hash()).toBe(
		hash_blake3(json_stringify_deterministic({ feature_flag: true }))
	);
});

test('cook_gro_config neither calls a `build_cache_config` function nor reads an object', async () => {
	let calls = 0;
	const fn_config = cook_gro_config(
		{
			build_cache_config: () => {
				calls++;
				throw Error('refused');
			}
		},
		paths.root
	);
	let reads = 0;
	const obj_config = cook_gro_config(
		{
			build_cache_config: {
				get value() {
					reads++;
					return 'read';
				}
			}
		},
		paths.root
	);
	expect(calls).toBe(0);
	expect(reads).toBe(0);

	// the failure surfaces only where the hash loads
	await expect(fn_config.load_build_cache_config_hash()).rejects.toThrow('refused');
	expect(calls).toBe(1);
	expect(await obj_config.load_build_cache_config_hash()).toBe(
		hash_blake3(json_stringify_deterministic({ value: 'read' }))
	);
	expect(reads).toBe(1);
});

test('`load_build_cache_config_hash` calls the function once across awaits', async () => {
	let calls = 0;
	const cooked = cook_gro_config(
		{
			build_cache_config: async () => {
				calls++;
				await Promise.resolve();
				return { call: calls };
			}
		},
		paths.root
	);
	const [first, second] = await Promise.all([
		cooked.load_build_cache_config_hash(),
		cooked.load_build_cache_config_hash()
	]);
	const third = await cooked.load_build_cache_config_hash();
	expect(calls).toBe(1);
	expect(first).toBe(hash_blake3(json_stringify_deterministic({ call: 1 })));
	expect(second).toBe(first);
	expect(third).toBe(first);
});

test('`load_build_cache_config_hash` keeps a rejection, calling the function once', async () => {
	let calls = 0;
	const cooked = cook_gro_config(
		{
			build_cache_config: () => {
				calls++;
				throw Error('refused');
			}
		},
		paths.root
	);
	await expect(cooked.load_build_cache_config_hash()).rejects.toThrow('refused');
	await expect(cooked.load_build_cache_config_hash()).rejects.toThrow('refused');
	expect(calls).toBe(1);
});

test('cook_gro_config without `build_cache_config` has the empty hash', async () => {
	const cooked = cook_gro_config({}, paths.root);
	expect(await cooked.load_build_cache_config_hash()).toBe(EMPTY_BUILD_CACHE_CONFIG_HASH);
	expect(await create_empty_gro_config().load_build_cache_config_hash()).toBe(
		EMPTY_BUILD_CACHE_CONFIG_HASH
	);
});

test('load_gro_config imports the config through `import_module`', async () => {
	const dir = await mkdtemp(join(tmpdir(), 'gro_load_config_'));
	try {
		await writeFile(join(dir, 'gro.config.ts'), "throw Error('read by the fake, never run');\n");
		const ids: Array<string> = [];
		const config = await load_gro_config(await create_project_fs_paths(dir), (id) => {
			ids.push(id);
			return Promise.resolve({ default: { search_filters: null } });
		});
		assert.deepEqual(ids, [join(dir, 'gro.config.ts')]);
		assert.deepEqual(config.search_filters, []);
	} finally {
		await rm(dir, { recursive: true, force: true });
	}
});

test('load_gro_config resolves `watch.dir` against the project root, with a config file or without', async () => {
	const dir = await mkdtemp(join(tmpdir(), 'gro_load_config_watch_'));
	try {
		const fs_paths = await create_project_fs_paths(dir);
		const src = fs_paths.project.path + '/src';
		const without = await load_gro_config(fs_paths, () => Promise.reject(Error('no config file')));
		assert.strictEqual(without.watch.dir, src);
		await writeFile(join(dir, 'gro.config.ts'), "throw Error('read by the fake, never run');\n");
		const declared = await load_gro_config(fs_paths, () =>
			Promise.resolve({ default: create_empty_gro_config() })
		);
		assert.strictEqual(declared.watch.dir, src);
		const created = await load_gro_config(fs_paths, () =>
			Promise.resolve({ default: (cfg: GroConfig) => cfg })
		);
		assert.strictEqual(created.watch.dir, src);
	} finally {
		await rm(dir, { recursive: true, force: true });
	}
});

test("load_gro_config names the build when the config's import misses a module in the project's own `dist/`", async () => {
	// a root a `file:` URL encodes, so the hint's `dist/` prefix is held to the encoded one
	const dir = await mkdtemp(join(tmpdir(), 'gro_config unbuilt #?%é_'));
	try {
		await writeFile(join(dir, 'gro.config.ts'), '');
		const fs_paths = await create_project_fs_paths(dir);
		// what Node's import rejects with for a module it can't find, by `code` and `url`
		const load = (fields: Record<string, unknown>): Promise<unknown> =>
			load_gro_config(fs_paths, () =>
				Promise.reject(Object.assign(new Error('not found'), fields))
			).then(
				() => null,
				(error: unknown) => error
			);
		const not_found = (path: string) => ({
			code: 'ERR_MODULE_NOT_FOUND',
			url: pathToFileURL(join(dir, path)).href
		});

		const hinted = await load(not_found('dist/lib/a b.js'));
		assert.ok(is_task_error(hinted));
		assert.include(hinted.message, '`gro.config.ts` reaches `dist/lib/a b.js`, which is missing');
		assert.include(hinted.message, '`npm run bootstrap`');
		assert.strictEqual((hinted.cause as Error).message, 'not found');

		// a missing module anywhere else, or another failure, is the error as it was
		for (const fields of [
			not_found('distx/a.js'),
			not_found('src/dist/a.js'),
			not_found('a.js'),
			{ code: 'ERR_MODULE_NOT_FOUND' },
			{ ...not_found('dist/a.js'), code: 'ERR_PACKAGE_PATH_NOT_EXPORTED' }
		]) {
			const error = await load(fields);
			assert.ok(!is_task_error(error), JSON.stringify(fields));
			assert.strictEqual((error as Error).message, 'not found');
		}

		// a value the hint can't read is rethrown as it was, never replaced by the read's failure:
		// a `url` in `dist/` no decode reads, and a `code` or `url` getter that throws
		const throwing_getter = (key: 'code' | 'url') =>
			Object.defineProperty(new Error('unreadable'), key, {
				get: () => {
					throw Error(`the ${key} getter`);
				}
			});
		for (const unreadable of [
			Object.assign(new Error('malformed'), {
				code: 'ERR_MODULE_NOT_FOUND',
				url: pathToFileURL(join(dir, 'dist')).href + '/%E0%A4.js'
			}),
			throwing_getter('code'),
			Object.assign(throwing_getter('url'), { code: 'ERR_MODULE_NOT_FOUND' })
		]) {
			const error = await load_gro_config(fs_paths, () => Promise.reject(unreadable)).then(
				() => null,
				(e: unknown) => e
			);
			assert.strictEqual(error, unreadable);
		}
	} finally {
		await rm(dir, { recursive: true });
	}
});

test('load_gro_config refuses a default export that is no config, naming the config file', async () => {
	const dir = await mkdtemp(join(tmpdir(), 'gro_load_config_invalid_'));
	try {
		await writeFile(join(dir, 'gro.config.ts'), "throw Error('read by the fake, never run');\n");
		const fs_paths = await create_project_fs_paths(dir);
		const refusal = async (module: Record<string, unknown>): Promise<string> => {
			const error = await load_gro_config(fs_paths, () => Promise.resolve(module)).then(
				() => null,
				(e: unknown) => e
			);
			assert.ok(is_task_error(error), JSON.stringify(module));
			return stripVTControlCharacters(error.message);
		};
		const cases: Array<[label: string, module: Record<string, unknown>, expected: string]> = [
			[
				'none',
				{},
				"./gro.config.ts's default export is undefined, expected a config object or a function returning one"
			],
			[
				'null',
				{ default: null },
				"./gro.config.ts's default export is null, expected a config object or a function returning one"
			],
			[
				'a string',
				{ default: 'a' },
				"./gro.config.ts's default export is a string, expected a config object or a function returning one"
			],
			[
				'an array',
				{ default: [] },
				"./gro.config.ts's default export is an array, expected a config object or a function returning one"
			],
			[
				'a function returning nothing',
				{ default: () => undefined },
				"./gro.config.ts's default export returned undefined, expected a config object"
			],
			[
				'an async function returning null',
				{ default: () => Promise.resolve(null) },
				"./gro.config.ts's default export returned null, expected a config object"
			],
			[
				'a function returning a number',
				{ default: () => 1 },
				"./gro.config.ts's default export returned a number, expected a config object"
			]
		];
		for (const [label, module, expected] of cases) {
			assert.strictEqual(await refusal(module), expected, label);
		}
		// an empty object is a config, all defaults
		const config = await load_gro_config(fs_paths, () => Promise.resolve({ default: () => ({}) }));
		assert.strictEqual(config.search_filters.length, 1);
	} finally {
		await rm(dir, { recursive: true, force: true });
	}
});
