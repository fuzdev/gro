import { describe, test, assert, onTestFinished } from 'vitest';
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';

import { spawn_with_loader_args } from '#lib/gro_helpers.ts';

import { LOADER_SOURCE_PATH, SPAWN_SYNC_BOUNDS } from './test_helpers.ts';

/*

Loads modules that need the Svelte config through the real loader in a child `node`,
so they go through the loader's worker: in a project written to a temp directory, with
Gro's own `node_modules` linked in for Svelte, whose Vite config hands the loader its
Svelte options through a plugin's `api.options`, the way `vite-plugin-svelte` does.
Each script reports what it caught on stdout, as JSON.

*/

const TIMEOUT = 60_000;

/**
 * A Vite config whose Svelte options are `options_source`, a JS expression,
 * after `prelude`, its imports and declarations.
 */
const to_vite_config = (options_source: string, prelude = ''): string =>
	`${prelude}
export default {plugins: [{name: 'vite-plugin-svelte:config', api: {options: ${options_source}}}]};
`;

const write_project = (files: Record<string, string>): string => {
	const dir = realpathSync(mkdtempSync(join(tmpdir(), 'gro_loader_worker_')));
	onTestFinished(() => rmSync(dir, { recursive: true, force: true }));
	symlinkSync(resolve('node_modules'), join(dir, 'node_modules'));
	writeFileSync(join(dir, 'package.json'), '{"name": "project", "type": "module"}');
	for (const [path, contents] of Object.entries(files)) {
		mkdirSync(dirname(join(dir, path)), { recursive: true });
		writeFileSync(join(dir, path), contents);
	}
	return dir;
};

const run = (dir: string, node_args: Array<string>, env?: Record<string, string>) => {
	const result = spawnSync(process.execPath, node_args, {
		...SPAWN_SYNC_BOUNDS,
		cwd: dir,
		encoding: 'utf8',
		env: { PATH: '/usr/bin:/bin', ...env },
		timeout: TIMEOUT
	});
	assert.strictEqual(result.status, 0, result.stderr);
	return JSON.parse(result.stdout);
};

const run_script = (dir: string, script: string, env?: Record<string, string>) =>
	run(dir, spawn_with_loader_args(LOADER_SOURCE_PATH, join(dir, script), [], undefined), env);

// a script that imports each specifier in turn and reports what each gave or threw
const to_import_script = (specifiers: Array<string>): string => `
const results = [];
for (const specifier of ${JSON.stringify(specifiers)}) {
	try {
		const m = await import(specifier);
		results.push({ok: m.result ?? Object.keys(m)});
	} catch (error) {
		results.push({
			name: error.name,
			message: error.message,
			cause: error.cause?.message,
			code: error.code,
			frame: error.frame,
			position: error.position
		});
	}
}
console.log(JSON.stringify(results));
`;

