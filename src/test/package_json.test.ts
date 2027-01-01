import { describe, test, expect, assert, vi } from 'vitest';
import { stripVTControlCharacters } from 'node:util';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import * as s from '@fuzdev/fuz_schema/schema.ts';
import { PackageJson, PackageJsonExports } from '@fuzdev/fuz_util/package_json.ts';

import {
	PACKAGE_JSON_EMPTY,
	package_json_has_dependency,
	package_json_load,
	package_json_parse_repo_url,
	package_json_serialize,
	package_json_sync,
	package_json_to_exports,
	package_json_update
} from '#lib/package_json.ts';
import { is_fs_error } from '#lib/fs_error.ts';
import { is_task_error, TaskError } from '#lib/task_error.ts';
import {
	create_fs_sandbox,
	create_project_fs_paths,
	remove_fs_sandbox
} from './fs_test_helpers.ts';
import { create_mock_fs_dir, create_mock_project_fs_paths, mock_tree } from './fs_mocks.ts';

// this repo's own `package.json`
const repo_fs_paths = await create_project_fs_paths(process.cwd());

test('package_json_load', async () => {
	const package_json = await package_json_load(repo_fs_paths);
	assert.strictEqual(package_json.name, '@fuzdev/gro');
	s.parse_or_throw(PackageJson, package_json);
	// `gro sync` writes the repo's own file, so it round-trips
	assert.strictEqual(
		await package_json_serialize(package_json),
		readFileSync('package.json', 'utf8')
	);
});

test('package_json_load with cache', async () => {
	const cache = {};
	const package_json1 = await package_json_load(repo_fs_paths, undefined, cache);
	expect(package_json1).toBeTruthy();
	expect(Object.keys(cache).length).toBe(1);
	const package_json2 = await package_json_load(repo_fs_paths, undefined, cache);
	expect(Object.keys(cache).length).toBe(1);
	expect(package_json1).toBe(package_json2);
});

test('package_json_load reads `dir` relative to the project', async () => {
	const project = create_mock_fs_dir('/project');
	mock_tree(project, { 'sub/package.json': '{"name": "a", "version": "1.0.0"}' });
	const package_json = await package_json_load(create_mock_project_fs_paths(project), 'sub');
	assert.deepEqual(package_json, { name: 'a', version: '1.0.0' });
});

test('package_json_load returns the empty package.json when it is missing', async () => {
	const project = create_mock_fs_dir('/project');
	mock_tree(project, {});
	const package_json = await package_json_load(create_mock_project_fs_paths(project));
	assert.strictEqual(package_json, PACKAGE_JSON_EMPTY);
});

test('package_json_update writes the package.json in `dir`', async () => {
	const project = create_mock_fs_dir('/project');
	mock_tree(project, { 'sub/package.json': '{"name": "a", "version": "1.0.0"}' });
	project.write.mockResolvedValue(undefined);
	const updated = await package_json_update(
		create_mock_project_fs_paths(project),
		(package_json) => ({ ...package_json, version: '2.0.0' }),
		'sub'
	);
	assert.ok(updated.changed);
	assert.strictEqual(project.write.mock.calls.length, 1);
	const [path, contents] = project.write.mock.calls[0]!;
	assert.strictEqual(path, 'sub/package.json');
	assert.strictEqual(contents, '{\n  "name": "a",\n  "version": "2.0.0"\n}\n');
});

test('package_json_update writes nothing when the contents are unchanged', async () => {
	const project = create_mock_fs_dir('/project');
	mock_tree(project, { 'package.json': '{\n  "name": "a",\n  "version": "1.0.0"\n}\n' });
	const updated = await package_json_update(create_mock_project_fs_paths(project), (p) => p);
	assert.ok(!updated.changed);
	assert.strictEqual(project.write.mock.calls.length, 0);
});

