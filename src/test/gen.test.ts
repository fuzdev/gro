import { describe, test, expect } from 'vitest';

import {
	is_gen_path,
	normalize_gen_config,
	validate_gen_module,
	type GenInputs
} from '#lib/gen.ts';
import { is_task_error } from '#lib/task_error.ts';

test('validate_gen_module basic behavior', () => {
	expect(validate_gen_module({ gen: Function.prototype })).toBeTruthy();
	expect(validate_gen_module({ gen: {} })).toBeFalsy();
	expect(validate_gen_module({ task: { run: {} } })).toBeFalsy();
});

test('is_gen_path tests the file name only', () => {
	expect(is_gen_path('/a/src/lib/foo.gen.ts')).toBe(true);
	expect(is_gen_path('/a/src/lib/foo.gen.css.ts')).toBe(true);
	expect(is_gen_path('/a/my.gen.x/proj/src/lib/foo.ts')).toBe(false);
	expect(is_gen_path('src/lib/foo.ts')).toBe(false);
});

describe('normalize_gen_config inputs', () => {
	const ROOT = '/project/';
	const ID = '/project/src/a.gen.ts';
	const generate = () => 'content';
	const normalize = (inputs: unknown) =>
		normalize_gen_config({ generate, inputs: inputs as GenInputs }, ID, ROOT);
	const expect_refused = (inputs: unknown, ...expected: Array<string>) => {
		let error: unknown;
		try {
			normalize(inputs);
		} catch (e) {
			error = e;
		}
		expect(is_task_error(error)).toBe(true);
		const { message } = error as Error;
		expect(message).toContain('a.gen.ts');
		for (const text of expected) expect(message).toContain(text);
	};

	test('a function genfile has no inputs to validate', () => {
		expect(normalize_gen_config(generate, ID, ROOT)).toEqual({ generate });
	});

	test('accepts each valid form, keeping a leading `/` as the root anchor', () => {
		for (const inputs of [
			undefined,
			'all',
			{},
			{ files: ['./src/a.json', '../sibling.json', '/project/b.json'] },
			{ patterns: ['*.json', '/package.json', '!/src/skip.json', 'src/data/', '/elsewhere/x'] }
		]) {
			expect(normalize(inputs).inputs).toBe(inputs);
		}
	});

	test('refuses inputs of the wrong shape', () => {
		for (const inputs of ['src/*.json', ['*.json'], null, 1]) {
			expect_refused(inputs, "expected `'all'`");
		}
	});

	test('refuses `files` and `patterns` that are not arrays of strings', () => {
		expect_refused({ files: 'a.json' }, '`files` must be an array of strings');
		expect_refused({ files: [1] }, '`files` must be an array of strings');
		expect_refused({ patterns: '*.json' }, '`patterns` must be an array of strings');
		expect_refused({ patterns: [null] }, '`patterns` must be an array of strings');
	});

	test('refuses a `./` pattern, saying what to write', () => {
		expect_refused({ patterns: ['./src/*.json'] }, '`./src/*.json`', 'write `/src/*.json`');
		// anchored, as `*.json` alone would match at any depth
		expect_refused({ patterns: ['./*.json'] }, 'write `/*.json`');
		expect_refused({ patterns: ['!./src/a.json'] }, 'write `!/src/a.json`');
	});

	test('refuses a `../` pattern, pointing to `files`', () => {
		expect_refused({ patterns: ['../sibling/*.json'] }, 'in `files`');
		expect_refused({ patterns: ['!../sibling/a.json'] }, 'in `files`');
	});

	test('refuses a pattern holding the absolute root, saying what to write', () => {
		expect_refused({ patterns: ['/project/src/*.json'] }, 'write `/src/*.json`');
	});

	test('a root without a trailing slash matches only paths inside it', () => {
		const refused = () =>
			normalize_gen_config(
				{ generate, inputs: { patterns: ['/project/src/*.json'] } },
				ID,
				'/project'
			);
		expect(refused).toThrow('write `/src/*.json`');
		const inputs = { patterns: ['/projectile/x'] };
		expect(normalize_gen_config({ generate, inputs }, ID, '/project').inputs).toBe(inputs);
	});

	test('a project at `/` keeps every leading `/` as the anchor', () => {
		const inputs = { patterns: ['/src/*.json'] };
		expect(normalize_gen_config({ generate, inputs }, '/src/a.gen.ts', '/').inputs).toBe(inputs);
	});
});
