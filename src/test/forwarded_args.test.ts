import { args_parse, argv_parse } from '@fuzdev/fuz_util/args.ts';
import * as s from '@fuzdev/fuz_schema/schema.ts';
import { meta } from '@fuzdev/fuz_schema/meta.ts';
import { describe, test, expect } from 'vitest';
import { resolve } from 'node:path';

import { to_raw_rest_args, to_task_args } from '#lib/task_args.ts';
import {
	has_forwarded_flag,
	merge_forwarded_args,
	to_forwarded_args,
	to_forwarded_args_by_command,
	to_forwarded_argv,
	to_forwarded_flag_value,
	to_implicit_rest_args,
	to_unread_flag_sections
} from '#lib/forwarded_args.ts';
import { TaskError } from '#lib/task_error.ts';
import { create_project_fs_paths } from './fs_test_helpers.ts';
import { to_task_path_without_verb_message } from '#lib/internal/task_hints.ts';

const fs_paths = await create_project_fs_paths(process.cwd());

describe('to_forwarded_args_by_command', () => {
	test('parses only gro sections, keyed by the task', async () => {
		const raw_rest_args = to_raw_rest_args([
			'a',
			'--d',
			'--',
			'--',
			'eslint',
			'a',
			'--b',
			'c',
			'--',
			'gro',
			'a',
			'--a',
			'--',
			'gro',
			'b',
			'-t2',
			't2a',
			'--t2',
			't2b',
			'--t222',
			'2',
			'--',
			'groc',
			'--m',
			'--',
			'gro',
			'd',
			'-b',
			'a',
			'--c',
			'4',
			'--',
			'gro',
			'd',
			'-b',
			'a',
			'--c',
			'5'
		]);
		expect(await to_forwarded_args_by_command(raw_rest_args, fs_paths)).toEqual({
			'gro a': { a: true },
			'gro b': { '2': 't2a', t: true, t2: 't2b', t222: 2 },
			'gro d': { b: 'a', c: 5 }
		});
		expect(await to_forwarded_args('gro b', raw_rest_args, fs_paths)).toEqual({
			'2': 't2a',
			t: true,
			t2: 't2b',
			t222: 2
		});
	});

	test('skips sections without a command and tool sections', async () => {
		const raw_rest_args = to_raw_rest_args('test -- --flag -- eslint --fix'.split(' '));
		expect(await to_forwarded_args_by_command(raw_rest_args, fs_paths)).toEqual({});
	});

	test('throws when gro without taskname', async () => {
		const raw_rest_args = to_raw_rest_args('test -- gro'.split(' '));
		await expect(to_forwarded_args_by_command(raw_rest_args, fs_paths)).rejects.toThrow(TaskError);
		await expect(to_forwarded_args_by_command(raw_rest_args, fs_paths)).rejects.toThrow(
			'Malformed args following a `--`. Expected gro taskname'
		);
	});

	test('keys `gro task` by the normalized path after it', async () => {
		const raw_rest_args = to_raw_rest_args(
			'check -- gro task ./src/lib/a.task.ts --b -- gro task src/c.task.ts --d'.split(' ')
		);
		expect(await to_forwarded_args_by_command(raw_rest_args, fs_paths)).toEqual({
			'gro task src/lib/a.task.ts': { b: true },
			'gro task src/c.task.ts': { d: true }
		});
		const absolute = to_raw_rest_args(['check', '--', 'gro', 'task', resolve('x.task.ts')]);
		expect(Object.keys(await to_forwarded_args_by_command(absolute, fs_paths))).toEqual([
			'gro task x.task.ts'
		]);
		// a path shaped like a builtin name keys `gro task`, never the builtin's args
		const bare = to_raw_rest_args('check -- gro task test --a'.split(' '));
		expect(await to_forwarded_args_by_command(bare, fs_paths)).toEqual({
			'gro task test': { a: true }
		});
	});

	test('throws when `gro task` has no path', async () => {
		const raw_rest_args = to_raw_rest_args('check -- gro task --b'.split(' '));
		await expect(to_forwarded_args_by_command(raw_rest_args, fs_paths)).rejects.toThrow(TaskError);
		await expect(to_forwarded_args_by_command(raw_rest_args, fs_paths)).rejects.toThrow(
			'Malformed args following a `--`. Expected a path after `gro task`'
		);
		// the section echoed as a shell reads it back, its controls escaped
		await expect(
			to_forwarded_args_by_command(['--', 'gro', 'task', '--b', 'a b\u001b[2J'], fs_paths)
		).rejects.toThrow("Expected a path after `gro task`: `gro task --b 'a b\\u{1b}[2J'`");
		await expect(to_forwarded_args_by_command(['--', 'gro', "--it's"], fs_paths)).rejects.toThrow(
			"Expected gro taskname: `gro '--it'\\''s'`"
		);
	});

	test('a path without `gro task` throws the CLI hint, naming only a task file to run', async () => {
		for (const [input, message] of [
			[
				'src/lib/x.task.ts',
				'`src/lib/x.task.ts` is a path: run a task file with `gro task src/lib/x.task.ts`.'
			],
			// a forwarded section can't list, so a directory gets no listing hint
			[
				'src/lib',
				'`src/lib` is a path, not a builtin name: task paths end in `.task.ts` or `.task.js`.'
			],
			[
				'src/lib/check',
				'`src/lib/check` is a path, not a builtin name. Run the task file with `gro task src/lib/check.task.ts`.'
			]
		] as const) {
			const raw_rest_args = to_raw_rest_args(['check', '--', 'gro', input, '--a']);
			await expect(to_forwarded_args_by_command(raw_rest_args, fs_paths)).rejects.toThrow(
				TaskError
			);
			await expect(to_forwarded_args_by_command(raw_rest_args, fs_paths)).rejects.toThrow(message);
		}
		expect(await to_task_path_without_verb_message('src/lib', fs_paths)).toContain(
			"List the directory's tasks with `gro task src/lib`."
		);
	});

	test('a forwarded flag replacing the positional args is a usage error', async () => {
		const raw_rest_args = to_raw_rest_args('check -- gro test --no-_'.split(' '));
		await expect(to_forwarded_args_by_command(raw_rest_args, fs_paths)).rejects.toThrow(TaskError);
		// a tool's section is never parsed
		expect(
			to_forwarded_argv('vitest', to_raw_rest_args('test -- vitest --no-_'.split(' ')))
		).toEqual(['--no-_']);
	});

	test('throws when gro with only flags', async () => {
		const raw_rest_args = to_raw_rest_args('test -- gro --flag'.split(' '));
		await expect(to_forwarded_args_by_command(raw_rest_args, fs_paths)).rejects.toThrow(
			'Malformed args following a `--`. Expected gro taskname'
		);
	});
});

