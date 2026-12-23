import { test, expect, assert } from 'vitest';
import { resolve } from 'node:path';

import { to_gen_result, type RawGenResult } from '#lib/gen.ts';
import { is_task_error } from '#lib/task_error.ts';
import { paths } from './test_helpers.ts';

const origin_id = resolve('src/foo.gen.ts');

test('to_gen_result plain string', () => {
	expect(to_gen_result(origin_id, '/**/', paths.root)).toEqual({
		origin_id,
		files: [{ id: resolve('src/foo.ts'), content: '/**/', origin_id, format: true }]
	});
});

test('to_gen_result object with a content string', () => {
	expect(to_gen_result(origin_id, { content: '/**/' }, paths.root)).toEqual({
		origin_id,
		files: [{ id: resolve('src/foo.ts'), content: '/**/', origin_id, format: true }]
	});
});

test('to_gen_result fail with an unresolved id', () => {
	expect(() => to_gen_result('src/foo.ts', { content: '/**/' }, paths.root)).toThrow();
});

test('to_gen_result fail with a build id', () => {
	expect(() => to_gen_result(resolve('.gro/foo.js'), { content: '/**/' }, paths.root)).toThrow();
});

test('to_gen_result fail with an empty id', () => {
	expect(() => to_gen_result('', { content: '/**/' }, paths.root)).toThrow();
});

test('to_gen_result custom file name', () => {
	expect(
		to_gen_result(
			origin_id,
			{
				filename: 'fooz.ts',
				content: '/**/'
			},
			paths.root
		)
	).toEqual({
		origin_id,
		files: [{ id: resolve('src/fooz.ts'), content: '/**/', origin_id, format: true }]
	});
});

test('to_gen_result custom file name that matches the default file name', () => {
	expect(
		to_gen_result(
			origin_id,
			{
				filename: 'foo.ts',
				content: '/**/'
			},
			paths.root
		)
	).toEqual({
		origin_id,
		files: [{ id: resolve('src/foo.ts'), content: '/**/', origin_id, format: true }]
	});
});

test('to_gen_result fail when custom file name explicitly matches the origin', () => {
	expect(() => {
		to_gen_result(
			origin_id,
			{
				filename: 'foo.gen.ts',
				content: '/**/'
			},
			paths.root
		);
	}).toThrow();
});

test('to_gen_result fail when file name implicitly matches the origin', () => {
	expect(() => {
		to_gen_result(resolve('src/foo.ts'), { content: '/**/' }, paths.root);
	}).toThrow();
});

test('to_gen_result fail with an empty file name', () => {
	expect(() => to_gen_result(origin_id, { filename: '', content: '/**/' }, paths.root)).toThrow();
});

test('to_gen_result additional file name parts', () => {
	expect(to_gen_result(resolve('src/foo.bar.gen.ts'), { content: '/**/' }, paths.root)).toEqual({
		origin_id: resolve('src/foo.bar.gen.ts'),
		files: [
			{
				id: resolve('src/foo.bar.ts'),
				content: '/**/',
				origin_id: resolve('src/foo.bar.gen.ts'),
				format: true
			}
		]
	});
});

test('to_gen_result js', () => {
	expect(
		to_gen_result(
			origin_id,
			{
				filename: 'foo.js',
				content: '/**/'
			},
			paths.root
		)
	).toEqual({
		origin_id,
		files: [{ id: resolve('src/foo.js'), content: '/**/', origin_id, format: true }]
	});
});

test('to_gen_result implicit custom file extension', () => {
	expect(to_gen_result(resolve('src/foo.gen.json.ts'), '[/**/]', paths.root)).toEqual({
		origin_id: resolve('src/foo.gen.json.ts'),
		files: [
			{
				id: resolve('src/foo.json'),
				content: '[/**/]',
				origin_id: resolve('src/foo.gen.json.ts'),
				format: true
			}
		]
	});
});

test('to_gen_result implicit empty file extension', () => {
	expect(to_gen_result(resolve('src/foo.gen..ts'), '[/**/]', paths.root)).toEqual({
		origin_id: resolve('src/foo.gen..ts'),
		files: [
			{
				id: resolve('src/foo'),
				content: '[/**/]',
				origin_id: resolve('src/foo.gen..ts'),
				format: true
			}
		]
	});
});

