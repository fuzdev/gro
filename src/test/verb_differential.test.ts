import { test, assert, vi } from 'vitest';
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { paths, SPAWN_SYNC_BOUNDS } from './test_helpers.ts';

/*

The Node half of the verb's differential (`crates/gro_cli/tests/fixtures/verb_differential`):
each case of `cases.json` run under this Node by the Node gro in `src/lib`, checked against the
committed `expected.json`, which the Rust half holds `gro <command>` to. A change to what
the Node gro prints for a case fails here until the file is regenerated, and the regenerated file
then fails gro where it hasn't followed or declared the difference.

The oracle runs under a temp directory padded past the length at which the console breaks an
inspected array onto lines of their own (66 characters), so every run reads the broken form of the
arrays holding a project's root, which the oracle reads on one line, as the Rust half does.

*/

vi.setConfig({ testTimeout: 120_000 });

const ORACLE = join(paths.root, 'crates/gro_cli/tests/fixtures/verb_differential/oracle.js');

test('the Node gro prints what the verb differential cases expect', () => {
	const scratch = mkdtempSync(join(tmpdir(), 'vd_pad'));
	try {
		const padded = join(scratch, 'r'.repeat(66));
		mkdirSync(padded);
		const { status, stdout, stderr } = spawnSync(process.execPath, [ORACLE, '--check'], {
			...SPAWN_SYNC_BOUNDS,
			encoding: 'utf8',
			env: { ...process.env, TMPDIR: padded }
		});
		assert.strictEqual(status, 0, stderr || stdout);
	} finally {
		rmSync(scratch, { recursive: true, force: true });
	}
});