describe('to_forwarded_argv', () => {
	const forward = (...section: Array<string>): Array<string> =>
		to_forwarded_argv('tool', to_raw_rest_args(['x', '--', 'tool', ...section]));

	test('passes the text verbatim, unlike a parse and serialize', () => {
		const cases: Array<Array<string>> = [
			['--no-cache'],
			['--max-warnings', '-1'],
			['--grep', '-foo'],
			['--port', '0123'],
			['--version', '1.10'],
			['--id', '1e3'],
			['--x='],
			['--x', ''],
			['a', '--b', 'c', '-def', '--no-g=1']
		];
		for (const section of cases) {
			expect(forward(...section)).toEqual(section);
		}
	});

	test('returns an empty array without a section for the command', () => {
		expect(to_forwarded_argv('tool', to_raw_rest_args(['x']))).toEqual([]);
		expect(forward()).toEqual([]);
		expect(to_forwarded_argv('tsc', to_raw_rest_args('x -- eslint --fix'.split(' ')))).toEqual([]);
	});

	test('reads the section of its command among several, the last when repeated', () => {
		const raw_rest_args = to_raw_rest_args(
			'x -- --implicit -- eslint --fix -- gro test --a -- tsc -b -- eslint --cache'.split(' ')
		);
		expect(to_forwarded_argv('eslint', raw_rest_args)).toEqual(['--cache']);
		expect(to_forwarded_argv('tsc', raw_rest_args)).toEqual(['-b']);
	});

	test('a command named only as a later arg is no section', () => {
		const raw_rest_args = to_raw_rest_args('x -- --tool eslint --fix'.split(' '));
		expect(to_forwarded_argv('eslint', raw_rest_args)).toEqual([]);
	});
});