describe('the loader worker', () => {
	test(
		'runs an async preprocessor before the compile',
		() => {
			const dir = write_project({
				'vite.config.js': to_vite_config(`{preprocess: [{
					name: 'async_markup',
					markup: async ({content}) => {
						await new Promise((resolve) => setTimeout(resolve, 10));
						return {code: content.replace('MARK', 'async preprocessed')};
					}
				}]}`),
				'Marked.svelte': '<p>MARK</p>\n',
				'main.js': `import {render} from 'svelte/server';
import Marked from './Marked.svelte';
console.log(JSON.stringify(render(Marked).body));`
			});
			assert.include(run_script(dir, 'main.js'), '<p>async preprocessed</p>');
		},
		TIMEOUT
	);

	test(
		"fails a load with a preprocessor's error, and a compile error keeps its code and frame",
		() => {
			const dir = write_project({
				'vite.config.js': to_vite_config(`{preprocess: [{
					name: 'thrower',
					markup: ({content}) => {
						if (content.includes('THROW')) throw new Error('the preprocessor threw');
					}
				}]}`),
				'Throws.svelte': '<p>THROW</p>\n',
				'Broken.svelte': '<script>\n\tlet x = $state(1);\n</script>\n\n<p>{x</p>\n',
				'Fine.svelte': '<p>fine</p>\n',
				'main.js': to_import_script(['./Throws.svelte', './Broken.svelte', './Fine.svelte'])
			});
			const [thrown, broken, fine] = run_script(dir, 'main.js');
			assert.deepEqual(thrown, { name: 'Error', message: 'the preprocessor threw' });
			assert.deepEqual(broken, {
				name: 'CompileError',
				message: 'Unterminated regular expression\nhttps://svelte.dev/e/js_parse_error',
				code: 'js_parse_error',
				frame: '3: </script>\n4: \n5: <p>{x</p>\n          ^\n6: ',
				position: [47, 47]
			});
			assert.deepEqual(fine, { ok: ['default'] });
		},
		TIMEOUT
	);

	test(
		"surfaces a Vite config's error at the first load that needs the config",
		() => {
			const dir = write_project({
				'vite.config.js': "throw new Error('the Vite config threw');\n",
				'plain.ts': "export const result: string = 'plain';\n",
				'C.svelte': '<p>c</p>\n',
				'main.js': to_import_script(['./plain.ts', './C.svelte'])
			});
			const [plain, svelte] = run_script(dir, 'main.js');
			assert.deepEqual(plain, { ok: 'plain' });
			assert.strictEqual(svelte.message, `Failed to resolve the Vite config at ${dir}`);
			assert.strictEqual(svelte.cause, 'the Vite config threw');
		},
		TIMEOUT
	);

	test(
		'starts only for a module that needs the config',
		() => {
			const script = `import {subscribe} from 'node:diagnostics_channel';
let started = 0;
subscribe('worker_threads', () => started++);
await import('./plain.ts');
await import('./data.json', {with: {type: 'json'}});
await import('./text.txt?raw');
await import('$app/forms');
const before = started;
await import(process.argv[2]);
console.log(JSON.stringify([before, started]));`;
			const dir = write_project({
				'vite.config.js': to_vite_config('{}'),
				'plain.ts': 'export const a: number = 1;\n',
				'data.json': '{"a": 1}',
				'text.txt': 'text',
				'C.svelte': '<p>c</p>\n',
				'main.js': script
			});
			const to_args = (specifier: string) =>
				spawn_with_loader_args(LOADER_SOURCE_PATH, join(dir, 'main.js'), [specifier], undefined);
			assert.deepEqual(run(dir, to_args('./plain.ts')), [0, 0]);
			assert.deepEqual(run(dir, to_args('./C.svelte')), [0, 1]);
			assert.deepEqual(run(dir, to_args('$app/paths')), [0, 1]);
		},
		TIMEOUT
	);

	test(
		'refuses a module the Vite config imports that needs the config, naming it',
		() => {
			const dir = write_project({
				'vite.config.js': to_vite_config('{}', "import {resolve} from '$app/paths';"),
				'C.svelte': '<p>c</p>\n',
				'main.js': to_import_script(['./C.svelte'])
			});
			const [svelte] = run_script(dir, 'main.js');
			assert.strictEqual(svelte.message, `Failed to resolve the Vite config at ${dir}`);
			assert.strictEqual(
				svelte.cause,
				"$app/paths needs the Svelte config, which is still loading: the Vite config's imports reach it"
			);
		},
		TIMEOUT
	);

	test(
		'answers when a preprocessor exits the worker, and later loads fail without waiting',
		() => {
			const dir = write_project({
				'vite.config.js': to_vite_config(`{preprocess: [{
					name: 'exiter',
					markup: ({content}) => {
						if (content.includes('EXIT')) process.exit(3);
					}
				}]}`),
				'Exits.svelte': '<p>EXIT</p>\n',
				'Fine.svelte': '<p>fine</p>\n',
				'main.js': to_import_script(['./Exits.svelte', './Fine.svelte'])
			});
			const started = performance.now();
			const [exits, fine] = run_script(dir, 'main.js');
			assert.isBelow(performance.now() - started, TIMEOUT / 2);
			assert.strictEqual(
				exits.message,
				`Gro's loader worker exited with code 3 while loading ${join(dir, 'Exits.svelte')}`
			);
			assert.strictEqual(
				fine.message,
				`Gro's loader worker exited with code 3 before loading ${join(dir, 'Fine.svelte')}`
			);
		},
		TIMEOUT
	);

	test(
		'answers the load in flight with an error nothing caught, and keeps running',
		() => {
			const dir = write_project({
				'vite.config.js': to_vite_config(`{preprocess: [{
					name: 'stray',
					markup: ({content}) => {
						if (!content.includes('STRAY')) return;
						void Promise.reject(new Error('a stray rejection'));
						return new Promise((resolve) => setTimeout(resolve, 50));
					}
				}]}`),
				'Stray.svelte': '<p>STRAY</p>\n',
				'Fine.svelte': '<p>fine</p>\n',
				'main.js': to_import_script(['./Stray.svelte', './Fine.svelte'])
			});
			const [stray, fine] = run_script(dir, 'main.js');
			assert.deepEqual(stray, { name: 'Error', message: 'a stray rejection' });
			assert.deepEqual(fine, { ok: ['default'] });
		},
		TIMEOUT
	);

	test(
		"rethrows a builtin error as its own class, as it's printed and as `instanceof` sees it",
		() => {
			const dir = write_project({
				'vite.config.js': to_vite_config(`{preprocess: [{
					name: 'type_error',
					markup: async () => {
						throw new TypeError('the preprocessor threw a TypeError');
					}
				}]}`),
				'C.svelte': '<p>c</p>\n',
				'main.js': `try {
	await import('./C.svelte');
} catch (error) {
	console.log(JSON.stringify([error instanceof TypeError, error.name, Object.hasOwn(error, 'name')]));
}`
			});
			assert.deepEqual(run_script(dir, 'main.js'), [true, 'TypeError', false]);
		},
		TIMEOUT
	);

	test(
		"rethrows an error as its prototype chain's builtin class, whatever its `name`, with an `AggregateError`'s `errors`",
		() => {
			const dir = write_project({
				'vite.config.js': to_vite_config(`{preprocess: [{
					name: 'thrower',
					markup: async ({content}) => {
						class Sub extends TypeError {}
						Sub.prototype.name = 'Sub';
						const named = new Error('named');
						named.name = 'TypeError';
						if (content.includes('SUB')) throw new Sub('sub');
						if (content.includes('NAMED')) throw named;
						throw new AggregateError([new RangeError('inner')], 'agg');
					}
				}]}`),
				'Sub.svelte': '<p>SUB</p>\n',
				'Named.svelte': '<p>NAMED</p>\n',
				'Agg.svelte': '<p>AGG</p>\n',
				'main.js': `const results = [];
for (const path of ['./Sub.svelte', './Named.svelte', './Agg.svelte']) {
	try {
		await import(path);
	} catch (error) {
		results.push([error instanceof TypeError, error.name, error.errors?.map((e) => [e instanceof RangeError, e.message])]);
	}
}
console.log(JSON.stringify(results));`
			});
			assert.deepEqual(run_script(dir, 'main.js'), [
				[true, 'Sub', null],
				[false, 'TypeError', null],
				[false, 'AggregateError', [[true, 'inner']]]
			]);
		},
		TIMEOUT
	);

	test(
		'bounds what crosses of an `AggregateError` whose `errors` hold itself',
		() => {
			const dir = write_project({
				'vite.config.js': to_vite_config(`{preprocess: [{
					name: 'thrower',
					markup: async () => {
						const looped = new AggregateError([], 'looped');
						for (let i = 0; i < 10; i++) looped.errors.push(looped);
						throw looped;
					}
				}]}`),
				'C.svelte': '<p>c</p>\n',
				'main.js': `const count = (e) => e instanceof AggregateError ? 1 + e.errors.reduce((n, c) => n + count(c), 0) : 0;
try {
	await import('./C.svelte');
} catch (error) {
	console.log(JSON.stringify([error.message, count(error)]));
}`
			});
			assert.deepEqual(run_script(dir, 'main.js'), ['looped', 1000]);
		},
		TIMEOUT
	);

	test(
		'starts under a per-process Node option, which Node refuses in a list it gives a worker',
		() => {
			const dir = write_project({
				'vite.config.js': to_vite_config('{}'),
				'C.svelte': '<p>c</p>\n',
				'main.js': to_import_script(['./C.svelte'])
			});
			const [import_flag, register_url] = spawn_with_loader_args(
				LOADER_SOURCE_PATH,
				'unused',
				[],
				undefined
			);
			assert.deepEqual(
				run(dir, [import_flag!, register_url!, '--stack-trace-limit=50', join(dir, 'main.js')]),
				[{ ok: ['default'] }]
			);
		},
		TIMEOUT
	);

	test(
		'starts under `--input-type`, which Node refuses a file worker',
		() => {
			const dir = write_project({
				'vite.config.js': to_vite_config('{}'),
				'C.svelte': '<p>c</p>\n'
			});
			const [import_flag, register_url] = spawn_with_loader_args(
				LOADER_SOURCE_PATH,
				'unused',
				[],
				undefined
			);
			const code = `const m = await import('./C.svelte'); console.log(JSON.stringify(Object.keys(m)));`;
			for (const input_type of [['--input-type=module'], ['--input-type', 'module']]) {
				assert.deepEqual(run(dir, [import_flag!, register_url!, ...input_type, '-e', code]), [
					'default'
				]);
			}
		},
		TIMEOUT
	);
});

