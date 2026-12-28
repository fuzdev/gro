import { assert, test, vi } from 'vitest';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

import { spawn } from '#lib/spawn.ts';
import { paths } from './test_helpers.ts';
import { run_cases } from '../../crates/gro_cli/tests/fixtures/child_net/cases.js';

vi.setConfig({ testTimeout: 30_000 });

/*

A child's `net`, held to what the binary's is, by the cases both run. To accept a change
deliberately, run this file with `GRO_UPDATE_CHILD_NET=1`.

Loopback only, on ephemeral ports.

*/

const FIXTURES = join(paths.root, 'crates/gro_cli/tests/fixtures/child_net');
const EXPECTED = join(FIXTURES, 'expected.json');

test('a child reaches the servers the program starts, and nothing past the loopback', async () => {
	const { results, user_agent } = await run_cases(async (host, port, wait) => {
		const child = await spawn
			.program('node')
			.start([join(FIXTURES, 'server.js'), host, `${port}`, `${wait}`], {
				stdio: ['ignore', 'pipe', 'inherit']
			});
		const line = await child.stdout![Symbol.asyncIterator]().next();
		assert.ok(!line.done, 'the server printed no port');
		return { child, port: parseInt(new TextDecoder().decode(line.value), 10) };
	});
	assert.strictEqual(user_agent, 'node');
	// what has no value is absent from the file
	const got = JSON.parse(JSON.stringify(results));
	if (process.env.GRO_UPDATE_CHILD_NET === '1') {
		writeFileSync(EXPECTED, JSON.stringify(got, null, '\t') + '\n');
	}
	assert.deepEqual(got, JSON.parse(readFileSync(EXPECTED, 'utf8')));
});
