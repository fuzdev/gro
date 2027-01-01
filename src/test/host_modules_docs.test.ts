import { describe, test, assert } from 'vitest';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

import { paths } from './test_helpers.ts';
import {
	parse_host_modules,
	read_host_modules,
	HOST_MODULES_PATH,
	type HostModuleRow
} from './host_modules_test_helpers.ts';

/*

`src/docs/host_modules.md`'s table of the modules is the reference for what's on gro, so it
lists exactly the host modules and their error modules of the runtime's builtin table, as
`crates/gro_runtime/tests/host_modules.txt` pins them, each marked as the table holds it:
`built, the <capability> grant`, `built, no grant` for a grant-free module or an error module,
which reaches nothing, or `not yet`.

*/

const DOC_PATH = join(paths.root, 'src/docs/host_modules.md');

/**
 * A row of the doc's table: its module's file, what it reaches, and what it is on gro.
 */
interface DocRow {
	file: string;
	reaches: string;
	on_gro: string;
}

/**
 * The rows of the table under the doc's `## The modules`, its header and divider skipped.
 */
const parse_doc_rows = (doc: string): Array<DocRow> => {
	const section = doc.split('\n## The modules\n')[1]?.split('\n## ')[0];
	assert.ok(section, 'the doc has its modules section');
	const lines = section.split('\n').filter((line) => line.startsWith('|'));
	assert.ok(lines.length > 2, 'the section has its table');
	return lines.slice(2).map((line) => {
		const cells = line
			.split('|')
			.slice(1, -1)
			.map((cell) => cell.trim());
		assert.equal(cells.length, 3, line);
		const file = /^`([^`]+)`$/.exec(cells[0]!)?.[1];
		assert.ok(file, line);
		return { file, reaches: cells[1]!, on_gro: cells[2]! };
	});
};

/**
 * What the doc's `on gro` column says of `row`.
 */
const to_on_gro = (row: HostModuleRow): string => {
	switch (row.kind) {
		case 'granted':
			return `built, the \`${row.capability}\` grant`;
		case 'grant_free':
		case 'error':
			return 'built, no grant';
		case 'unbuilt':
			return 'not yet';
	}
};

/**
 * How the doc's rows differ from the host modules, each naming the module, sorted.
 */
const to_differences = (doc_rows: Array<DocRow>, rows: Array<HostModuleRow>): Array<string> => {
	const differences: Array<string> = [];
	for (const row of rows) {
		const doc_row = doc_rows.find((doc_row) => doc_row.file === row.file);
		if (!doc_row) {
			differences.push(`${row.file} is not in the doc`);
			continue;
		}
		const expected = to_on_gro(row);
		if (doc_row.on_gro !== expected) {
			differences.push(`${row.file} is "${doc_row.on_gro}" in the doc, "${expected}" on gro`);
		}
		// a module that needs no grant reaches nothing, and one that needs one reaches something
		const reaches_nothing = row.kind === 'grant_free' || row.kind === 'error';
		if (doc_row.reaches.startsWith('nothing') !== reaches_nothing) {
			differences.push(`${row.file} reaches "${doc_row.reaches}" in the doc`);
		}
	}
	const seen: Set<string> = new Set();
	for (const { file } of doc_rows) {
		if (!rows.some((row) => row.file === file)) {
			differences.push(`${file} is no host module`);
		} else if (seen.has(file)) {
			differences.push(`${file} is in the doc more than once`);
		}
		seen.add(file);
	}
	return differences.sort();
};

const DOC = readFileSync(DOC_PATH, 'utf8');
const PINNED = readFileSync(HOST_MODULES_PATH, 'utf8');

describe("host_modules.md's table", () => {
	test('lists each host module as the builtin table holds it', () => {
		assert.deepEqual(to_differences(parse_doc_rows(DOC), read_host_modules()), []);
	});

	test('a difference fails, naming the module', () => {
		const doc_rows = parse_doc_rows(DOC);
		const differences = (rows = doc_rows, pinned = PINNED): Array<string> =>
			to_differences(rows, parse_host_modules(pinned));
		const mutate = (text: string, from: string, to: string): string => {
			assert.include(text, from, 'the text to mutate is there');
			return text.replace(from, to);
		};
		// the doc's rows with `file`'s changed
		const with_row = (file: string, change: Partial<DocRow>): Array<DocRow> => {
			assert.ok(
				doc_rows.some((row) => row.file === file),
				file
			);
			return doc_rows.map((row) => (row.file === file ? { ...row, ...change } : row));
		};
		// a module built, on either side
		assert.deepEqual(
			differences(
				doc_rows,
				mutate(PINNED, '@fuzdev/gro/watch.ts unbuilt', '@fuzdev/gro/watch.ts grant watch')
			),
			['watch.ts is "not yet" in the doc, "built, the `watch` grant" on gro']
		);
		assert.deepEqual(differences(with_row('watch.ts', { on_gro: 'built, no grant' })), [
			'watch.ts is "built, no grant" in the doc, "not yet" on gro'
		]);
		// what a module reaches, on the doc's side
		assert.deepEqual(differences(with_row('cwd.ts', { reaches: 'the working directory' })), [
			'cwd.ts reaches "the working directory" in the doc'
		]);
		// a module on one side only
		assert.deepEqual(differences(doc_rows, PINNED + '@fuzdev/gro/clock.ts grant-free\n'), [
			'clock.ts is not in the doc'
		]);
		assert.deepEqual(differences(doc_rows, mutate(PINNED, '@fuzdev/gro/watch.ts unbuilt\n', '')), [
			'watch.ts is no host module'
		]);
		// an error module is grant-free, and a module that needs no grant reaches nothing
		assert.deepEqual(
			differences(
				doc_rows,
				mutate(PINNED, '@fuzdev/gro/fs_error.ts error FsError', '@fuzdev/gro/fs_error.ts grant fs')
			),
			[
				'fs_error.ts is "built, no grant" in the doc, "built, the `fs` grant" on gro',
				'fs_error.ts reaches "nothing: `fs`\'s error class" in the doc'
			]
		);
		// a module listed twice
		const cwd = doc_rows.find((row) => row.file === 'cwd.ts');
		assert.ok(cwd);
		assert.deepEqual(differences([...doc_rows, cwd]), ['cwd.ts is in the doc more than once']);
	});
});