describe('package_json_sync', () => {
	const write_library = (
		root: string,
		devDependencies: Record<string, string> = { '@sveltejs/kit': '2', '@sveltejs/package': '2' }
	): void => {
		mkdirSync(join(root, 'src/lib/internal'), { recursive: true });
		writeFileSync(join(root, 'src/lib/a.ts'), '');
		writeFileSync(join(root, 'src/lib/B.svelte'), '');
		writeFileSync(join(root, 'src/lib/internal/c.ts'), '');
		writeFileSync(
			join(root, 'package.json'),
			JSON.stringify({
				name: 'lib',
				version: '1.0.0',
				devDependencies
			})
		);
	};

	test('writes the exports of the lib directory beneath the project', async () => {
		const sandbox = await create_fs_sandbox();
		try {
			write_library(sandbox.root);
			const fs_paths = await create_project_fs_paths(sandbox.root);
			const { changed, exports_changed } = await package_json_sync(fs_paths, (p) => p);
			assert.ok(changed);
			assert.ok(exports_changed);
			const written = JSON.parse(readFileSync(join(sandbox.root, 'package.json'), 'utf8'));
			assert.deepEqual(Object.keys(written.exports), [
				'./package.json',
				'./internal/*',
				'./*.js',
				'./*.ts',
				'./*.svelte'
			]);
			// synced, so a second run changes nothing
			const again = await package_json_sync(fs_paths, (p) => p);
			assert.ok(!again.changed);
			assert.ok(!again.exports_changed);
		} finally {
			remove_fs_sandbox(sandbox);
		}
	});

	test('with `write` false reports a change without writing', async () => {
		const sandbox = await create_fs_sandbox();
		try {
			write_library(sandbox.root);
			const before = readFileSync(join(sandbox.root, 'package.json'), 'utf8');
			const fs_paths = await create_project_fs_paths(sandbox.root);
			const { changed, exports_changed } = await package_json_sync(fs_paths, (p) => p, false);
			assert.ok(changed);
			assert.ok(exports_changed);
			assert.strictEqual(readFileSync(join(sandbox.root, 'package.json'), 'utf8'), before);
		} finally {
			remove_fs_sandbox(sandbox);
		}
	});

	test('leaves the exports of a project that is not a library', async () => {
		const sandbox = await create_fs_sandbox();
		try {
			write_library(sandbox.root, { '@sveltejs/kit': '2' });
			const fs_paths = await create_project_fs_paths(sandbox.root);
			const { changed, exports_changed } = await package_json_sync(fs_paths, (p) => ({
				...p,
				description: 'mapped'
			}));
			assert.ok(changed);
			assert.ok(!exports_changed);
			const written = JSON.parse(readFileSync(join(sandbox.root, 'package.json'), 'utf8'));
			assert.strictEqual(written.exports, undefined);
			assert.strictEqual(written.description, 'mapped');
		} finally {
			remove_fs_sandbox(sandbox);
		}
	});

	test('reports a change of formatting alone as one that leaves the exports', async () => {
		const project = create_mock_fs_dir('/project');
		// `exports` as the sync writes them, the file indented with tabs
		const exports = { './package.json': './package.json' };
		mock_tree(project, {
			'package.json': JSON.stringify({ name: 'a', version: '1.0.0', exports }, null, '\t') + '\n'
		});
		const { changed, exports_changed } = await package_json_sync(
			create_mock_project_fs_paths(project),
			(p) => p,
			false
		);
		assert.ok(changed);
		assert.ok(!exports_changed);
		assert.strictEqual(project.write.mock.calls.length, 0);
	});

	test('reports the removal of an empty `exports` as a change of the exports', async () => {
		const project = create_mock_fs_dir('/project');
		// the schema reads `{}` as no `exports`, so the sync drops the key
		mock_tree(project, {
			'package.json': '{\n  "name": "a",\n  "version": "1.0.0",\n  "exports": {}\n}\n'
		});
		project.write.mockResolvedValue(undefined);
		const { changed, exports_changed } = await package_json_sync(
			create_mock_project_fs_paths(project),
			(p) => p
		);
		assert.ok(changed);
		assert.ok(exports_changed);
		assert.strictEqual(
			project.write.mock.calls[0]![1],
			'{\n  "name": "a",\n  "version": "1.0.0"\n}\n'
		);
	});

	test("parses the mapper's result, so an empty `exports` it returns is none", async () => {
		const project = create_mock_fs_dir('/project');
		mock_tree(project, { 'package.json': '{"name":"x","exports":{}}' });
		const { package_json, changed, exports_changed } = await package_json_sync(
			create_mock_project_fs_paths(project),
			(p) => ({ ...p, exports: {} }),
			false
		);
		assert.ok(package_json);
		assert.strictEqual(package_json.exports, undefined);
		assert.ok(changed);
		assert.ok(exports_changed);
		assert.strictEqual(project.write.mock.calls.length, 0);
	});
});