describe('to_forwarded_flag_value', () => {
	test('reads the value of each form', () => {
		expect(to_forwarded_flag_value(['--output', 'a'], 'output', 'o')).toBe('a');
		expect(to_forwarded_flag_value(['--output=a'], 'output', 'o')).toBe('a');
		expect(to_forwarded_flag_value(['--output='], 'output', 'o')).toBe('');
		expect(to_forwarded_flag_value(['-o', 'a'], 'output', 'o')).toBe('a');
		expect(to_forwarded_flag_value(['-oa'], 'output', 'o')).toBe('a');
	});

	test('the last one wins', () => {
		expect(to_forwarded_flag_value(['-o', 'a', '--x', '--output=b'], 'output', 'o')).toBe('b');
		expect(to_forwarded_flag_value(['--output=b', '-oc'], 'output', 'o')).toBe('c');
	});

	test('null when absent or without a value', () => {
		expect(to_forwarded_flag_value(['-wo', 'd'], 'output', 'o')).toBe(null); // groups aren't read
		expect(to_forwarded_flag_value([], 'output', 'o')).toBe(null);
		expect(to_forwarded_flag_value(['--outputs', 'a', '-x', 'o'], 'output', 'o')).toBe(null);
		expect(to_forwarded_flag_value(['-oa'], 'output')).toBe(null);
		expect(to_forwarded_flag_value(['--output'], 'output', 'o')).toBe(null);
	});
});

describe('has_forwarded_flag', () => {
	test('matches the long forms', () => {
		for (const arg of [
			'--max-warnings',
			'--max-warnings=1',
			'--no-max-warnings',
			'--no-max-warnings=x'
		]) {
			expect(has_forwarded_flag(['a', arg, 'b'], 'max-warnings')).toBe(true);
		}
	});

	test('ignores other flags, values, and positionals', () => {
		for (const argv of [
			['--max-warnings-x'],
			['--max'],
			['max-warnings'],
			['-max-warnings'],
			['--grep', 'max-warnings'],
			['--x=--max-warnings']
		]) {
			expect(has_forwarded_flag(argv, 'max-warnings')).toBe(false);
		}
	});

	test('matches case-insensitively when asked', () => {
		expect(has_forwarded_flag(['--noemit'], 'noEmit')).toBe(false);
		expect(has_forwarded_flag(['--noemit'], 'noEmit', true)).toBe(true);
		expect(has_forwarded_flag(['--NOEMIT=false'], 'noEmit', true)).toBe(true);
	});

	test('a one-character name matches a short flag starting with it', () => {
		expect(has_forwarded_flag(['-o'], 'o')).toBe(true);
		expect(has_forwarded_flag(['-odist'], 'o')).toBe(true);
		expect(has_forwarded_flag(['--o'], 'o')).toBe(true);
		expect(has_forwarded_flag(['--no-o'], 'o')).toBe(true);
		expect(has_forwarded_flag(['-wo'], 'o')).toBe(false);
		expect(has_forwarded_flag(['-'], 'o')).toBe(false);
		expect(has_forwarded_flag(['-o'], 'output')).toBe(false);
	});
});

