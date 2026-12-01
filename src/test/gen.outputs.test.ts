import { describe, test, assert, beforeEach, afterEach } from 'vitest';
import {
	existsSync,
	mkdirSync,
	mkdtempSync,
	readdirSync,
	readFileSync,
	realpathSync,
	rmSync,
	symlinkSync,
	writeFileSync
} from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import {
	analyze_gen_results,
	to_gen_result,
	validate_gen_outputs,
	write_gen_results,
	type GenResults
} from '#lib/gen.ts';
import type { FsPaths } from '#lib/fs_paths.ts';
import { TaskError } from '#lib/task_error.ts';
import { create_mock_logger, paths } from './test_helpers.ts';
import { create_project_fs_paths } from './fs_test_helpers.ts';

// hermetic: the `FsPaths` is over a sandbox project, so no gen output reaches the repo

let base: string;
let project: string;
let outside: string;
let fs_paths: FsPaths;

beforeEach(async () => {
	base = realpathSync(mkdtempSync(join(tmpdir(), 'gro-gen-outputs-')));
	project = join(base, 'project');
	outside = join(base, 'outside');
	mkdirSync(join(project, 'src/a'), { recursive: true });
	mkdirSync(outside);
	writeFileSync(join(outside, 'existing.txt'), 'outside');
	fs_paths = await create_project_fs_paths(project);
});

afterEach(() => {
	rmSync(base, { recursive: true, force: true });
});

const origin = (): string => join(project, 'src/a/x.gen.ts');

const to_results = (filename: string): GenResults => {
	const { files } = to_gen_result(origin(), { content: 'generated\n', filename }, paths.root);
	return {
		results: [],
		successes: [{ ok: true, id: origin(), files, elapsed: 0 }],
		failures: [],
		input_count: 1,
		output_count: files.length,
		elapsed: 0
	} as any;
};

const run_gen = async (filename: string): Promise<void> => {
	const results = to_results(filename);
	await write_gen_results(
		fs_paths,
		results,
		await analyze_gen_results(fs_paths, results),
		create_mock_logger()
	);
};

const assert_refused = async (promise: Promise<unknown>): Promise<void> => {
	try {
		await promise;
		assert.fail('expected a refusal');
	} catch (error) {
		assert.include(String(error), 'resolves outside the project');
	}
};

describe('gen outputs', () => {
	test('a relative filename climbing out of its directory but staying in the project is written', async () => {
		await run_gen('../elsewhere/y.ts');
		assert.strictEqual(readFileSync(join(project, 'src/elsewhere/y.ts'), 'utf8'), 'generated\n');
	});

	test('an absolute filename inside the project is written', async () => {
		await run_gen(join(project, 'src/abs.ts'));
		assert.strictEqual(readFileSync(join(project, 'src/abs.ts'), 'utf8'), 'generated\n');
	});

	test('an output outside the project is refused, relative or absolute, before any read or write', async () => {
		for (const filename of ['../../../outside/new.txt', join(outside, 'existing.txt')]) {
			// `--check` analyzes without writing, so the read is refused too
			await assert_refused(analyze_gen_results(fs_paths, to_results(filename)));
			await assert_refused(run_gen(filename));
		}
		assert.deepEqual(readdirSync(outside), ['existing.txt']);
		assert.strictEqual(readFileSync(join(outside, 'existing.txt'), 'utf8'), 'outside');
	});

	test('an output resolving to the project directory itself is refused as that', async () => {
		try {
			await analyze_gen_results(fs_paths, to_results('../..'));
			assert.fail('expected a refusal');
		} catch (error) {
			assert.include(String(error), 'resolves to the project directory itself');
		}
	});

	test("a refused output's name prints its control characters escaped", async () => {
		for (const filename of ['../../../outside/\x1b[2Jnew.txt', join(outside, '\x1b[2Jabs.txt')]) {
			try {
				await analyze_gen_results(fs_paths, to_results(filename));
				assert.fail('expected a refusal');
			} catch (error) {
				assert.notInclude(String(error), '\x1b[2J');
				assert.include(String(error), '\\u{1b}[2J');
				// named as the genfile is, relative to the project
				assert.include(String(error), '../outside/\\u{1b}[2J');
			}
		}
	});

	test('an output reaching outside through a symlink is refused', async () => {
		symlinkSync(outside, join(project, 'src/out'));
		symlinkSync(join(outside, 'existing.txt'), join(project, 'src/a/linked.ts'));
		await assert_refused(run_gen('../out/new.txt'));
		await assert_refused(run_gen('linked.ts'));
		assert.deepEqual(readdirSync(outside), ['existing.txt']);
		assert.strictEqual(readFileSync(join(outside, 'existing.txt'), 'utf8'), 'outside');
		assert.ok(!existsSync(join(outside, 'new.txt')));
	});
});