describe('a package.json that is malformed or fails the schema', () => {
	const to_error = async (run: () => Promise<unknown>): Promise<TaskError> => {
		try {
			await run();
		} catch (error) {
			assert(error instanceof TaskError);
			return error;
		}
		assert.fail('expected a TaskError');
	};

	test('`package_json_update` refuses invalid JSON, naming the file', async () => {
		const project = create_mock_fs_dir('/project');
		mock_tree(project, { 'sub/package.json': '{"name": "a",' });
		const error = await to_error(() =>
			package_json_update(create_mock_project_fs_paths(project), (p) => p, 'sub')
		);
		assert.match(
			stripVTControlCharacters(error.message),
			/^\.\/sub\/package\.json isn't valid JSON: \S/
		);
		assert(error.cause instanceof SyntaxError);
		assert.strictEqual(project.write.mock.calls.length, 0);
	});

	test('`package_json_update` refuses JSON failing the schema before mapping it', async () => {
		const project = create_mock_fs_dir('/project');
		mock_tree(project, { 'package.json': '{"version": 1}' });
		const update = vi.fn((p: PackageJson) => p);
		const error = await to_error(() =>
			package_json_update(create_mock_project_fs_paths(project), update)
		);
		assert.strictEqual(
			stripVTControlCharacters(error.message),
			'./package.json fails the package.json schema:\n' +
				'name: expected string, received undefined\n' +
				'version: expected string, received number'
		);
		assert(error.cause instanceof s.SchemaError);
		assert.strictEqual(update.mock.calls.length, 0);
	});

	test('`package_json_sync` refuses both, writing nothing', async () => {
		for (const contents of ['not json', '[]']) {
			const project = create_mock_fs_dir('/project');
			mock_tree(project, { 'package.json': contents });
			const error = await to_error(() =>
				package_json_sync(create_mock_project_fs_paths(project), (p) => p)
			);
			assert.include(stripVTControlCharacters(error.message), './package.json ');
			assert.strictEqual(project.write.mock.calls.length, 0);
		}
	});

	test("`package_json_sync` refuses a mapper's result failing the schema as the config's, writing nothing", async () => {
		const project = create_mock_fs_dir('/project');
		mock_tree(project, { 'package.json': '{"name": "a", "version": "1.0.0"}' });
		const error = await to_error(() =>
			package_json_sync(create_mock_project_fs_paths(project), (p) => ({ ...p, name: 1 }) as any)
		);
		assert.strictEqual(
			error.message,
			"the config's `map_package_json` returned a package.json that fails the package.json schema:\n" +
				'name: expected string, received number'
		);
		assert(error.cause instanceof s.SchemaError);
		assert.strictEqual(project.write.mock.calls.length, 0);
	});

	test('`package_json_load` with `parse` refuses one failing the schema, naming the file', async () => {
		const project = create_mock_fs_dir('/project');
		mock_tree(project, { 'sub/package.json': '{"name": 1}' });
		const error = await to_error(() =>
			package_json_load(create_mock_project_fs_paths(project), 'sub')
		);
		assert.strictEqual(
			stripVTControlCharacters(error.message),
			'./sub/package.json fails the package.json schema:\nname: expected string, received number'
		);
	});

	test('`package_json_load` reads one that begins with a byte-order mark, as npm does', async () => {
		const project = create_mock_fs_dir('/project');
		mock_tree(project, { 'package.json': '\ufeff{"name": "a", "version": "1.0.0"}' });
		const package_json = await package_json_load(create_mock_project_fs_paths(project));
		assert.strictEqual(package_json.name, 'a');
	});

	test('`package_json_load` with `parse` refuses invalid JSON, naming the file', async () => {
		const project = create_mock_fs_dir('/project');
		mock_tree(project, { 'sub/package.json': '{' });
		const error = await to_error(() =>
			package_json_load(create_mock_project_fs_paths(project), 'sub')
		);
		assert.ok(is_task_error(error));
		assert.match(
			stripVTControlCharacters(error.message),
			/^\.\/sub\/package\.json isn't valid JSON: /
		);
	});

	test('`package_json_load` with `parse` refuses one that is there but unreadable', async () => {
		const project = create_mock_fs_dir('/project');
		mock_tree(project, { 'package.json/x': '' });
		let error: unknown;
		try {
			await package_json_load(create_mock_project_fs_paths(project));
		} catch (e) {
			error = e;
		}
		assert.ok(is_fs_error(error) && error.kind !== 'not_found', String(error));
	});

	test('`package_json_load` without `parse` refuses invalid JSON and JSON holding no object', async () => {
		for (const [contents, why] of [
			['{', "isn't valid JSON: "],
			['null', 'holds no object'],
			['1', 'holds no object'],
			['[]', 'holds no object']
		] as const) {
			const project = create_mock_fs_dir('/project');
			mock_tree(project, { 'sub/package.json': contents });
			const error = await to_error(() =>
				package_json_load(create_mock_project_fs_paths(project), 'sub', undefined, false)
			);
			assert.ok(is_task_error(error), contents);
			assert.include(stripVTControlCharacters(error.message), `./sub/package.json ${why}`);
		}
	});
});