test('to_gen_result implicit custom file extension with additional file name parts', () => {
	expect(
		to_gen_result(resolve('src/foo.bar.gen.json.ts'), { content: '[/**/]' }, paths.root)
	).toEqual({
		origin_id: resolve('src/foo.bar.gen.json.ts'),
		files: [
			{
				id: resolve('src/foo.bar.json'),
				content: '[/**/]',
				origin_id: resolve('src/foo.bar.gen.json.ts'),
				format: true
			}
		]
	});
});

test('to_gen_result implicit custom file extension with many dots in between', () => {
	expect(to_gen_result(resolve('src/foo...gen.ts'), '[/**/]', paths.root)).toEqual({
		origin_id: resolve('src/foo...gen.ts'),
		files: [
			{
				id: resolve('src/foo...ts'),
				content: '[/**/]',
				origin_id: resolve('src/foo...gen.ts'),
				format: true
			}
		]
	});
});

test('to_gen_result fail with two parts following the .gen. pattern in the file name', () => {
	// This just ensures consistent file names - maybe loosen the restriction?
	// You can still implicitly name files like this,
	// but you have to move ".bar" before ".gen".
	expect(() => to_gen_result(resolve('src/foo.gen.bar.json.ts'), '/**/', paths.root)).toThrow();
});

test('to_gen_result fail implicit file extension ending with a dot', () => {
	// This just ensures consistent file names - maybe loosen the restriction?
	// This one is more restrictive than the above,
	// because to have a file ending with a dot
	// you have to use an explicit file name.
	expect(() => to_gen_result(resolve('src/foo.gen...ts'), '[/**/]', paths.root)).toThrow();
});

test('to_gen_result fail without a .gen. pattern in the file name', () => {
	expect(() => {
		to_gen_result(resolve('src/foo.ts'), '/**/', paths.root);
	}).toThrow();
});

test('to_gen_result fail without a .gen. pattern in a file name that has multiple other patterns', () => {
	expect(() => {
		to_gen_result(resolve('src/foo.bar.baz.ts'), '/**/', paths.root);
	}).toThrow();
});

test('to_gen_result fail with two .gen. patterns in the file name', () => {
	expect(() => to_gen_result(resolve('src/lib/gen.gen.ts'), '/**/', paths.root)).toThrow();
	expect(() => to_gen_result(resolve('src/foo.gen.gen.ts'), '/**/', paths.root)).toThrow();
	expect(() => to_gen_result(resolve('src/foo.gen.bar.gen.ts'), '/**/', paths.root)).toThrow();
	expect(() => to_gen_result(resolve('src/foo.gen.bar.gen.baz.ts'), '/**/', paths.root)).toThrow();
});

test('to_gen_result explicit custom file extension', () => {
	expect(
		to_gen_result(
			origin_id,
			{
				filename: 'foo.json',
				content: '[/**/]'
			},
			paths.root
		)
	).toEqual({
		origin_id,
		files: [{ id: resolve('src/foo.json'), content: '[/**/]', origin_id, format: true }]
	});
});

test('to_gen_result explicit custom empty file extension', () => {
	expect(
		to_gen_result(
			origin_id,
			{
				filename: 'foo',
				content: '[/**/]'
			},
			paths.root
		)
	).toEqual({
		origin_id,
		files: [{ id: resolve('src/foo'), content: '[/**/]', origin_id, format: true }]
	});
});

test('to_gen_result explicit custom file extension ending with a dot', () => {
	expect(
		to_gen_result(
			origin_id,
			{
				filename: 'foo.',
				content: '[/**/]'
			},
			paths.root
		)
	).toEqual({
		origin_id,
		files: [{ id: resolve('src/foo.'), content: '[/**/]', origin_id, format: true }]
	});
});

test('to_gen_result simple array of raw files', () => {
	expect(
		to_gen_result(
			origin_id,
			[{ content: '/*1*/' }, { filename: 'foo2.ts', content: '/*2*/' }],
			paths.root
		)
	).toEqual({
		origin_id,
		files: [
			{ id: resolve('src/foo.ts'), content: '/*1*/', origin_id, format: true },
			{ id: resolve('src/foo2.ts'), content: '/*2*/', origin_id, format: true }
		]
	});
});

