import { test, assert } from 'vitest';
import { chmodSync, mkdirSync, mkdtempSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import {
	find_task_file_for_input,
	to_printed_task_command,
	to_task_path_hint,
	to_task_path_without_verb_message
} from '#lib/internal/task_hints.ts';
import { create_project_fs_paths, require_modes_bind } from '../fs_test_helpers.ts';

// the tests run in Gro's own repo, the project of these `FsPaths`
const fs_paths = await create_project_fs_paths(process.cwd());

test('a printed command quotes a path for a shell and leaves a builtin name', () => {
	assert.strictEqual(to_printed_task_command('check'), 'gro check');
	assert.strictEqual(to_printed_task_command('src/a.task.ts'), 'gro task src/a.task.ts');
	assert.strictEqual(to_printed_task_command('src/a b.task.ts'), "gro task 'src/a b.task.ts'");
});

test('a hint names the task file an input likely meant and the directory it lists', async () => {
	assert.strictEqual(
		await find_task_file_for_input('src/lib/check', fs_paths),
		'src/lib/check.task.ts'
	);
	assert.strictEqual(
		await to_task_path_hint('src/lib/check', fs_paths),
		'Run the task file with `gro task src/lib/check.task.ts`.'
	);
	assert.strictEqual(
		await to_task_path_hint('src/lib', fs_paths),
		"List the directory's tasks with `gro task src/lib`."
	);
	assert.strictEqual(await to_task_path_hint('src/lib', fs_paths, false), null);
	assert.strictEqual(
		await to_task_path_hint('src/no_such_dir/x', fs_paths),
		'Nothing is at `src/no_such_dir/x`, `src/no_such_dir/x.task.ts`, or `src/no_such_dir/x.task.js`.'
	);
	// a path through a file names nothing
	assert.strictEqual(
		await to_task_path_hint('package.json/x', fs_paths),
		'Nothing is at `package.json/x`, `package.json/x.task.ts`, or `package.json/x.task.js`.'
	);
});

test('a hint stats a path outside the project as one inside it', async () => {
	const dir = mkdtempSync(join(tmpdir(), 'gro_task_hints_'));
	try {
		writeFileSync(join(dir, 'greet.task.ts'), '');
		assert.strictEqual(
			await to_task_path_hint(join(dir, 'greet'), fs_paths),
			`Run the task file with \`gro task ${join(dir, 'greet')}.task.ts\`.`
		);
		assert.strictEqual(
			await to_task_path_hint(dir, fs_paths),
			`List the directory's tasks with \`gro task ${dir}\`.`
		);
	} finally {
		rmSync(dir, { recursive: true });
	}
});

test("a path that can't be read gets no hint, as what's there isn't known", async () => {
	require_modes_bind();
	const dir = mkdtempSync(join(tmpdir(), 'gro_task_hints_'));
	const locked = join(dir, 'locked');
	mkdirSync(locked);
	writeFileSync(join(locked, 'greet.task.ts'), '');
	// a task file likely meant, whose target can't be read
	symlinkSync(join(locked, 'greet.task.ts'), join(dir, 'linked.task.ts'));
	chmodSync(locked, 0o000);
	try {
		for (const input of [join(locked, 'greet'), join(locked, 'greet') + '/', join(dir, 'linked')]) {
			assert.strictEqual(await to_task_path_hint(input, fs_paths), null, input);
			assert.strictEqual(
				await to_task_path_without_verb_message(input, fs_paths),
				`\`${input}\` is a path, not a builtin name: task paths end in \`.task.ts\` or \`.task.js\`.`
			);
		}
	} finally {
		chmodSync(locked, 0o700);
		rmSync(dir, { recursive: true });
	}
});

test('a path in a hint is quoted for a shell in a command and escaped where named alone', async () => {
	const dir = mkdtempSync(join(tmpdir(), 'gro task hints '));
	try {
		writeFileSync(join(dir, 'a b\u001b[2J.task.ts'), '');
		// the temporary directory's name holds no quote or backslash, so the whole path quotes as one
		assert.strictEqual(
			await to_task_path_hint(join(dir, 'a b\u001b[2J'), fs_paths),
			`Run the task file with \`gro task '${dir}/a b\\u{1b}[2J.task.ts'\`.`
		);
		assert.strictEqual(
			await to_task_path_hint(dir, fs_paths),
			`List the directory's tasks with \`gro task '${dir}'\`.`
		);
	} finally {
		rmSync(dir, { recursive: true });
	}
	assert.strictEqual(
		await to_task_path_hint('src/no such\u001b[2J/x', fs_paths),
		'Nothing is at `src/no such\\u{1b}[2J/x`, `src/no such\\u{1b}[2J/x.task.ts`, ' +
			'or `src/no such\\u{1b}[2J/x.task.js`.'
	);
	assert.strictEqual(
		await to_task_path_hint('src/no such\u001b[2J/', fs_paths),
		'Nothing is at `src/no such\\u{1b}[2J/`.'
	);
	assert.strictEqual(
		await to_task_path_without_verb_message('src/a b\u001b.task.ts', fs_paths),
		"`src/a b\\u{1b}.task.ts` is a path: run a task file with `gro task 'src/a b\\u{1b}.task.ts'`."
	);
	assert.strictEqual(
		await to_task_path_without_verb_message('src/a b\u001b/x', fs_paths),
		'`src/a b\\u{1b}/x` is a path, not a builtin name. ' +
			'Nothing is at `src/a b\\u{1b}/x`, `src/a b\\u{1b}/x.task.ts`, or `src/a b\\u{1b}/x.task.js`.'
	);
});