test('package_json_serialize', async () => {
	assert.strictEqual(
		await package_json_serialize({ name: 'abc', version: '123' }),
		'{\n  "name": "abc",\n  "version": "123"\n}\n'
	);
});

test('package_json_serialize fails with bad data', async () => {
	let err;
	try {
		await package_json_serialize({ version: '123' } as any);
	} catch (_err) {
		err = _err;
	}
	expect(err).toBeTruthy();
});

test('package_json_serialize lists every issue under a header', async () => {
	let err;
	try {
		await package_json_serialize({ name: 1, dependencies: { x: 2, 'a.b': 3 } } as any);
	} catch (_err) {
		err = _err;
	}
	assert(err instanceof Error);
	assert.strictEqual(
		stripVTControlCharacters(err.message),
		'Failed to parse package.json:\n' +
			'\n\tname: expected string, received number\n' +
			'\n\tdependencies.x: expected string, received number\n' +
			'\n\tdependencies."a.b": expected string, received number\n'
	);
});

describe('package_json_to_exports', () => {
	// it doesn't validate its output, so every branch's shape is checked here
	test('emits exports the schema accepts', () => {
		const exports = package_json_to_exports([
			'index.ts',
			'a.ts',
			'b.js',
			'C.svelte',
			'd.json',
			'e.css',
			'internal/f.ts'
		]);
		assert(exports && typeof exports === 'object');
		assert.deepEqual(Object.keys(exports).sort(), [
			'.',
			'./*.css',
			'./*.js',
			'./*.json',
			'./*.svelte',
			'./*.ts',
			'./internal/*',
			'./package.json'
		]);
		assert.ok(s.parse(PackageJsonExports, exports).ok);
	});

	test('emits wildcard exports for js paths', () => {
		expect(package_json_to_exports(['a/b.ts'])).toEqual({
			'./package.json': './package.json',
			'./*.js': {
				default: './dist/src/*.js',
				types: './dist/types/*.d.ts'
			},
			'./*.ts': {
				default: './dist/src/*.js',
				types: './dist/types/*.d.ts'
			}
		});
	});

	// the internal/ convention: each internal directory (any depth) emits a
	// null blocker, and internal files don't count toward the wildcard flags
	// (the internal-only .svelte file adds no ./*.svelte wildcard)
	test('blocks internal dirs and excludes their files from the wildcard flags', () => {
		expect(
			package_json_to_exports([
				'a/b.ts',
				'internal/c.ts',
				'internal/D.svelte',
				'domain/internal/e.ts',
				'internal', // a file named internal is public
				'x/internal', // nested or not
				'internal.ts' // dotted names don't match the dir convention
			])
		).toEqual({
			'./package.json': './package.json',
			'./domain/internal/*': null,
			'./internal/*': null,
			'./*.js': {
				default: './dist/src/*.js',
				types: './dist/types/*.d.ts'
			},
			'./*.ts': {
				default: './dist/src/*.js',
				types: './dist/types/*.d.ts'
			}
		});
	});

	test('collapses nested internal dirs to the outermost blocker, which covers them', () => {
		expect(package_json_to_exports(['a/b.ts', 'internal/x/internal/y.ts'])).toEqual({
			'./package.json': './package.json',
			'./internal/*': null,
			'./*.js': {
				default: './dist/src/*.js',
				types: './dist/types/*.d.ts'
			},
			'./*.ts': {
				default: './dist/src/*.js',
				types: './dist/types/*.d.ts'
			}
		});
	});

	test('emits blockers but no wildcards for an internal-only library', () => {
		expect(package_json_to_exports(['internal/a.ts', 'domain/internal/B.svelte'])).toEqual({
			'./package.json': './package.json',
			'./domain/internal/*': null,
			'./internal/*': null
		});
	});

	test('emits the index export and per-type wildcards', () => {
		expect(package_json_to_exports(['*.svelte', '*.ts', '*.json', 'index.ts'])).toEqual({
			'.': {
				default: './dist/src/index.js',
				types: './dist/types/index.d.ts'
			},
			'./package.json': './package.json',
			'./*.json': {
				default: './dist/src/*.json',
				types: './dist/types/*.json'
			},
			'./*.svelte': {
				svelte: './dist/src/*.svelte',
				default: './dist/src/*.svelte',
				types: './dist/types/*.d.svelte.ts'
			},
			'./*.js': {
				default: './dist/src/*.js',
				types: './dist/types/*.d.ts'
			},
			'./*.ts': {
				default: './dist/src/*.js',
				types: './dist/types/*.d.ts'
			}
		});
	});
});

