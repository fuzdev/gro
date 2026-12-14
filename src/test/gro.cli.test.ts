import { describe, test, expect, onTestFinished } from 'vitest';
import { spawnSync, type SpawnSyncReturns } from 'node:child_process';
import { mkdtempSync, mkdirSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { paths, SPAWN_SYNC_BOUNDS } from './test_helpers.ts';

/*

Runs the CLI entry itself, under a given `PATH`.
The environment holds only `PATH`, so nothing from the host reaches the output.

*/

const run_gro = (path: string, cwd: string): SpawnSyncReturns<string> =>
	spawnSync(
		process.execPath,
		['--experimental-import-meta-resolve', join(paths.lib, 'gro.ts'), 'task'],
		{ ...SPAWN_SYNC_BOUNDS, cwd, env: { PATH: path }, encoding: 'utf8' }
	);

const create_dir = (): string => {
	const dir = mkdtempSync(join(tmpdir(), 'gro_cli_'));
	onTestFinished(() => rmSync(dir, { recursive: true, force: true }));
	return dir;
};

describe('the gro entry', () => {
	// a project whose local Gro's `invoke.js` holds `invoke`
	const create_project = (invoke: string): string => {
		const dir = create_dir();
		mkdirSync(join(dir, 'node_modules/.bin'), { recursive: true });
		mkdirSync(join(dir, 'local_gro'));
		writeFileSync(join(dir, 'package.json'), '{"type": "module"}\n');
		writeFileSync(join(dir, 'local_gro/gro'), '');
		writeFileSync(
			join(dir, 'local_gro/loader.js'),
			'export const resolve = (s, c, next) => next(s, c);\nexport const load = (u, c, next) => next(u, c);\n'
		);
		writeFileSync(join(dir, 'local_gro/invoke.js'), invoke);
		symlinkSync(join(dir, 'local_gro/gro'), join(dir, 'node_modules/.bin/gro'));
		return dir;
	};

	test('becomes the CLI on the `node` it runs on, whatever `PATH` holds', () => {
		const dir = create_project(
			'console.log(JSON.stringify([process.pid, process.execPath, process.argv.slice(2)]));\n'
		);
		const { status, pid, stdout } = run_gro('/nonexistent', dir);
		expect(status).toBe(0);
		expect(JSON.parse(stdout)).toEqual([pid, process.execPath, ['task']]);
	});

	test('ends as the CLI does, by its signal too', () => {
		const exited = run_gro('', create_project('process.exit(3);\n'));
		expect([exited.status, exited.signal]).toEqual([3, null]);
		const killed = run_gro('', create_project("process.kill(process.pid, 'SIGTERM');\n"));
		expect([killed.status, killed.signal]).toEqual([null, 'SIGTERM']);
	});
});

describe('the CLI under its loader', () => {
	test("`gro --version` prints Gro's version, read from its `package.json`", () => {
		const register = `data:text/javascript,${encodeURIComponent(
			`import {registerHooks} from "node:module"; import {resolve, load} from ${JSON.stringify(
				pathToFileURL(join(paths.lib, 'loader.ts')).href
			)}; registerHooks({resolve, load});`
		)}`;
		const { status, stdout, stderr } = spawnSync(
			process.execPath,
			['--import', register, join(paths.lib, 'invoke.ts'), '--version'],
			{
				...SPAWN_SYNC_BOUNDS,
				cwd: paths.root,
				env: { PATH: process.env.PATH ?? '', NO_COLOR: '1' },
				encoding: 'utf8'
			}
		);
		expect(stderr).not.toContain('ERR_IMPORT_ATTRIBUTE_MISSING');
		expect(status).toBe(0);
		expect(stdout).toMatch(/\[gro\] v\d+\.\d+\.\d+/);
	});
});