test(
	"runs a process's own `--import` preload again in the loader worker",
	() => {
		const dir = write_project({
			'vite.config.js': to_vite_config('{}'),
			'Plain.svelte': '<p>plain</p>\n',
			'preload.js': `import {appendFileSync} from 'node:fs';
import {isMainThread} from 'node:worker_threads';
appendFileSync(new URL('./preloads.txt', import.meta.url), isMainThread ? 'main\\n' : 'worker\\n');`,
			'main.js': `import {readFileSync} from 'node:fs';
await import('./Plain.svelte');
console.log(JSON.stringify(readFileSync(new URL('./preloads.txt', import.meta.url), 'utf8')));`
		});
		const args = spawn_with_loader_args(LOADER_SOURCE_PATH, join(dir, 'main.js'), [], undefined);
		args.splice(args.length - 1, 0, '--import', pathToFileURL(join(dir, 'preload.js')).href);
		assert.strictEqual(run(dir, args), 'main\nworker\n');
	},
	TIMEOUT
);

test(
	'an `--import` after the loader resolves a relative path from the working directory',
	() => {
		const dir = write_project({
			'nested/pre.js': "globalThis.preloaded = 'nested';\n",
			'pre.js': "globalThis.preloaded = 'above';\n",
			'nested/main.js': 'console.log(JSON.stringify(globalThis.preloaded));\n'
		});
		const nested = join(dir, 'nested');
		const args = spawn_with_loader_args(LOADER_SOURCE_PATH, join(nested, 'main.js'), [], undefined);
		args.splice(args.length - 1, 0, '--import', './pre.js');
		assert.strictEqual(run(nested, args), 'nested');
	},
	TIMEOUT
);

