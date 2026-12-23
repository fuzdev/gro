import { assert, onTestFinished, test } from 'vitest';
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { pathToFileURL } from 'node:url';

import { spawn_with_loader_args } from '#lib/gro_helpers.ts';

import { LOADER_SOURCE_PATH, SPAWN_SYNC_BOUNDS } from './test_helpers.ts';

/*

Imports a file of each kind Node loads by a relative path, in a child `node` with the real loader
and in one without it. Each gives the same result, plain Node being the model, so the loader
never decides that a file is an ES module where Node says otherwise, and reads a file reached
through a symlink as the one it leads to.

*/

const ESM = "export default 'esm'; export const url = import.meta.url;";
const CJS = "module.exports = {a: 1, required: typeof require('node:path').join};";
// no module syntax, so its format decides if it's in strict mode
const PLAIN = 'globalThis.plain = (function () { return this === undefined; })();';

const FILES: Record<string, string | Buffer> = {
	'package.json': '{"name": "project", "type": "module"}',
	'esm.js': ESM,
	'esm.mjs': ESM,
	'esm.ts': ESM + 'export const typed: number = 1;',
	'esm.mts': ESM + 'export const typed: number = 1;',
	'cjs.cjs': CJS,
	'cjs.cts': 'const b: number = 2; module.exports = {b};',
	'esm.cjs': ESM,
	'esm.cts': ESM,
	'esm.tsx': ESM,
	'plain.js': PLAIN,
	'plain.cjs': PLAIN,
	'data.json': '{"k": 1}',
	'code.json': 'globalThis.json_ran = true; export default 1;',
	// the smallest module, with no imports or exports
	'empty.wasm': Buffer.from([0, 0x61, 0x73, 0x6d, 1, 0, 0, 0]),
	'commonjs/package.json': '{"type": "commonjs"}',
	'commonjs/cjs.js': CJS,
	'commonjs/esm.js': ESM,
	'commonjs/esm.mjs': ESM,
	'commonjs/plain.js': PLAIN,
	'typeless/package.json': '{}',
	'typeless/cjs.js': CJS,
	'typeless/esm.js': ESM,
	'typeless/plain.js': PLAIN,
	'shared/esm.js':
		"import peer from './peer.js'; export default peer; export const url = import.meta.url;",
	'shared/peer.js': ESM,
	'node_modules/pkg/package.json': '{"name": "pkg"}',
	'node_modules/pkg/cjs.js': CJS,
	'node_modules/pkg/esm.mjs': "import cjs from './cjs.js'; export default cjs;"
};

// each link's target, relative to the project
const LINKS: Record<string, string> = {
	'commonjs/shared': 'shared',
	'commonjs/linked_esm.js': 'esm.js',
	// its `./peer.js` is beside the file, not the link
	'commonjs/linked_importer.js': 'shared/esm.js',
	'linked_cjs.js': 'commonjs/cjs.js'
};

const SCRIPT = `
const results = {};
for (const [name, specifier, options] of JSON.parse(process.argv[2])) {
	try {
		const {default: value, ...named} = await import(specifier, options);
		const {plain} = globalThis;
		delete globalThis.plain;
		results[name] = {value, named: Object.keys(named), url: named.url, plain};
	} catch (error) {
		results[name] = {code: error.code, name: error.name};
	}
}
results.json_ran = globalThis.json_ran ?? false;
console.log(JSON.stringify(results));
`;

const write_project = (): string => {
	const dir = realpathSync(mkdtempSync(join(tmpdir(), 'gro_loader_formats_')));
	onTestFinished(() => rmSync(dir, { recursive: true, force: true }));
	for (const [path, contents] of Object.entries({ ...FILES, 'main.mjs': SCRIPT })) {
		mkdirSync(dirname(join(dir, path)), { recursive: true });
		writeFileSync(join(dir, path), contents);
	}
	for (const [path, target] of Object.entries(LINKS)) {
		symlinkSync(join(dir, target), join(dir, path));
	}
	return dir;
};