test('to_gen_result complex array of raw files', () => {
	expect(
		to_gen_result(
			origin_id,
			[
				{ content: '/*1*/' },
				{ filename: 'foo2.ts', content: '/*2*/' },
				{ filename: 'foo3.ts', content: '/*3*/' },
				{ filename: 'foo4.ts', content: '/*4*/' },
				{ filename: 'foo5.json', content: '[/*5*/]' }
			],
			paths.root
		)
	).toEqual({
		origin_id,
		files: [
			{ id: resolve('src/foo.ts'), content: '/*1*/', origin_id, format: true },
			{ id: resolve('src/foo2.ts'), content: '/*2*/', origin_id, format: true },
			{ id: resolve('src/foo3.ts'), content: '/*3*/', origin_id, format: true },
			{ id: resolve('src/foo4.ts'), content: '/*4*/', origin_id, format: true },
			{ id: resolve('src/foo5.json'), content: '[/*5*/]', origin_id, format: true }
		]
	});
});

test('to_gen_result fail with duplicate names because of omissions', () => {
	expect(() => {
		to_gen_result(origin_id, [{ content: '/*1*/' }, { content: '/*2*/' }], paths.root);
	}).toThrow();
});

test('to_gen_result fail with duplicate explicit names', () => {
	expect(() => {
		to_gen_result(
			origin_id,
			[
				{ filename: 'foo.ts', content: '/*1*/' },
				{ filename: 'foo.ts', content: '/*2*/' }
			],
			paths.root
		);
	}).toThrow();
});

test('to_gen_result fail with duplicate explicit and implicit names', () => {
	expect(() => {
		to_gen_result(
			origin_id,
			[{ content: '/*1*/' }, { filename: 'foo.ts', content: '/*2*/' }],
			paths.root
		);
	}).toThrow();
});

test('to_gen_result refuses a result whose content is not a string, naming the genfile and the result', () => {
	// like a stale `export const gen = gen_task_registry;`, whose call returns a `GenConfig`
	const stale = { generate: () => '', inputs: {} };
	for (const [raw, described] of [
		[stale, 'an object with keys `generate`, `inputs` whose `content` is missing'],
		[{ content: 1 }, 'an object with keys `content` whose `content` is a number'],
		[{ content: null }, 'an object with keys `content` whose `content` is null'],
		[undefined, 'undefined'],
		[1, 'a number'],
		[['ok', stale], 'an object with keys `generate`, `inputs` whose `content` is missing']
	] as const) {
		expect(() => to_gen_result(origin_id, raw as any, paths.root)).toThrow(
			`Genfile ./src/foo.gen.ts returned ${described},`
		);
	}
});

test('to_gen_result refuses a `filename` or `format` of the wrong type, naming the genfile', () => {
	const cases: Array<[label: string, raw_file: object, returned: string]> = [
		['a number', { content: '', filename: 1 }, '`filename` is a number'],
		['an object', { content: '', filename: {} }, '`filename` is an object'],
		['null', { content: '', filename: null }, '`filename` is null'],
		['a string `format`', { content: '', format: 'no' }, '`format` is a string'],
		['a null `format`', { content: '', format: null }, '`format` is null'],
		['the content first', { filename: 1 }, '`content` is missing']
	];
	for (const [label, raw_file, returned] of cases) {
		for (const raw_result of [raw_file, [raw_file]]) {
			let thrown: unknown;
			try {
				to_gen_result(origin_id, raw_result as RawGenResult, paths.root);
			} catch (error) {
				thrown = error;
			}
			assert.ok(is_task_error(thrown), `${label}: ${String(thrown)}`);
			assert.include(thrown.message, './src/foo.gen.ts', label);
			assert.include(thrown.message, returned, label);
		}
	}
});

test('to_gen_result refuses a `filename` that names a directory', () => {
	for (const filename of ['made/', '/made/', '/', '.', '..', './', 'a/.', '../src/x/..']) {
		assert.throws(
			() => to_gen_result(origin_id, { content: '', filename }, paths.root),
			`Output file name cannot name a directory: ${filename}`
		);
	}
	assert.throws(
		() => to_gen_result(origin_id, { content: '', filename: '\x1b[2J/' }, paths.root),
		'Output file name cannot name a directory: \\u{1b}[2J/'
	);
});