test('package_json_parse_repo_url', async () => {
	const parsed = package_json_parse_repo_url(await package_json_load(repo_fs_paths));
	expect(parsed?.owner).toBe('fuzdev');
	expect(parsed?.repo).toBe('gro');
});

describe('package_json_parse_repo_url over the forms of a url', () => {
	const cases: Array<[url: string, expected: { owner: string; repo: string } | undefined]> = [
		['https://github.com/o/r', { owner: 'o', repo: 'r' }],
		['https://github.com/o/r/', { owner: 'o', repo: 'r' }],
		['https://github.com/o/r.git', { owner: 'o', repo: 'r' }],
		['https://github.com/o/r.js', { owner: 'o', repo: 'r.js' }],
		['https://www.github.com/o/r', { owner: 'o', repo: 'r' }],
		['git+https://github.com/o/r.git', { owner: 'o', repo: 'r' }],
		['git+ssh://git@github.com/o/r.git', { owner: 'o', repo: 'r' }],
		['git://github.com/o/r.git', { owner: 'o', repo: 'r' }],
		['https://github.com/o/r/tree/main/packages/x', { owner: 'o', repo: 'r' }],
		['https://github.com/o/r#readme', { owner: 'o', repo: 'r' }],
		['https://github.com/o/r.git#main', { owner: 'o', repo: 'r' }],
		['https://github.com/o', undefined],
		['git@github.com/o/r.git', { owner: 'o', repo: 'r' }],
		['https://notgithub.com/o/r', undefined],
		['https://evil.com/@github.com/o/r', undefined],
		['https://githubxcom/o/r', undefined],
		['https://example.com/github.com/o/r', undefined]
	];
	test.each(cases)('%s', (url, expected) => {
		expect(package_json_parse_repo_url({ name: 'a', repository: url })).toEqual(expected);
	});
});