/**
 * What importing each file gives with the loader, checked to be what plain Node gives.
 */
const import_all = (dir: string, node_args: Array<string> = []): Record<string, any> => {
	const imports: Array<[name: string, specifier: string, options?: ImportCallOptions]> = [
		...[...Object.keys(FILES), ...Object.keys(LINKS), 'commonjs/shared/esm.js']
			.filter((path) => !path.endsWith('package.json') && path !== 'commonjs/shared')
			.map((path): [string, string] => [path, './' + path]),
		['data.json with type: json', './data.json', { with: { type: 'json' } }]
	];
	const run = (args: Array<string>) => {
		const result = spawnSync(process.execPath, [...node_args, ...args], {
			...SPAWN_SYNC_BOUNDS,
			cwd: dir,
			encoding: 'utf8',
			env: { PATH: '/usr/bin:/bin' },
			timeout: 60_000
		});
		assert.strictEqual(result.status, 0, result.stderr);
		return result.stdout;
	};
	const main = join(dir, 'main.mjs');
	const argv = [JSON.stringify(imports)];
	const loaded = JSON.parse(run(spawn_with_loader_args(LOADER_SOURCE_PATH, main, argv, undefined)));
	const expected = JSON.parse(run(['-C', 'development', main, ...argv]));
	assert.deepEqual(loaded, expected);
	return expected;
};

test("a relative import has the format Node gives the file, not always an ES module's", () => {
	const expected = import_all(write_project());
	// the model read each kind as meant, so the two don't agree on a failure
	assert.deepEqual(expected['cjs.cjs'].value, { a: 1, required: 'function' });
	assert.deepEqual(expected['cjs.cts'].value, { b: 2 });
	assert.deepEqual(expected['commonjs/cjs.js'].value, { a: 1, required: 'function' });
	assert.deepEqual(expected['typeless/cjs.js'].value, { a: 1, required: 'function' });
	assert.strictEqual(expected['typeless/esm.js'].value, 'esm');
	assert.strictEqual(expected['esm.cjs'].name, 'SyntaxError');
	assert.strictEqual(expected['esm.cts'].name, 'SyntaxError');
	assert.strictEqual(expected['commonjs/esm.js'].name, 'SyntaxError');
	assert.strictEqual(expected['esm.tsx'].code, 'ERR_UNKNOWN_FILE_EXTENSION');
	assert.strictEqual(expected['plain.js'].plain, true);
	assert.strictEqual(expected['plain.cjs'].plain, false);
	assert.strictEqual(expected['commonjs/plain.js'].plain, false);
	assert.strictEqual(expected['typeless/plain.js'].plain, false);
	assert.deepEqual(expected['empty.wasm'].named, []);
	assert.strictEqual(expected['code.json'].code, 'ERR_IMPORT_ATTRIBUTE_MISSING');
	assert.strictEqual(expected.json_ran, false);
	assert.deepEqual(expected['data.json with type: json'].value, { k: 1 });
});

test("a file reached through a symlink is the file it leads to, with that file's format", () => {
	const dir = write_project();
	const url = (path: string) => pathToFileURL(join(dir, path)).href;
	const expected = import_all(dir);
	assert.strictEqual(expected['commonjs/shared/esm.js'].url, url('shared/esm.js'));
	assert.strictEqual(expected['commonjs/linked_importer.js'].url, url('shared/esm.js'));
	assert.strictEqual(expected['commonjs/linked_esm.js'].url, url('esm.js'));
	assert.deepEqual(expected['linked_cjs.js'].value, { a: 1, required: 'function' });

	// under Node's own flag the link is the file, read by the `package.json` above the link
	const preserved = import_all(dir, ['--preserve-symlinks']);
	assert.strictEqual(preserved['commonjs/shared/esm.js'].name, 'SyntaxError');
	assert.strictEqual(preserved['linked_cjs.js'].name, 'ReferenceError');
});
