import { test, assert, vi } from 'vitest';
import { spawnSync } from 'node:child_process';
import { join } from 'node:path';
import { paths, SPAWN_SYNC_BOUNDS } from './test_helpers.ts';

/*

The Node half of the host modules' differential cases (`crates/gro_cli/tests/fixtures/host`):
each case of `cases.json` run under this Node on the host module in `src/lib`, checked against
the committed `expected.json`, which the runtime's own tests hold each builtin module to. A
change to what a host module's exports are fails here until the file is regenerated, and the
regenerated file then fails the builtin module that hasn't followed.

*/

// the oracle blocks the worker, so its own bound is the one that ends a hang
vi.setConfig({ testTimeout: SPAWN_SYNC_BOUNDS.timeout });

const ORACLE = join(paths.root, 'crates/gro_cli/tests/fixtures/host/oracle.js');

// the oracle skips a case whose unix socket a kernel box refuses, naming it on stderr
const SKIPPED_PREFIX = 'skipped the case ';

let checked: { status: number | null; stdout: string; stderr: string } | undefined;
const check = () =>
	(checked ??= spawnSync(process.execPath, [ORACLE, '--check'], {
		...SPAWN_SYNC_BOUNDS,
		encoding: 'utf8'
	}));

test('the host modules print what the differential cases expect', () => {
	const { status, stdout, stderr } = check();
	assert.strictEqual(status, 0, stderr || stdout);
});

test('every case that makes a unix socket ran', (ctx) => {
	const skipped = check()
		.stderr.split('\n')
		.filter((line) => line.startsWith(SKIPPED_PREFIX));
	// the default reporter counts the skip, and a verbose or one-file run shows its note,
	// which names each case and why, and where they run: the Node gro's `gro check`, outside any
	// box, as CI runs it
	if (skipped.length > 0) {
		ctx.skip(`${skipped.join('; ')}; a run outside a kernel box checks them, as CI's does`);
	}
});