test('`PackageJsonExports` parses simple string exports', () => {
	const exports = {
		'.': './index.js',
		'./lib': './lib/index.js'
	};
	const parsed = s.parse(PackageJsonExports, exports);
	assert.ok(parsed.ok);
	expect(exports).toEqual(parsed.value);
});

test('`PackageJsonExports` parses null exports', () => {
	const exports = {
		'.': './index.js',
		'./internal/*': null
	};
	const parsed = s.parse(PackageJsonExports, exports);
	assert.ok(parsed.ok);
	expect(exports).toEqual(parsed.value);
});

test('`PackageJsonExports` parses basic conditional exports', () => {
	const exports = {
		'.': {
			import: './index.mjs',
			require: './index.cjs',
			default: './index.js'
		}
	};
	const parsed = s.parse(PackageJsonExports, exports);
	assert.ok(parsed.ok);
	expect(exports).toEqual(parsed.value);
});

test('`PackageJsonExports` parses nested conditional exports', () => {
	const exports = {
		'./feature': {
			node: {
				import: './feature-node.mjs',
				require: './feature-node.cjs'
			},
			default: './feature.mjs'
		}
	};
	const parsed = s.parse(PackageJsonExports, exports);
	assert.ok(parsed.ok);
	expect(exports).toEqual(parsed.value);
});

test('`PackageJsonExports` parses deeply nested conditional exports', () => {
	const exports = {
		'./advanced': {
			node: {
				development: {
					import: './dev-node.mjs',
					require: './dev-node.cjs'
				},
				production: {
					import: './prod-node.mjs',
					require: './prod-node.cjs'
				}
			},
			default: './feature.mjs'
		}
	};
	const parsed = s.parse(PackageJsonExports, exports);
	assert.ok(parsed.ok);
	expect(exports).toEqual(parsed.value);
});

test('`PackageJsonExports` parses mixed exports types', () => {
	const exports = {
		'.': './index.js',
		'./lib': {
			node: './lib/node.js',
			default: './lib/index.js'
		},
		'./feature/*': null,
		'./advanced': {
			node: {
				import: './advanced-node.mjs',
				require: './advanced-node.cjs'
			}
		}
	};
	const parsed = s.parse(PackageJsonExports, exports);
	assert.ok(parsed.ok);
	expect(exports).toEqual(parsed.value);
});

test('rejects invalid exports', () => {
	const invalid_exports = [
		{
			'.': true // boolean is not a valid export value
		},
		{
			'.': ['/path'] // array is not a valid export value
		},
		{
			'.': {
				default: true // boolean is not a valid export value in conditions
			}
		},
		{
			'.': {
				node: {
					import: ['/path'] // array is not a valid nested export value
				}
			}
		}
	];

	for (const invalid_export of invalid_exports) {
		const parsed = s.parse(PackageJsonExports, invalid_export);
		expect(parsed.ok).toBe(false);
	}
});

describe('package_json_has_dependency', () => {
	const package_json: PackageJson = {
		name: 'a',
		version: '0',
		dependencies: { dep: '1' },
		devDependencies: { dev_dep: '1' },
		peerDependencies: { peer_dep: '1' }
	};

	test('finds deps and dev deps', () => {
		expect(package_json_has_dependency('dep', package_json)).toBe(true);
		expect(package_json_has_dependency('dev_dep', package_json)).toBe(true);
		expect(package_json_has_dependency('missing', package_json)).toBe(false);
	});

	test('finds a dep whose spec is empty, any version to npm', () => {
		const any_version: PackageJson = { name: 'a', dependencies: { dep: '' } };
		expect(package_json_has_dependency('dep', any_version)).toBe(true);
	});

	test("finds no dep named like an object's own members", () => {
		expect(package_json_has_dependency('constructor', package_json)).toBe(false);
	});

	test('does not count peer deps', () => {
		expect(package_json_has_dependency('peer_dep', package_json)).toBe(false);
	});
});