describe('to_unread_flag_sections', () => {
	const unread = (rest: string, reads_first_section = false): Array<Array<string>> =>
		to_unread_flag_sections(rest === '' ? [] : rest.split(' '), reads_first_section);

	test('every section starting with a flag, in order, a lone `-` included', () => {
		expect(unread('-- --dry')).toEqual([['--dry']]);
		expect(unread('-- -u')).toEqual([['-u']]);
		expect(unread('-- - x')).toEqual([['-', 'x']]);
		expect(unread('-- --a -- vite --host -- -b c')).toEqual([['--a'], ['-b', 'c']]);
	});

	test('sections count by position, so an empty one moves the next past the first', () => {
		expect(unread('-- -- --dry')).toEqual([['--dry']]);
		expect(unread('-- -- --watch', true)).toEqual([['--watch']]);
		expect(unread('-- -- -- --dry --')).toEqual([['--dry']]);
	});

	test('the first section, when the task reads it, and only that one', () => {
		expect(unread('-- --watch', true)).toEqual([]);
		expect(unread('-- --watch -- --bail 1', true)).toEqual([['--bail', '1']]);
		expect(unread('-- vitest --x -- --bail', true)).toEqual([['--bail']]);
	});

	test("none for a tool's or a Gro task's section, or an empty one", () => {
		expect(unread('')).toEqual([]);
		expect(unread('--')).toEqual([]);
		expect(unread('-- --')).toEqual([]);
		expect(unread('-- vite --host -- eslint --fix')).toEqual([]);
		expect(unread('-- gro publish --dry')).toEqual([]);
		expect(unread('-- src/a.ts --check')).toEqual([]);
		expect(unread('-- x --dry -- gro check --watch -- y -z')).toEqual([]);
	});
});

describe('to_implicit_rest_args', () => {
	const implicit = (rest: string): Array<string> =>
		to_implicit_rest_args(rest === '' ? [] : rest.split(' '));

	test('the first section verbatim', () => {
		expect(implicit('-- --watch --coverage')).toEqual(['--watch', '--coverage']);
		expect(implicit('-- foo.test.ts --max-workers 01')).toEqual([
			'foo.test.ts',
			'--max-workers',
			'01'
		]);
	});

	test('only the first section', () => {
		expect(implicit('-- --watch -- eslint --fix')).toEqual(['--watch']);
		expect(implicit('-- -- --watch')).toEqual([]);
	});

	test("none for a first section of a gro task, while a tool's is left to its task", () => {
		expect(implicit('-- gro test --coverage')).toEqual([]);
		expect(implicit('-- --watch gro')).toEqual(['--watch', 'gro']);
		expect(implicit('-- vitest --watch')).toEqual(['vitest', '--watch']);
	});

	test('none without a `--`', () => {
		expect(implicit('')).toEqual([]);
		expect(implicit('--')).toEqual([]);
	});
});

test("a section's help and version flags reach a project task's tool, never refused here", () => {
	// a project task forwarding to `rg`, where `-v` inverts the match
	const raw_rest_args = to_raw_rest_args(['task', 'src/lib/x.task.ts', '--', 'rg', '-v', 'foo']);
	expect(raw_rest_args).toEqual(['--', 'rg', '-v', 'foo']);
	expect(to_forwarded_argv('rg', raw_rest_args)).toEqual(['-v', 'foo']);
	expect(
		to_implicit_rest_args(to_raw_rest_args(['task', 'x.task.ts', '--', '-h', '--help']))
	).toEqual(['-h', '--help']);
});

describe('to_forwarded_args', () => {
	test('returns args for a gro task command', async () => {
		const raw_rest_args = to_raw_rest_args('check -- gro test --fix'.split(' '));
		expect(await to_forwarded_args('gro test', raw_rest_args, fs_paths)).toEqual({ fix: true });
	});

	test('returns empty object for a tool or absent command', async () => {
		const raw_rest_args = to_raw_rest_args('check -- eslint --fix'.split(' '));
		expect(await to_forwarded_args('eslint', raw_rest_args, fs_paths)).toEqual({});
		expect(await to_forwarded_args('gro lint', raw_rest_args, fs_paths)).toEqual({});
	});
});

