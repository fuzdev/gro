import { test, assert, vi } from 'vitest';
import { spawnSync } from 'node:child_process';
import { join } from 'node:path';
import { paths, SPAWN_SYNC_BOUNDS } from './test_helpers.ts';

/*

A golden test of the Node gro's `gro clean` (`crates/gro_cli/tests/fixtures/clean_differential`):
each case of `cases.json`, a planted tree with links into the project, beyond it, and to its home
directory, run under this Node by the Node gro in `src/lib`, its exit code, output, and the tree
after it checked against the committed `expected.json`. A change to what the Node gro's clean
removes, keeps, or prints for a case fails here until the file is regenerated and its diff read.
`clean` runs on Node alone, so no Rust test reads the file.

*/

vi.setConfig({ testTimeout: 120_000 });

const ORACLE = join(paths.root, 'crates/gro_cli/tests/fixtures/clean_differential/oracle.js');

test("the Node gro's clean does what the clean cases expect", () => {
	const { status, stdout, stderr } = spawnSync(process.execPath, [ORACLE, '--check'], {
		...SPAWN_SYNC_BOUNDS,
		encoding: 'utf8'
	});
	assert.strictEqual(status, 0, stderr || stdout);
});
