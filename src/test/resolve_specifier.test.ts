import { describe, test, expect, assert } from 'vitest';
import { chmodSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';

import {
	is_path_specifier,
	resolve_specifier,
	to_specifier_path_id
} from '#lib/resolve_specifier.ts';
import { paths } from './test_helpers.ts';
import { require_modes_bind } from './fs_test_helpers.ts';

const dir = paths.source + 'test/fixtures/';
const importer = join(dir, 'importer.ts');

const assert_refused = (specifier: string, expected: string): void => {
	let error;
	try {
		resolve_specifier(specifier, importer);
	} catch (e) {
		error = e;
	}
	assert(error instanceof Error, `expected '${specifier}' to be refused`);
	expect(error.message).toBe(`cannot resolve '${specifier}' from ${importer}: ${expected}`);
};

const to_refusal_error = (specifier: string): Error & { code?: unknown; url?: unknown } => {
	try {
		resolve_specifier(specifier, importer);
	} catch (error) {
		assert(error instanceof Error);
		return error;
	}
	throw Error(`expected '${specifier}' to be refused`);
};

describe('resolve_specifier', () => {
	test('resolves a specifier to a file that exists with an unknown file extension', () => {
		const specifier = join(dir, 'test_file.other.ext');
		const path_id = specifier;
		expect(resolve_specifier(specifier, importer)).toEqual({
			path_id,
			raw: false
		});
	});

	test('resolves an extensionless specifier naming a file that exists', () => {
		const specifier = './modules/some_test_json_without_extension';
		const path_id = join(dir, specifier);
		expect(resolve_specifier(specifier, importer)).toEqual({
			path_id,
			raw: false
		});
	});

	test('resolves a TS specifier', () => {
		const specifier = join(dir, 'test_ts.ts');
		const path_id = specifier;
		expect(resolve_specifier(specifier, importer)).toEqual({
			path_id,
			raw: false
		});
	});

	test('resolves a `?raw` ts specifier', () => {
		const path = join(dir, 'test_ts.ts');
		const specifier = path + '?raw';
		const path_id = path;
		expect(resolve_specifier(specifier, importer)).toEqual({
			path_id,
			raw: true
		});
	});

	test('resolves relative ts specifiers', () => {
		const path_id1 = join(dir, 'test_ts.ts');
		expect(resolve_specifier('./test_ts.ts', importer)).toEqual({
			path_id: path_id1,
			raw: false
		});
		const path_id2 = join(dir, 'modules/some_test_ts.ts');
		expect(resolve_specifier('./modules/some_test_ts.ts', importer)).toEqual({
			path_id: path_id2,
			raw: false
		});
		const path_id3 = join(dir, 'test_ts.ts');
		expect(resolve_specifier('../fixtures/test_ts.ts', importer)).toEqual({
			path_id: path_id3,
			raw: false
		});
		expect(resolve_specifier('../fixtures/test_ts.ts?raw', importer)).toEqual({
			path_id: path_id3,
			raw: true
		});
	});

	test('resolves from a directory ending in a slash, and names it in a refusal', () => {
		expect(resolve_specifier('./test_ts.ts', dir)).toEqual({
			path_id: join(dir, 'test_ts.ts'),
			raw: false
		});
		expect(() => resolve_specifier('./no.ts', dir)).toThrow(
			`cannot resolve './no.ts' from ${dir}: no such file`
		);
	});

	test('resolves a js specifier', () => {
		const specifier = join(dir, 'test_js.js');
		const path_id = specifier;
		expect(resolve_specifier(specifier, importer)).toEqual({
			path_id,
			raw: false
		});
	});

	test('refuses a TS specifier that does not exist', () => {
		assert_refused('./this_test_ts_does_not_exist.ts', 'no such file');
	});

	test('a refusal carries the code and url Node uses for a missing module', () => {
		const error = to_refusal_error('./this_test_ts_does_not_exist.ts');
		expect(error.code).toBe('ERR_MODULE_NOT_FOUND');
		expect(error.url).toBe(pathToFileURL(join(dir, 'this_test_ts_does_not_exist.ts')).href);
		expect(to_refusal_error('./this_test_ts_does_not_exist.ts?raw').url).toBe(
			pathToFileURL(join(dir, 'this_test_ts_does_not_exist.ts')).href + '?raw'
		);
	});

	test('a refusal of a directory carries the code and url Node uses for a directory', () => {
		const error = to_refusal_error('./modules/');
		expect(error.code).toBe('ERR_UNSUPPORTED_DIR_IMPORT');
		expect(error.url).toBe(pathToFileURL(join(dir, 'modules/')).href);
		expect(to_refusal_error('./modules').code).toBe('ERR_UNSUPPORTED_DIR_IMPORT');
	});

	test('refuses a js specifier for a missing file without mapping it to its ts sibling', () => {
		assert_refused(
			'./test_ts.js',
			"no such file, but './test_ts.ts' exists; write the real extension (.js never maps to .ts)"
		);
		assert_refused(
			'./test_ts.js?raw',
			"no such file, but './test_ts.ts?raw' exists; write the real extension (.js never maps to .ts)"
		);
	});

	test('refuses a ts specifier for a missing file, naming its js sibling', () => {
		assert_refused(
			'./test_js.ts',
			"no such file, but './test_js.js' exists; write the real extension (.ts never maps to .js)"
		);
	});

	test('appends no extension to a path that has one', () => {
		// a missing `x.css` or `x.ts` is never probed as `x.css.ts` or `x.ts.ts`
		assert_refused('./test_ts.css', 'no such file');
		assert_refused('./test_missing.ts', 'no such file');
	});

	test('refuses a js specifier for a missing file with no sibling', () => {
		assert_refused('./test_missing.js', 'no such file');
	});

	test('refuses an extensionless specifier, naming the file it likely meant', () => {
		assert_refused(
			'./test_ts',
			"no such file, but './test_ts.ts' exists; write the real extension (nothing is probed)"
		);
		assert_refused(
			'./test_js',
			"no such file, but './test_js.js' exists; write the real extension (nothing is probed)"
		);
		assert_refused(
			'./test_ts?raw',
			"no such file, but './test_ts.ts?raw' exists; write the real extension (nothing is probed)"
		);
	});

	test('refuses an extensionless specifier for a file that does not exist', () => {
		assert_refused(
			'./test_missing',
			'no such file; the path has no extension and nothing is probed, so write the real one'
		);
	});

	test('refuses a file named with a trailing slash', () => {
		assert_refused('./test_ts.ts/', 'no such file');
		assert_refused('./test_ts.ts/.', 'no such file');
	});

	test("refuses a leading '//', which Node reads as a URL host", () => {
		const specifier = '/' + join(dir, 'test_ts.ts');
		const expected = "a leading '//' names a URL host, not a path; write a single '/'";
		assert_refused(specifier, expected);
		assert_refused(specifier + '?raw', expected);
		let error;
		try {
			resolve_specifier(specifier, importer);
		} catch (e) {
			error = e;
		}
		assert(error instanceof Error);
		expect((error as NodeJS.ErrnoException).code).toBe('ERR_MODULE_NOT_FOUND');
	});

	test('refuses a directory', () => {
		assert_refused(
			'./modules',
			'it is not a regular file (a directory or a special file); name a module file'
		);
	});
});

describe('resolve_specifier on an unreadable directory', () => {
	test('rethrows the filesystem error naming the specifier and importer, the original as `cause`', () => {
		require_modes_bind();
		const root = mkdtempSync(join(tmpdir(), 'gro-resolve-specifier-'));
		const locked = join(root, 'locked');
		mkdirSync(locked);
		writeFileSync(join(locked, 'file.ts'), '');
		chmodSync(locked, 0o000);
		try {
			const importer = join(root, 'importer.ts');
			const specifier = './locked/file.ts';
			let error;
			try {
				resolve_specifier(specifier, importer);
			} catch (e) {
				error = e;
			}
			assert(error instanceof Error, 'expected the unreadable path to throw');
			const prefix = `cannot resolve '${specifier}' from ${importer}: `;
			assert(error.message.startsWith(prefix), error.message);
			expect(error.message).toContain('EACCES');
			expect((error.cause as NodeJS.ErrnoException).code).toBe('EACCES');
			// a filesystem failure isn't a refusal, so it carries neither of Node's refusal properties
			expect(error).not.toHaveProperty('code');
			expect(error).not.toHaveProperty('url');
		} finally {
			chmodSync(locked, 0o755);
			rmSync(root, { recursive: true, force: true });
		}
	});
});

describe('is_path_specifier', () => {
	test('matches `./`, `../`, and `/` starting a specifier, and exactly `.` and `..`', () => {
		for (const specifier of ['./a.ts', '../a.ts', '/a.ts', '.', '..', './', '../', '/']) {
			expect(is_path_specifier(specifier), specifier).toBe(true);
		}
	});

	test('a specifier starting with a dot but not a path is bare, as in Node', () => {
		for (const specifier of ['.hidden.ts', '..a.ts', '...', '.a/b.ts', 'a.ts', '#lib/a.ts', '']) {
			expect(is_path_specifier(specifier), specifier).toBe(false);
		}
	});
});

describe('to_specifier_path_id', () => {
	const importer = '/p/src/lib/a.ts';

	test("joins a relative specifier to the importer's directory", () => {
		expect(to_specifier_path_id('./b.ts', importer)).toBe('/p/src/lib/b.ts');
		expect(to_specifier_path_id('../c/d.ts', importer)).toBe('/p/src/c/d.ts');
	});

	test('strips `?raw`', () => {
		expect(to_specifier_path_id('./b.svg?raw', importer)).toBe('/p/src/lib/b.svg');
	});

	test('normalizes an absolute specifier', () => {
		expect(to_specifier_path_id('/p/src/x/../b.ts', importer)).toBe('/p/src/b.ts');
		expect(to_specifier_path_id('../../', importer)).toBe('/p/');
	});

	test('names a path whether or not it exists', () => {
		expect(to_specifier_path_id('./missing.ts', importer)).toBe('/p/src/lib/missing.ts');
	});
});