test(
	'an `--import` after the loader reads its path as written, and names the fix for a missing one',
	() => {
		const dir = write_project({
			'a%20b.js': "globalThis.preloaded = 'literal';\n",
			'a b.js': "globalThis.preloaded = 'decoded';\n",
			'pre.ts': '',
			'main.js': 'console.log(JSON.stringify(globalThis.preloaded));\n'
		});
		const to_args = (preload: string): Array<string> => {
			const args = spawn_with_loader_args(LOADER_SOURCE_PATH, join(dir, 'main.js'), [], undefined);
			args.splice(args.length - 1, 0, '--import', preload);
			return args;
		};
		assert.strictEqual(run(dir, to_args(join(dir, 'a%20b.js'))), 'literal');
		assert.strictEqual(run(dir, to_args('./a%20b.js')), 'literal');
		const missing = spawnSync(process.execPath, to_args('./pre.js'), {
			cwd: dir,
			encoding: 'utf8',
			...SPAWN_SYNC_BOUNDS
		});
		assert.notStrictEqual(missing.status, 0);
		assert.include(
			missing.stderr,
			`cannot resolve './pre.js' from ${dir}/: no such file, but './pre.ts' exists; write the real extension`
		);
	},
	TIMEOUT
);

describe('a preload that ends the loader worker', () => {
	const IN_WORKER = "import {isMainThread} from 'node:worker_threads';\n";
	const cases: Array<
		[label: string, preload: string, code: number, to_cause: (dir: string) => string | undefined]
	> = [
		[
			'by throwing',
			IN_WORKER + "if (!isMainThread) throw new TypeError('the preload threw');\n",
			1,
			() => 'the preload threw'
		],
		['by exiting', IN_WORKER + 'if (!isMainThread) process.exit(3);\n', 3, () => undefined],
		[
			'by importing a component',
			IN_WORKER + "if (!isMainThread) await import('./Pre.svelte');\n",
			1,
			(dir) =>
				`${join(dir, 'Pre.svelte')} needs the Svelte config, which is still loading: the Vite config's imports reach it`
		]
	];
	test.each(cases)(
		'%s fails each load without waiting',
		(_label, preload, code, to_cause) => {
			const dir = write_project({
				'vite.config.js': to_vite_config('{}'),
				'Pre.svelte': '<p>pre</p>\n',
				'A.svelte': '<p>a</p>\n',
				'B.svelte': '<p>b</p>\n',
				'preload.js': preload,
				'main.js': to_import_script(['./A.svelte', './B.svelte'])
			});
			const args = spawn_with_loader_args(LOADER_SOURCE_PATH, join(dir, 'main.js'), [], undefined);
			args.splice(args.length - 1, 0, '--import', pathToFileURL(join(dir, 'preload.js')).href);
			const started = performance.now();
			const [a, b] = run(dir, args);
			assert.isBelow(performance.now() - started, TIMEOUT / 2);
			assert.strictEqual(
				a.message,
				`Gro's loader worker exited with code ${code} before loading ${join(dir, 'A.svelte')}`
			);
			assert.strictEqual(a.cause, to_cause(dir));
			assert.strictEqual(
				b.message,
				`Gro's loader worker exited with code ${code} before loading ${join(dir, 'B.svelte')}`
			);
		},
		TIMEOUT
	);
});

