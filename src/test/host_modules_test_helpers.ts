import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { assert } from 'vitest';

import { paths } from './test_helpers.ts';

/*

The host modules, read from `crates/gro_runtime/tests/host_modules.txt`, which a Rust test
holds equal to the runtime's builtin table: each module a line, its `.ts` specifier then what
it is on gro, `grant <capability>`, `grant-free`, `error <family>` for an error module, or
`unbuilt` for one the table reserves until it's built.

*/

export const HOST_MODULES_PATH = join(paths.root, 'crates/gro_runtime/tests/host_modules.txt');

const SPECIFIER_PREFIX = '@fuzdev/gro/';

/**
 * What a host module is on gro.
 */
export type HostModuleKind =
	| { kind: 'granted'; capability: string }
	| { kind: 'grant_free' }
	| { kind: 'error'; family: string }
	| { kind: 'unbuilt' };

export type HostModuleRow = HostModuleKind & {
	/** Its specifier, like `@fuzdev/gro/args.ts`. */
	specifier: string;
	/** Its name, like `args`. */
	name: string;
	/** Its file's path in `src/lib`, like `args.ts`. */
	file: string;
};

/**
 * Parses the pinned host modules, failing on a line of no known form.
 * @param text - the pinned file's text, one module a line
 */
export const parse_host_modules = (text: string): Array<HostModuleRow> => {
	const rows: Array<HostModuleRow> = [];
	for (const line of text.split('\n')) {
		if (line === '') continue;
		const [specifier, what, detail, ...rest] = line.split(' ');
		assert.ok(specifier, line);
		assert.ok(
			specifier.startsWith(SPECIFIER_PREFIX) && specifier.endsWith('.ts') && rest.length === 0,
			line
		);
		const file = specifier.slice(SPECIFIER_PREFIX.length);
		const name = file.slice(0, -'.ts'.length);
		let kind: HostModuleKind;
		if (what === 'grant' && detail) {
			kind = { kind: 'granted', capability: detail };
		} else if (what === 'error' && detail) {
			kind = { kind: 'error', family: detail };
		} else if (what === 'grant-free' && detail === undefined) {
			kind = { kind: 'grant_free' };
		} else if (what === 'unbuilt' && detail === undefined) {
			kind = { kind: 'unbuilt' };
		} else {
			assert.fail(`a host module's line of no known form: ${line}`);
		}
		assert.ok(!rows.some((row) => row.specifier === specifier), `${line}: listed once`);
		rows.push({ ...kind, specifier, name, file });
	}
	return rows;
};

/**
 * The host modules, in the builtin table's order, then the unbuilt ones.
 */
export const read_host_modules = (): Array<HostModuleRow> =>
	parse_host_modules(readFileSync(HOST_MODULES_PATH, 'utf8'));
