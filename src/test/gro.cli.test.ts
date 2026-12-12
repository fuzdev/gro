import { describe, test, expect, onTestFinished } from 'vitest';
import { spawnSync } from 'node:child_process';
import { mkdtempSync, mkdirSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { paths, SPAWN_SYNC_BOUNDS } from './test_helpers.ts';

/*

Runs the CLI entry itself, under a given `PATH`, to see what a failure to find `node` prints.
The environment holds only `PATH`, so nothing from the host reaches the output.

*/

const run_gro = (path: string, cwd: string): { status: number | null; stderr: string } =>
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

describe('the gro entry with no usable node', () => {
	test('no `node` on PATH prints the message without a stack and exits 1', () => {
		const { status, stderr } = run_gro('/nonexistent', create_dir());
		expect(status).toBe(1);
		expect(stderr).toContain('not_found');
		expect(stderr).toContain('absolute PATH entry');
		expect(stderr).not.toMatch(/^\s+at /m);
	});

	test('a `node` only on a relative PATH entry is refused the same way', () => {
		const dir = create_dir();
		mkdirSync(join(dir, 'bin'));
		symlinkSync(process.execPath, join(dir, 'bin', 'node'));
		const { status, stderr } = run_gro('bin', dir);
		expect(status).toBe(1);
		expect(stderr).toContain('not_found');
		expect(stderr).not.toMatch(/^\s+at /m);
	});
});

describe('the gro entry with a child killed by a signal', () => {
	test('exits `128` plus the signal number, like a shell', () => {
		const dir = create_dir();
		mkdirSync(join(dir, 'node_modules/.bin'), { recursive: true });
		mkdirSync(join(dir, 'local_gro'));
		writeFileSync(join(dir, 'package.json'), '{"type": "module"}\n');
		writeFileSync(join(dir, 'local_gro/gro'), '');
		writeFileSync(
			join(dir, 'local_gro/loader.js'),
			'export const resolve = (s, c, next) => next(s, c);\nexport const load = (u, c, next) => next(u, c);\n'
		);
		writeFileSync(join(dir, 'local_gro/invoke.js'), "process.kill(process.pid, 'SIGTERM');\n");
		symlinkSync(join(dir, 'local_gro/gro'), join(dir, 'node_modules/.bin/gro'));
		expect(run_gro(dirname(process.execPath), dir).status).toBe(143);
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