test(
	'the `experimental` compiler options reach a `.svelte.ts` module, as they do a component',
	() => {
		const dir = write_project({
			'vite.config.js': to_vite_config('{compilerOptions: {experimental: {async: true}}}'),
			'src/m.svelte.ts':
				'export const load = async (a: number) => {\n\tconst b = $derived(await a);\n\treturn b;\n};\n',
			'src/C.svelte': '<script>\n\tconst b = $derived(await 1);\n</script>\n{b}\n',
			'main.js': to_import_script(['./src/C.svelte', './src/m.svelte.ts'])
		});
		assert.deepEqual(run_script(dir, 'main.js'), [{ ok: ['default'] }, { ok: ['load'] }]);
	},
	TIMEOUT
);

test(
	"an error whose message can't cross to the loading thread is answered, not waited out",
	() => {
		const dir = write_project({
			'vite.config.js': to_vite_config(
				"{preprocess: {name: 'p', markup: () => { throw Object.assign(Error(), {message: () => 1}); }}}"
			),
			'src/C.svelte': '<p>c</p>\n',
			'main.js': to_import_script(['./src/C.svelte'])
		});
		const [{ name, message }] = run_script(dir, 'main.js');
		assert.deepEqual({ name, message }, { name: 'Error', message: '() => 1' });
	},
	TIMEOUT
);