describe('gen output ids', () => {
	// built by `+`, since `join` would normalize them
	test('an absolute filename is normalized, so its `..` segments are resolved', () => {
		const { files } = to_gen_result(
			origin(),
			{ content: '', filename: project + '/src/a/../b/./c.ts' },
			paths.root
		);
		assert.deepEqual(
			files.map((f) => f.id),
			[join(project, 'src/b/c.ts')]
		);
	});

	test('an absolute filename naming its own genfile is refused, as a relative one is', () => {
		for (const filename of [origin(), project + '/src/b/../a/x.gen.ts', 'x.gen.ts']) {
			assert.throws(
				() => to_gen_result(origin(), { content: '', filename }, paths.root),
				'Gen origin and output file ids cannot be the same'
			);
		}
	});

	test("a genfile writing one output twice is refused, the path's control characters escaped", () => {
		const filename = 'a\x1b[2Jb.ts';
		try {
			to_gen_result(
				origin(),
				[
					{ content: '', filename },
					{ content: '', filename }
				],
				project
			);
			assert.fail('expected a refusal');
		} catch (error) {
			assert.include(String(error), 'Duplicate gen file id: ');
			assert.include(String(error), './src/a/a\\u{1b}[2Jb.ts');
			assert.notInclude(String(error), '\x1b[2J');
		}
	});
});

describe('validate_gen_outputs', () => {
	const success = (origin_id: string, filenames: Array<string>) => {
		const files = filenames.flatMap(
			(filename) => to_gen_result(origin_id, { content: '', filename }, project).files
		);
		return { ok: true as const, id: origin_id, files, elapsed: 0 };
	};
	const to_gen_results = (successes: Array<ReturnType<typeof success>>): GenResults => ({
		results: successes,
		successes,
		failures: [],
		input_count: successes.length,
		output_count: successes.reduce((n, r) => n + r.files.length, 0),
		elapsed: 0
	});

	test('passes outputs that no two genfiles share', () => {
		validate_gen_outputs(
			to_gen_results([
				success(join(project, 'src/a.gen.ts'), ['a.ts', 'shared_dir/a.ts']),
				success(join(project, 'src/b.gen.ts'), ['b.ts', 'shared_dir/b.ts'])
			]),
			project
		);
	});

	test('refuses an output two genfiles write, naming the path and both genfiles', () => {
		try {
			validate_gen_outputs(
				to_gen_results([
					success(join(project, 'src/a.gen.ts'), ['b.ts', 'a_only.ts']),
					success(join(project, 'src/b.gen.ts'), ['b.ts']),
					// the same path spelled absolute with `..` is the same output
					success(join(project, 'src/sub/c.gen.ts'), [project + '/src/sub/../c_and_d.ts']),
					success(join(project, 'src/d.gen.ts'), ['c_and_d.ts'])
				]),
				project
			);
			assert.fail('expected a refusal');
		} catch (error) {
			assert.ok(error instanceof TaskError);
			assert.include(error.message, 'More than one genfile writes the same output');
			assert.include(error.message, './src/b.ts from ./src/a.gen.ts and ./src/b.gen.ts');
			assert.include(error.message, './src/c_and_d.ts from ./src/sub/c.gen.ts and ./src/d.gen.ts');
			assert.notInclude(error.message, 'a_only');
		}
	});
});
