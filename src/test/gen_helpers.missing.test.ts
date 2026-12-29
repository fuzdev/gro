import { test, assert, onTestFinished } from 'vitest';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { to_file_url } from '@fuzdev/fuz_util/path.ts';

import { spawn_with_loader_args } from '#lib/gro_helpers.ts';

import { LOADER_SOURCE_PATH, SPAWN_SYNC_BOUNDS, TEST_TIMEOUT_MD } from './test_helpers.ts';

const to_lib_import = (name: string): string =>
	JSON.stringify(to_file_url(resolve('src/lib', name)));

// in a child `node` with the real loader, as Vitest's import errors aren't Node's
test(
	'`should_trigger_gen` logs nothing for a genfile that is gone, and one error for a broken one',
	() => {
		const dir = realpathSync(mkdtempSync(join(tmpdir(), 'gro_gen_missing_')));
		onTestFinished(() => rmSync(dir, { recursive: true, force: true }));
		writeFileSync(join(dir, 'missing_import.gen.ts'), "import './missing.ts';");
		writeFileSync(join(dir, 'missing_genfile.gen.ts'), "import './gone #%[a].gen.ts';");
		const script = join(dir, 'main.mjs');
		writeFileSync(
			script,
			`import { writeFileSync } from 'node:fs';
			import { import_module_node } from ${to_lib_import('internal/node_import_module.ts')};
			import { should_trigger_gen } from ${to_lib_import('gen_helpers.ts')};
			const dir = ${JSON.stringify(dir)};
			const logged = [];
			const log = { error: (message) => logged.push(message.replace(dir, '')) };
			const reported = new Set();
			const triggered = [];
			const check = async (name) => {
				triggered.push(await should_trigger_gen(
					dir + '/' + name + '.gen.ts', dir + '/new.gen.ts',
					new Set(), log, reported, dir, import_module_node
				));
			};
			for (let i = 0; i < 2; i++) {
				for (const name of ['gone #%[a]', 'missing_import', 'missing_genfile']) await check(name);
			}
			// back, and broken
			writeFileSync(dir + '/gone #%[a].gen.ts', "import './missing.ts';");
			await check('gone #%[a]');
			console.log(JSON.stringify({ logged, triggered }));`
		);
		const result = spawnSync(
			process.execPath,
			spawn_with_loader_args(LOADER_SOURCE_PATH, script, [], undefined),
			{ ...SPAWN_SYNC_BOUNDS, cwd: dir, encoding: 'utf8', env: { PATH: '/usr/bin:/bin' } }
		);
		assert.strictEqual(result.status, 0, result.stderr);
		assert.deepEqual(JSON.parse(result.stdout), {
			logged: [
				'Failed to import /missing_import.gen.ts:',
				'Failed to import /missing_genfile.gen.ts:',
				'Failed to import /gone #%[a].gen.ts:'
			],
			triggered: Array(7).fill(false)
		});
	},
	TEST_TIMEOUT_MD
);