describe('the env declarations', () => {
	const ENV_PRELUDE = "import {defineEnvVars} from '@sveltejs/kit/env';\n";
	const ENV_VARIABLES = 'export const variables = defineEnvVars({A: {public: true}});\n';
	const MAIN = `import {A} from '$app/env/public';\nconsole.log(JSON.stringify(A));\n`;

	test(
		'load with top-level await',
		() => {
			const dir = write_project({
				'vite.config.js': to_vite_config('{}'),
				'src/env.ts': ENV_PRELUDE + 'await Promise.resolve();\n' + ENV_VARIABLES,
				'main.js': MAIN
			});
			assert.strictEqual(run_script(dir, 'main.js', { A: 'a' }), 'a');
		},
		TIMEOUT
	);

	test(
		"refuse a name SvelteKit reserves, which can't be an export",
		() => {
			for (const name of ['delete', 'arguments', 'public']) {
				const dir = write_project({
					'vite.config.js': to_vite_config('{}'),
					'src/env.ts':
						ENV_PRELUDE + `export const variables = defineEnvVars({${name}: {public: true}});\n`,
					'main.js': to_import_script(['$app/env/public'])
				});
				assert.deepEqual(run_script(dir, 'main.js'), [
					{
						name: 'Error',
						message: `Invalid env var name "${name}" in ${join(dir, 'src/env.ts')}`
					}
				]);
			}
		},
		TIMEOUT
	);

	test(
		"export a var named like one of the shim's own bindings",
		() => {
			const names = ['__gro_env', '__gro_variables', '__gro_fs', '__gro__env'];
			const dir = write_project({
				'vite.config.js': to_vite_config('{}'),
				'src/env.ts':
					ENV_PRELUDE +
					`export const variables = defineEnvVars({${names.map((n) => `${n}: {public: true}`).join(', ')}});\n`,
				'main.js': `import * as m from '$app/env/public';\nconsole.log(JSON.stringify(m));\n`
			});
			const env = Object.fromEntries(names.map((n) => [n, `value of ${n}`]));
			assert.deepEqual(run_script(dir, 'main.js', env), env);
		},
		TIMEOUT
	);

	test(
		'can import `$app/paths`, but not the module they declare or a component',
		() => {
			const files = (env_import: string) => ({
				'vite.config.js': to_vite_config("{paths: {base: '/base'}}"),
				'src/env.ts': ENV_PRELUDE + env_import + ENV_VARIABLES,
				'src/C.svelte': '<p>c</p>\n',
				'main.js': to_import_script(['$app/env/public'])
			});
			const paths = write_project(
				files(
					"import {resolve} from '$app/paths';\nif (resolve('a') !== '/base/a') throw Error(resolve('a'));\n"
				)
			);
			assert.deepEqual(run_script(paths, 'main.js', { A: 'a' }), [{ ok: ['A'] }]);
			const circular = write_project(files("import '$app/env/public';\n"));
			assert.deepEqual(run_script(circular, 'main.js', { A: 'a' }), [
				{
					name: 'Error',
					message: `${join(circular, 'src/env.ts')} can't import $app/env/public - it declares the env vars that module exports`
				}
			]);
			const component = write_project(files("import './C.svelte';\n"));
			assert.deepEqual(run_script(component, 'main.js', { A: 'a' }), [
				{
					name: 'Error',
					message: `${join(component, 'src/C.svelte')} can't load inside Gro's loader worker, imported by a preprocessor or the env declarations`
				}
			]);
		},
		TIMEOUT
	);
});

test(
	'a `require()` passes through to Node untouched',
	() => {
		const dir = write_project({
			'a.json': '{"a": 1}',
			'b.cjs': "module.exports = {b: require('./a.json').a + 1};\n",
			'c.cts': 'module.exports = {c: 3 as number};\n',
			'd.ts': 'export const d: number = 4;\n',
			'main.js': `import {createRequire} from 'node:module';
const require = createRequire(import.meta.url);
const results = [require('./a.json').a, require('./b.cjs').b, require('./c.cts').c, require('./d.ts').d];
try {
	require('./missing.ts');
} catch (error) {
	results.push(error.code);
}
console.log(JSON.stringify(results));`
		});
		assert.deepEqual(run_script(dir, 'main.js'), [1, 2, 3, 4, 'MODULE_NOT_FOUND']);
	},
	TIMEOUT
);
