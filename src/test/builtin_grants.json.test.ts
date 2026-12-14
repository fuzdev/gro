import { test, assert } from 'vitest';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

import {
	GRO_BUILTIN_TASK_GRANTS,
	GRO_BUILTIN_TASK_SUMMARIES,
	GRO_CLI_GRANTS
} from '#lib/gro_builtin_tasks.ts';
import { get_schema_fields, unwrap_schema } from '@fuzdev/fuz_schema/introspect.ts';
import { paths } from './test_helpers.ts';

/*

`src/builtin_grants.json` is the grants table as gro reads it, natively,
with the builtins' summaries gro lists them by,
written by the same genfile as `GRO_CLI_GRANTS`, `GRO_BUILTIN_TASK_GRANTS`, and `GRO_BUILTIN_TASK_SUMMARIES`,
so `gro gen --check` holds each file to its render and this holds the two renders to each other.

*/

const read_json = (): Record<string, unknown> =>
	JSON.parse(readFileSync(join(paths.root, 'src/builtin_grants.json'), 'utf8'));

test('the JSON holds the TS table, deep, in its order', () => {
	const { cli, builtins } = read_json();
	// chai compares a null-prototype object of the TS table equal to a plain one
	assert.deepEqual(cli, GRO_CLI_GRANTS);
	assert.deepEqual(builtins, GRO_BUILTIN_TASK_GRANTS);
	// key order too, the builtins sorted by name, so the JSON reads as the TS table does
	assert.strictEqual(JSON.stringify(cli), JSON.stringify(GRO_CLI_GRANTS));
	assert.strictEqual(JSON.stringify(builtins), JSON.stringify(GRO_BUILTIN_TASK_GRANTS));
});

test('the JSON has only its description, the two tables, the args, the summaries, and the program needs', () => {
	assert.deepEqual(Object.keys(read_json()), [
		'description',
		'cli',
		'builtins',
		'args',
		'summaries',
		'program_needs'
	]);
});

test("the program needs pass git `check`'s list and cargo exact names, never a `CARGO_*` glob", () => {
	const { builtins, program_needs } = read_json() as {
		builtins: Record<string, { programs?: Record<string, { pass_env?: unknown }> }>;
		program_needs: Record<string, { match: string; pass_env: Array<string> }>;
	};
	assert.deepEqual(Object.keys(program_needs), ['git', 'cargo', 'rustup']);
	// what `check`'s `git_cli` row passes, so a task's git and `gro run`'s pass the same
	assert.deepEqual(program_needs.git!.pass_env, builtins.check!.programs!.git_cli!.pass_env);
	assert.deepEqual(program_needs.cargo!.pass_env, ['CARGO_HOME', 'CARGO_TARGET_DIR']);
	assert.deepEqual(program_needs.rustup!.pass_env, ['RUSTUP_HOME', 'RUSTUP_TOOLCHAIN']);
	// rustup's proxy is found by its file, whatever name runs it
	assert.strictEqual(program_needs.rustup!.match, 'file');
});

test('the summaries are the TS summaries, in their order, which gro lists the builtins in', () => {
	const { builtins, summaries } = read_json() as {
		builtins: Record<string, unknown>;
		summaries: Record<string, string>;
	};
	assert.strictEqual(JSON.stringify(summaries), JSON.stringify(GRO_BUILTIN_TASK_SUMMARIES));
	assert.deepEqual(Object.keys(summaries), Object.keys(builtins));
	// gro reads them into a map sorted by name, so the listing's order is sorted too
	const names = Object.keys(summaries);
	assert.deepEqual(names, [...names].sort());
});

test("the args are each builtin's `Args`, a boolean's default or `null`", async () => {
	const { builtins, args } = read_json() as {
		builtins: Record<string, unknown>;
		args: Record<string, Record<string, boolean | null> | null>;
	};
	assert.deepEqual(Object.keys(args), Object.keys(builtins));
	for (const name of Object.keys(builtins)) {
		const { task } = await import(`#lib/${name}.task.ts`);
		const record = args[name];
		if (!task.Args) {
			assert.isNull(record, name);
			continue;
		}
		assert.isNotNull(record, name);
		const fields = get_schema_fields(task.Args);
		assert.deepEqual(
			Object.keys(record!),
			fields.map((f) => f.name),
			name
		);
		for (const field of fields) {
			const expected = unwrap_schema(field.schema).kind === 'boolean' ? field.default : null;
			assert.strictEqual(record![field.name], expected, `${name}: ${field.name}`);
		}
	}
	// `check`'s steps, each on by default with its `no-` dual, and `build` off
	const check = args.check!;
	assert.include(check, { test: true, 'no-test': false, gen: true, build: false });
});

test('`gen` grants `HOME`, which a genfile building its `FsPaths` reads, as gro reads the table', () => {
	const { builtins } = read_json() as { builtins: Record<string, { env?: Array<string> }> };
	assert.deepEqual(builtins.gen!.env, ['HOME']);
	assert.deepEqual(GRO_BUILTIN_TASK_GRANTS.gen!.env, ['HOME']);
});
