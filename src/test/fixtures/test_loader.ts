// Test script to verify the custom loader works correctly
// This runs in a separate Node.js process with the loader active

import { join, resolve } from 'node:path';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';

const JSON_FIXTURE = 'src/test/fixtures/modules/some_test_json.json';
const JSON_WITHOUT_EXTENSION_FIXTURE = 'src/test/fixtures/modules/some_test_json_without_extension';

// let passed = 0;
let failed = 0;

const assert = (condition: boolean, message: string) => {
	if (condition) {
		// console.log(`✓ ${message}`);
		// passed++;
	} else {
		console.error(`✗ ${message}`);
		failed++;
	}
};

const assert_equal = (actual: any, expected: any, message: string) => {
	const condition = JSON.stringify(actual) === JSON.stringify(expected);
	assert(
		condition,
		message +
			(condition ? '' : ` (got ${JSON.stringify(actual)}, expected ${JSON.stringify(expected)})`)
	);
};

// a specifier typecheck can't see, for imports that must fail
const unchecked = (specifier: string): string => specifier;

const run_tests = async () => {
	// console.log('Testing custom loader...\n');

	// Test 1: Import .js
	try {
		const imported = await import(resolve('src/test/fixtures/modules/some_test_js.js'));
		assert(imported && imported.a === 'ok', 'import .js works');
	} catch (error) {
		assert(false, `import .js failed: ${error.message}`);
	}

	// Test 1b: a `.js` specifier naming a missing file is refused, not mapped to its `.ts` sibling
	try {
		await import(resolve('src/test/fixtures/modules/some_test_ts.js'));
		assert(false, 'import .js for a .ts file should fail but succeeded');
	} catch (error) {
		assert(
			error.message.includes("but '") && error.message.includes('some_test_ts.ts'),
			`import .js for a .ts file fails naming the .ts file (got ${error.message})`
		);
	}

	// Test 1c: an extensionless specifier is refused, not probed
	try {
		await import(resolve('src/test/fixtures/modules/some_test_ts'));
		assert(false, 'extensionless import should fail but succeeded');
	} catch (error) {
		assert(
			error.message.includes('write the real extension'),
			`extensionless import fails with the fix (got ${error.message})`
		);
	}

	// Test 1d: a subpath import naming the real file resolves through package.json `imports`
	try {
		const imported = await import('#lib/constants.ts');
		assert(typeof imported.TS_MATCHER === 'object', 'import #lib/*.ts works');
	} catch (error) {
		assert(false, `import #lib/*.ts failed: ${error.message}`);
	}

	// Test 1e: a subpath import naming `.js` for a `.ts` file fails with the fix, never retried
	try {
		await import('#lib/constants.js');
		assert(false, 'import #lib/*.js for a .ts file should fail but succeeded');
	} catch (error) {
		assert(
			error.code === 'ERR_MODULE_NOT_FOUND' &&
				error.message.includes(
					"; '#lib/constants.ts' exists; write the real extension (.js never maps to .ts)"
				),
			`import #lib/*.js for a .ts file fails naming the .ts file (got ${error.message})`
		);
	}

	// Test 2: Import .ts
	try {
		const imported = await import(resolve('src/test/fixtures/modules/some_test_ts.ts'));
		assert(imported && imported.a === 'ok', 'import .ts works');
	} catch (error) {
		assert(false, `import .ts failed: ${error.message}`);
	}

	// Test 3: Import raw .ts
	try {
		const path = resolve('src/test/fixtures/modules/some_test_ts.ts');
		const imported = await import(path + '?raw');
		const expected = readFileSync(path, 'utf8');
		assert_equal(imported.default, expected, 'import raw .ts works');
	} catch (error) {
		assert(false, `import raw .ts failed: ${error.message}`);
	}

	// Test 4: Import .json with attribute
	try {
		const path = resolve(JSON_FIXTURE);
		const imported = await import(path, { with: { type: 'json' } });
		const expected = JSON.parse(readFileSync(path, 'utf8'));
		assert(imported && imported.default.a === 'ok', 'import .json with attribute works');
		assert_equal(imported.default, expected, 'import .json content matches');
	} catch (error) {
		assert(false, `import .json with attribute failed: ${error.message}`);
	}

	// Test 5: Import json without .json extension
	try {
		const path = resolve(JSON_WITHOUT_EXTENSION_FIXTURE);
		const imported = await import(path, { with: { type: 'json' } });
		const expected = JSON.parse(readFileSync(path, 'utf8'));
		assert(
			imported?.default.some_test_json_without_extension,
			'import json without extension works'
		);
		assert_equal(imported.default, expected, 'import json without extension content matches');
	} catch (error) {
		assert(false, `import json without extension failed: ${error.message}`);
	}

	// Test 6: Fail to import .json without attribute (should fail)
	try {
		await import(resolve(JSON_FIXTURE));
		assert(false, 'import .json without attribute should fail but succeeded');
	} catch (_error) {
		assert(true, 'import .json without attribute correctly fails');
	}

	// Test 7: Import raw .css
	try {
		const path = resolve('src/test/fixtures/modules/some_test_css.css');
		const imported = await import(path);
		const expected = readFileSync(path, 'utf8');
		assert(typeof imported.default === 'string', 'import raw .css returns string');
		assert_equal(imported.default, expected, 'import raw .css content matches');
	} catch (error) {
		assert(false, `import raw .css failed: ${error.message}`);
	}

	// Test 8: Import .svelte
	try {
		const imported = await import(resolve('src/test/fixtures/modules/SomeTestSvelte.svelte'));
		assert(imported && imported.a === 'ok', 'import .svelte works');
	} catch (error) {
		assert(false, `import .svelte failed: ${error.message}`);
	}

	// Test 9: Import raw .svelte
	try {
		const path = resolve('src/test/fixtures/modules/SomeTestSvelte.svelte');
		const imported = await import(path + '?raw');
		const expected = readFileSync(path, 'utf8');
		assert_equal(imported.default, expected, 'import raw .svelte works');
	} catch (error) {
		assert(false, `import raw .svelte failed: ${error.message}`);
	}

	// Test 10: Import .svelte.js
	try {
		const imported = await import(
			resolve('src/test/fixtures/modules/some_test_svelte_js.svelte.js')
		);
		assert(imported?.SomeTestSvelteJs, 'import .svelte.js works');
		const instance = new imported.SomeTestSvelteJs();
		assert(instance.a === 'ok', 'import .svelte.js instance works');
	} catch (error) {
		assert(false, `import .svelte.js failed: ${error.message}`);
	}

	// Test 11: Import .svelte.ts
	try {
		const imported = await import(
			resolve('src/test/fixtures/modules/some_test_svelte_ts.svelte.ts')
		);
		assert(imported?.SomeTestSvelteTs, 'import .svelte.ts works');
		const instance = new imported.SomeTestSvelteTs();
		assert(instance.a === 'ok', 'import .svelte.ts instance works');
	} catch (error) {
		assert(false, `import .svelte.ts failed: ${error.message}`);
	}

	// Test 11b: `.svelte.` as an infix, like `state.svelte.test.ts`, compiles runes too
	try {
		const imported = await import(
			resolve('src/test/fixtures/modules/some_test_svelte_infix.svelte.module.ts')
		);
		assert(imported?.SomeTestSvelteInfix, 'import .svelte.*.ts works');
		const instance = new imported.SomeTestSvelteInfix();
		assert(instance.a === 'ok', 'import .svelte.*.ts instance works');
	} catch (error) {
		assert(false, `import .svelte.*.ts failed: ${error.message}`);
	}

	// Test 12: An ESM file inside `node_modules` that statically imports a CJS sibling and
	// reads its `default`, the pattern of `ws/wrapper.mjs`; Node synthesizes that `default` only
	// when the sibling loads as CommonJS, so the resolve hook must not force `format: 'module'` on
	// it. We mint
	// the fixture into a `node_modules/` under the OS temp directory at test time so the path
	// contains `/node_modules/` (which is what triggers the resolve hook's node_modules branch)
	// without depending on any third-party package's internal layout or writing the project's.
	const temp_dir = mkdtempSync(join(tmpdir(), 'gro_loader_test_'));
	try {
		const fixture_dir = join(temp_dir, 'node_modules', 'esm_imports_cjs');
		mkdirSync(fixture_dir, { recursive: true });
		writeFileSync(
			`${fixture_dir}/index.mjs`,
			"import x from './sibling.cjs';\nexport default x;\n"
		);
		writeFileSync(`${fixture_dir}/sibling.cjs`, "module.exports = {value: 'ok'};\n");
		const imported = await import(`${fixture_dir}/index.mjs`);
		assert(imported.default?.value === 'ok', 'node_modules ESM imports CJS sibling default works');
	} catch (error) {
		assert(false, `node_modules esm-imports-cjs default failed: ${error.message}`);
	} finally {
		rmSync(temp_dir, { recursive: true, force: true });
	}

	// Test 12b: `?raw` is a real URL query, as Node gives it, and the raw import loads the file's text
	try {
		const raw_url = import.meta.resolve('./modules/some_test_ts.ts?raw');
		assert_equal(
			raw_url,
			new URL('./modules/some_test_ts.ts', import.meta.url).href + '?raw',
			'import.meta.resolve keeps `?raw` as a query'
		);
		const imported = await import(unchecked('./modules/some_test_ts.ts?raw'));
		assert_equal(
			imported.default,
			readFileSync(resolve('src/test/fixtures/modules/some_test_ts.ts'), 'utf8'),
			'import of a relative `.ts?raw` specifier loads the text'
		);
	} catch (error) {
		assert(false, `\`?raw\` as a query failed: ${error.message}`);
	}

	// Test 13: `import.meta.resolve` returns the URL of a path that doesn't load, as Node does,
	// from the refusal's `code` and `url`, while importing it still fails with the fix
	try {
		const missing_url = new URL('./missing_loader_fixture.ts', import.meta.url).href;
		assert_equal(
			import.meta.resolve('./missing_loader_fixture.ts'),
			missing_url,
			'import.meta.resolve of a missing file returns its URL'
		);
		assert_equal(
			import.meta.resolve('./modules/'),
			new URL('./modules/', import.meta.url).href,
			'import.meta.resolve of a directory returns its URL'
		);
	} catch (error) {
		assert(false, `import.meta.resolve of a path that doesn't load failed: ${error.message}`);
	}
	try {
		await import(unchecked('./missing_loader_fixture.ts'));
		assert(false, 'importing a missing file should fail but succeeded');
	} catch (error) {
		assert(
			error.code === 'ERR_MODULE_NOT_FOUND' &&
				error.message.startsWith("cannot resolve './missing_loader_fixture.ts'"),
			`importing a missing file fails with gro's message (got ${error.message})`
		);
	}
	try {
		await import(unchecked('./modules/'));
		assert(false, 'importing a directory should fail but succeeded');
	} catch (error) {
		assert(
			error.code === 'ERR_UNSUPPORTED_DIR_IMPORT' &&
				error.message.startsWith("cannot resolve './modules/'"),
			`importing a directory fails with gro's message (got ${error.message})`
		);
	}

	// Test 14: a specifier starting with `.` but not `./` or `../` is bare, as in Node
	try {
		await import(unchecked('.hidden_loader_fixture.ts'));
		assert(false, 'importing a bare dot specifier should fail but succeeded');
	} catch (error) {
		assert(
			error.code === 'ERR_INVALID_MODULE_SPECIFIER',
			`a bare dot specifier fails as an invalid package name, not a missing path (got ${error.message})`
		);
	}

	// console.log(`\nResults: ${passed} passed, ${failed} failed`);
	if (failed > 0) {
		process.exit(1);
	}
};

run_tests().catch((_error) => {
	// console.error('Test runner failed:', error);
	process.exit(1);
});
