import { test, assert } from 'vitest';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

import { shell_quote, shell_quote_args } from '#lib/internal/shell_quote.ts';
import { paths } from '../test_helpers.ts';

// the one case list, which `gro_cli`'s `shell_quote` test reads too,
// so both runtimes print an arg one way
const CASES: Array<[string, string]> = JSON.parse(
	readFileSync(join(paths.root, 'src/test/fixtures/shell_quote.json'), 'utf8')
);

test('an arg prints as a shell reads it back, its controls escaped', () => {
	assert.ok(CASES.length);
	for (const [arg, quoted] of CASES) {
		assert.strictEqual(shell_quote(arg), quoted, JSON.stringify(arg));
	}
});

test('args join by spaces, each quoted', () => {
	assert.strictEqual(shell_quote_args([]), '');
	assert.strictEqual(shell_quote_args(['--x', 'a b', '']), "--x 'a b' ''");
});