describe('merge_forwarded_args', () => {
	const ColorArgs = s.object({
		_: s.with_default_fn(s.array(s.string), () => []),
		color: meta(s.with_default(s.boolean, true), { aliases: ['c'] }),
		'no-color': meta(s.with_default(s.boolean, false), { aliases: ['C'] })
	});

	test('a forwarded flag wins a no-x pair against a later direct alias', async () => {
		// `gro x --color -C -- gro x --color`
		const argv = 'x --color -C -- gro x --color'.split(' ');
		const { args } = to_task_args(argv);
		const forwarded = await to_forwarded_args('gro x', to_raw_rest_args(argv), fs_paths);
		const merged = merge_forwarded_args(args, forwarded);
		expect(Object.keys(merged)).toEqual(['C', 'color']);
		const parsed = args_parse(merged, ColorArgs);
		expect(parsed.ok && parsed.value).toEqual({ _: [], color: true, 'no-color': false });
	});

	test('a forwarded no-x wins against a direct x', () => {
		const merged = merge_forwarded_args({ 'no-color': true, color: true }, { 'no-color': true });
		const parsed = args_parse(merged, ColorArgs);
		expect(parsed.ok && parsed.value).toEqual({ _: [], color: false, 'no-color': true });
	});

	test('a forwarded non-pair key overrides the direct value and keeps the others', () => {
		const args = { a: 1, b: 'x', c: true };
		const merged = merge_forwarded_args(args, { b: 'y', d: 4 });
		expect(merged).toEqual({ a: 1, b: 'y', c: true, d: 4 });
		expect(Object.keys(merged)).toEqual(['a', 'c', 'b', 'd']);
		expect(args).toEqual({ a: 1, b: 'x', c: true }); // not mutated
	});

	test('an own `__proto__` arg stays an own key', () => {
		const direct = argv_parse(['--__proto__', 'a']);
		const forwarded = argv_parse(['--__proto__', 'b']);
		const merged = merge_forwarded_args(direct, forwarded);
		expect(Object.hasOwn(merged, '__proto__')).toBe(true);
		expect(Object.getPrototypeOf(merged)).toBe(Object.prototype);
		expect(Object.getOwnPropertyDescriptor(merged, '__proto__')?.value).toBe('b');
		const kept = merge_forwarded_args(direct, {});
		expect(Object.getOwnPropertyDescriptor(kept, '__proto__')?.value).toBe('a');
	});

	test('with the schema a forwarded key overrides a direct one of any spelling of the same arg', () => {
		const Args = s.object({
			name: meta(s.optional(s.string), { aliases: ['n', 'nm'] }),
			other: meta(s.optional(s.string), { aliases: ['o'] })
		});
		for (const [direct, forwarded] of [
			['name', 'n'],
			['n', 'name'],
			['n', 'nm'],
			['n', 'n']
		] as const) {
			const merged = merge_forwarded_args({ [direct]: 'a', o: 'kept' }, { [forwarded]: 'b' }, Args);
			expect(merged).toEqual({ o: 'kept', [forwarded]: 'b' });
			const parsed = args_parse(merged, Args);
			expect(parsed.ok && parsed.value).toEqual({ name: 'b', other: 'kept' });
		}
		// an alias of `no-color` isn't `color`, so the pair still resolves by order
		expect(merge_forwarded_args({ C: true }, { color: true }, ColorArgs)).toEqual({
			C: true,
			color: true
		});
	});

	test('undefined direct args and empty forwarded args', () => {
		expect(merge_forwarded_args(undefined, { a: 1 })).toEqual({ a: 1 });
		const args = { a: 1 };
		const merged = merge_forwarded_args(args, {});
		expect(merged).toEqual({ a: 1 });
		expect(merged).not.toBe(args);
	});
});
