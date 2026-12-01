import { args_parse, args_serialize, argv_parse } from '@fuzdev/fuz_util/args.ts';
import * as s from '@fuzdev/fuz_schema/schema.ts';
import { meta } from '@fuzdev/fuz_schema/meta.ts';
import { describe, test, expect } from 'vitest';
import { resolve } from 'node:path';

import {
	has_forwarded_flag,
	merge_forwarded_args,
	to_forwarded_args,
	to_forwarded_args_by_command,
	to_forwarded_argv,
	to_forwarded_flag_value,
	to_grant_flags,
	to_implicit_rest_args,
	to_raw_rest_args,
	to_task_args,
	to_unread_flag_sections
} from '#lib/task_args.ts';
import { TaskError } from '#lib/task_error.ts';
import { create_project_fs_paths } from './fs_test_helpers.ts';
import {
	to_removed_builtin_prefix_message,
	to_task_path_without_verb_message
} from '#lib/internal/task_hints.ts';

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

	test('the removed `gro/` prefix throws the CLI hint', async () => {
		const raw_rest_args = to_raw_rest_args('check -- gro gro/test --a'.split(' '));
		await expect(to_forwarded_args_by_command(raw_rest_args, fs_paths)).rejects.toThrow(TaskError);
		await expect(to_forwarded_args_by_command(raw_rest_args, fs_paths)).rejects.toThrow(
			to_removed_builtin_prefix_message('gro/test')
		);
		expect(to_removed_builtin_prefix_message('gro/test')).toContain('use `test`');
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

describe('to_task_args', () => {
	test('basic task with flags', () => {
		const result = to_task_args(['test', '--watch']);
		expect(result).toEqual({
			task_name: 'test',
			task_path: null,
			args: { watch: true }
		});
	});

	test('task with positionals', () => {
		const result = to_task_args(['test', 'foo.ts', 'bar.ts']);
		expect(result).toEqual({
			task_name: 'test',
			task_path: null,
			args: { _: ['foo.ts', 'bar.ts'] }
		});
	});

	test('stops parsing at --', () => {
		const result = to_task_args(['test', '--watch', '--', 'vitest', '--coverage']);
		expect(result).toEqual({
			task_name: 'test',
			task_path: null,
			args: { watch: true }
		});
	});

	test('no task name', () => {
		const result = to_task_args(['--help']);
		expect(result).toEqual({
			task_name: '',
			task_path: null,
			args: { help: true }
		});
	});

	test('empty _ array removed to enable schema defaults', () => {
		const result = to_task_args(['test']);
		expect(result).toEqual({
			task_name: 'test',
			task_path: null,
			args: {}
		});
		expect(result.args._).toBeUndefined();
	});

	test('task name from positionals', () => {
		const result = to_task_args(['build']);
		expect(result).toEqual({
			task_name: 'build',
			task_path: null,
			args: {}
		});
	});

	test('mixed flags and positionals', () => {
		const result = to_task_args(['test', 'foo.ts', 'bar.ts', '--watch']);
		expect(result).toEqual({
			task_name: 'test',
			task_path: null,
			args: { _: ['foo.ts', 'bar.ts'], watch: true }
		});
	});

	test('`gro task` consumes the path after it', () => {
		const result = to_task_args(['task', 'src/lib/a.task.ts', 'b', '--c']);
		expect(result).toEqual({
			task_name: 'task',
			task_path: 'src/lib/a.task.ts',
			args: { _: ['b'], c: true }
		});
	});

	test('`gro task` with no path', () => {
		const result = to_task_args(['task', '--help']);
		expect(result).toEqual({ task_name: 'task', task_path: null, args: { help: true } });
		expect(result.args._).toBeUndefined();
		expect(to_task_args(['task', '--', 'x'])).toEqual({
			task_name: 'task',
			task_path: null,
			args: {}
		});
	});

	test('`gro task` refuses a flag before the path, which would take the path as its value', () => {
		for (const [argv, form] of [
			[['--c', 'src/x.task.ts'], '`gro task src/x.task.ts --c`'],
			[['--help', 'src/x.task.ts'], '`gro task src/x.task.ts --help`'],
			// a flag's value is no path: the hint's path is the first task path
			[['--c', 'v', 'src/x.task.ts', '--d'], '`gro task src/x.task.ts --c v --d`'],
			[['--max', '3', 'src/lib/foo.task.ts'], '`gro task src/lib/foo.task.ts --max 3`'],
			[['--max', '3', 'foo'], '`gro task <path> --max 3 foo`'],
			// with no task path, a help flag takes no value, so the next arg is the path
			[['--help', 'src/lib'], '`gro task src/lib --help`'],
			[['--help', 'src/lib', '--c'], '`gro task src/lib --help --c`'],
			[['--c'], '`gro task <path> --c`'],
			[['--help', '--c', '--', 'x'], '`gro task <path> --help --c -- x`'],
			[['--out=a.task.ts', 'src/b.task.ts'], '`gro task src/b.task.ts --out=a.task.ts`'],
			[['--a', 'x.task.ts', '--', 'gro', 'test'], '`gro task x.task.ts --a -- gro test`']
		] as const) {
			const run = () => to_task_args(['task', ...argv]);
			expect(run).toThrow(TaskError);
			expect(run).toThrow(
				'`gro task` takes no flags before the path, so flags for the task go after it: ' + form
			);
		}
	});

	test('`gro task <path>` takes flags after the path', () => {
		expect(to_task_args(['task', 'src/x.task.ts', '--c', '--help'])).toEqual({
			task_name: 'task',
			task_path: 'src/x.task.ts',
			args: { c: true, help: true }
		});
	});

	test('`task` after a builtin name is a positional, not the verb', () => {
		const result = to_task_args(['test', 'task']);
		expect(result).toEqual({ task_name: 'test', task_path: null, args: { _: ['task'] } });
	});

	test('a flag replacing the positional args is a usage error', () => {
		for (const argv of [['run', '--no-_'], ['run', '--_', 'x.ts'], ['-_']]) {
			expect(() => to_task_args([...argv])).toThrow(TaskError);
			expect(() => to_task_args([...argv])).toThrow(
				"`_` holds the positional args and can't be set by a flag like `--_` or `--no-_`"
			);
		}
	});
});

describe('to_task_args for `gro run`', () => {
	test("everything after the path is the script's, verbatim", () => {
		const result = to_task_args([
			'run',
			'x.ts',
			'--help',
			'--port',
			'0123',
			'--no-cache',
			'--',
			'--x=',
			'--_'
		]);
		expect(result).toEqual({
			task_name: 'run',
			task_path: null,
			args: { _: ['x.ts', '--help', '--port', '0123', '--no-cache', '--', '--x=', '--_'] }
		});
		expect(to_raw_rest_args(['run', 'x.ts', '--', 'gro', 'test', '--a'])).toEqual([]);
	});

	test('only `--help` goes before the path', () => {
		expect(to_task_args(['run', '--help'])).toEqual({
			task_name: 'run',
			task_path: null,
			args: { help: true }
		});
		expect(to_task_args(['run', '--help', 'x.ts', '--b'])).toEqual({
			task_name: 'run',
			task_path: null,
			args: { _: ['x.ts', '--b'], help: true }
		});
	});

	test('any other flag before the path is a usage error naming the fix', () => {
		// the refusal reads the first arg not starting with `-` as the path, like `3` in `--max 3 x.ts`,
		// so the hint takes the first JS or TS module as the path and repeats every other arg
		for (const [argv, form] of [
			[['--foo', 'x.ts', 'a'], 'x.ts --foo a'],
			[['--foo', 'bar', 'x.ts'], 'x.ts --foo bar'],
			[['--max', '3', 'x.ts'], 'x.ts --max 3'],
			[['-f', '--port=1', 'x.ts', '--help'], 'x.ts -f --port=1 --help'],
			[['--no-x', '--help', 'x.ts'], 'x.ts --no-x'],
			[['--max', '3', 'script'], '<path> --max 3 script'],
			[['--out=dist/x.js', 'script.ts'], 'script.ts --out=dist/x.js']
		] as const) {
			expect(() => to_task_args(['run', ...argv])).toThrow(TaskError);
			expect(() => to_task_args(['run', ...argv])).toThrow(
				`flags for the script go after it: \`gro run ${form}\``
			);
		}
	});

	test('a `--` before any path ends the CLI args as for other tasks', () => {
		expect(to_task_args(['run', '--', 'x.ts'])).toEqual({
			task_name: 'run',
			task_path: null,
			args: {}
		});
		expect(to_raw_rest_args(['run', '--', 'x.ts'])).toEqual(['--', 'x.ts']);
	});

	test('`run` not as the first arg is a positional', () => {
		expect(to_task_args(['test', 'run', 'x.ts', '--a'])).toEqual({
			task_name: 'test',
			task_path: null,
			args: { _: ['run', 'x.ts'], a: true }
		});
	});
});

describe('to_raw_rest_args', () => {
	test('with --', () => {
		const result = to_raw_rest_args(['test', '--', 'foo']);
		expect(result).toEqual(['--', 'foo']);
	});

	test('without --', () => {
		const result = to_raw_rest_args(['test']);
		expect(result).toEqual([]);
	});

	test('multiple --', () => {
		const result = to_raw_rest_args(['test', '--', 'foo', '--', 'bar']);
		expect(result).toEqual(['--', 'foo', '--', 'bar']);
	});

	test('only --', () => {
		const result = to_raw_rest_args(['test', '--']);
		expect(result).toEqual(['--']);
	});

	test('args before -- ignored', () => {
		const result = to_raw_rest_args(['test', '--watch', '--', '--coverage']);
		expect(result).toEqual(['--', '--coverage']);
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

	test('undefined direct args and empty forwarded args', () => {
		expect(merge_forwarded_args(undefined, { a: 1 })).toEqual({ a: 1 });
		const args = { a: 1 };
		const merged = merge_forwarded_args(args, {});
		expect(merged).toEqual({ a: 1 });
		expect(merged).not.toBe(args);
	});
});

describe('integration: round-trip parsing', () => {
	test('serialize and parse produces same args', () => {
		// Note: false boolean values cannot round-trip (--flag is always true in argv_parse)
		const original = { _: ['foo', 'bar'], watch: true, count: 3 };
		const serialized = args_serialize(original);
		const reparsed = argv_parse(serialized);
		expect(reparsed).toEqual(original);
	});

	test('complex args round-trip', () => {
		const original = { _: ['a', 'b'], flag: ['x', 'y', 'z'], w: true, count: 42 };
		const serialized = args_serialize(original);
		const reparsed = argv_parse(serialized);
		expect(reparsed).toEqual(original);
	});

	test('empty args round-trip', () => {
		const original = {};
		const serialized = args_serialize(original);
		const reparsed = argv_parse(serialized);
		// argv_parse always adds _ array
		expect(reparsed).toEqual({ _: [] });
	});

	test('only positionals round-trip', () => {
		const original = { _: ['src', 'lib', 'test'] };
		const serialized = args_serialize(original);
		const reparsed = argv_parse(serialized);
		expect(reparsed).toEqual(original);
	});

	test('no- prefix round-trip', () => {
		// --no-watch is parsed as {watch: false} by argv_parse
		// This means serialization of {no-watch: true} cannot round-trip perfectly
		// since --no-watch becomes {watch: false}, not {no-watch: true}
		const original = { _: [], 'no-watch': true };
		const serialized = args_serialize(original);
		expect(serialized).toEqual(['--no-watch']);
		const reparsed = argv_parse(serialized);
		// The --no-watch flag becomes {watch: false}, not {no-watch: true}
		expect(reparsed.watch).toBe(false);
		expect(reparsed['no-watch']).toBeUndefined();
	});

	test('string values with spaces require quoting at shell level', () => {
		// args_serialize produces separate array elements
		// shell would need to quote them, but argv_parse sees them as separate
		const original = { _: [], message: 'hello world' };
		const serialized = args_serialize(original);
		expect(serialized).toEqual(['--message', 'hello world']);
		// When passed as array to argv_parse (simulating proper shell quoting), it works
		const reparsed = argv_parse(serialized);
		expect(reparsed.message).toBe('hello world');
	});
});

describe('the CLI args have no leading entries', () => {
	test('the first arg is the task, so nothing before it is skipped', () => {
		expect(to_task_args(['test'])).toEqual({ task_name: 'test', task_path: null, args: {} });
		expect(to_task_args([])).toEqual({ task_name: '', task_path: null, args: {} });
		expect(to_task_args(['test', '--a', 'b'])).toEqual({
			task_name: 'test',
			task_path: null,
			args: { a: 'b' }
		});
	});

	test('`--` as the first arg leaves no task and forwards everything after it', () => {
		expect(to_task_args(['--', 'x'])).toEqual({ task_name: '', task_path: null, args: {} });
		expect(to_raw_rest_args(['--', 'x'])).toEqual(['--', 'x']);
		expect(to_raw_rest_args(['--'])).toEqual(['--']);
		expect(to_raw_rest_args([])).toEqual([]);
	});

	test('an empty string stays a positional and an empty string can be forwarded', () => {
		expect(to_task_args(['test', '']).args).toEqual({ _: [''] });
		expect(to_raw_rest_args(['test', '--', 'tool', ''])).toEqual(['--', 'tool', '']);
		expect(to_forwarded_argv('tool', ['--', 'tool', '', '--', 'other'])).toEqual(['']);
	});

	test('`run` and `task` are verbs only as the first arg, so a later one is a positional', () => {
		expect(to_task_args(['test', 'run', 'x.ts']).task_name).toBe('test');
		expect(to_raw_rest_args(['test', 'run', 'x.ts', '--', 'a'])).toEqual(['--', 'a']);
		expect(to_raw_rest_args(['run', 'x.ts', '--', 'a'])).toEqual([]);
		// a flag before the path still refuses, at the same position
		expect(() => to_task_args(['task', '--a', 'x.task.ts'])).toThrow('no flags before the path');
	});
});

describe('to_grant_flags', () => {
	test('splits off the run of grant flags right after the command word', () => {
		expect(to_grant_flags('check --allow-run-env=X --watch'.split(' '))).toEqual({
			grant_flags: ['--allow-run-env=X'],
			cli_args: ['check', '--watch']
		});
		expect(to_grant_flags('task --allow-read=. -A src/x.task.ts --a'.split(' '))).toEqual({
			grant_flags: ['--allow-read=.', '-A'],
			cli_args: ['task', 'src/x.task.ts', '--a']
		});
		expect(
			to_grant_flags('run --allow-temp --allow-env=HOME,PATH --allow-write=a,b x.ts'.split(' '))
		).toEqual({
			grant_flags: ['--allow-temp', '--allow-env=HOME,PATH', '--allow-write=a,b'],
			cli_args: ['run', 'x.ts']
		});
		// the grant flags of `gro run` take programs to pass the variables to
		expect(
			to_grant_flags(['run', '--allow-run=git', '--allow-run-in=bin', '--allow-run-env=X', 'x.ts'])
				.grant_flags
		).toEqual(['--allow-run=git', '--allow-run-in=bin', '--allow-run-env=X']);
	});

	test('steps past a `--help` in the run, keeping it for the command, as `gro run` does', () => {
		expect(to_grant_flags('run --help --allow-read=. x.ts --a'.split(' '))).toEqual({
			grant_flags: ['--allow-read=.'],
			cli_args: ['run', '--help', 'x.ts', '--a']
		});
		expect(to_grant_flags('task --help --allow-read=.'.split(' '))).toEqual({
			grant_flags: ['--allow-read=.'],
			cli_args: ['task', '--help']
		});
		expect(to_grant_flags('check --allow-read=. --help -A --watch'.split(' '))).toEqual({
			grant_flags: ['--allow-read=.', '-A'],
			cli_args: ['check', '--help', '--watch']
		});
		// so `run`'s help is asked for, and no grant flag reaches the script
		const run = to_grant_flags('run --help --allow-read=. x.ts'.split(' '));
		const task_args = to_task_args(run.cli_args, run.grant_flags);
		expect(task_args.task_name).toBe('run');
		expect(task_args.args.help).toBe(true);
		expect(task_args.args._).toEqual(['x.ts']);
		// a `--help` with no grant flag after it leaves the args as written
		const cli_args = 'run --help x.ts'.split(' ');
		expect(to_grant_flags(cli_args)).toEqual({ grant_flags: [], cli_args });
	});

	test('leaves everything after the run as written, a later `--allow-*` the command arg', () => {
		for (const argv of [
			'check --watch --allow-read=.',
			'run x.ts --allow-read=.',
			'test -- vitest --allow-read=.',
			'check -- --allow-read=.',
			'-- --allow-read=.',
			''
		]) {
			const cli_args = argv ? argv.split(' ') : [];
			expect(to_grant_flags(cli_args)).toEqual({ grant_flags: [], cli_args });
		}
		// the split args parse as before, the run gone
		const { cli_args } = to_grant_flags('task --allow-read=. src/x.task.ts --a 1'.split(' '));
		expect(to_task_args(cli_args)).toEqual(to_task_args('task src/x.task.ts --a 1'.split(' ')));
	});

	test("a path where the command goes has no run, its flags the task's, for the hint to use `gro task`", () => {
		for (const argv of [
			'src/lib/x.task.ts --allow-foo',
			'src/lib/x --allow-read=.',
			'x.task.ts -A'
		]) {
			const cli_args = argv.split(' ');
			expect(to_grant_flags(cli_args)).toEqual({ grant_flags: [], cli_args });
		}
	});

	test("a refusal's hint keeps the grant flags right after the command word", () => {
		expect(() =>
			to_task_args('task --x src/x.task.ts'.split(' '), ['--allow-read=.', '-A'])
		).toThrow('`gro task --allow-read=. -A src/x.task.ts --x`');
		expect(() => to_task_args('run --x x.ts'.split(' '), ['--allow-read=.'])).toThrow(
			'`gro run --allow-read=. x.ts --x`'
		);
		// the split args and their flags, from one command line
		const { cli_args, grant_flags } = to_grant_flags(
			'task --allow-read=. --x src/x.task.ts'.split(' ')
		);
		expect(() => to_task_args(cli_args, grant_flags)).toThrow(
			'`gro task --allow-read=. src/x.task.ts --x`'
		);
	});

	test('refuses a grant flag before the command word, naming where it goes', () => {
		expect(() => to_grant_flags('--allow-read=. -A check --watch'.split(' '))).toThrow(
			'like `gro check --allow-read=.`'
		);
		expect(() => to_grant_flags('--allow-read=. -- check'.split(' '))).toThrow(
			'like `gro <command> --allow-read=.`'
		);
		for (const argv of ['--allow-read=. check', '-A check', '--version --allow-read=.']) {
			expect(() => to_grant_flags(argv.split(' '))).toThrow(TaskError);
			expect(() => to_grant_flags(argv.split(' '))).toThrow(
				'grant flags go right after the command word'
			);
		}
	});

	test('refuses a misspelled grant flag in the run, one listing nothing, and a bare one with a value', () => {
		for (const [argv, message] of [
			['check --allow-reed=. --watch', '`--allow-reed=.` is no grant flag'],
			['check --allow-read', '`--allow-read` takes a list after `=`'],
			['check --allow-read= --watch', '`--allow-read` takes a list after `=`'],
			['check --allow-temp=x', '`--allow-temp` takes no value'],
			['run --allow-run-env=X x.ts', '`gro run` was given neither'],
			[
				'test --allow-run-write',
				'`--allow-run-write` takes a list after `=`, like `--allow-run-write=vitest:src`'
			],
			['run --allow-run-write=x:out x.ts', '`gro run` was given no `--allow-run`'],
			[
				'run --allow-run-in=bin --allow-run-write=x:out x.ts',
				'`gro run` was given no `--allow-run`'
			]
		] as const) {
			expect(() => to_grant_flags(argv.split(' '))).toThrow(TaskError);
			expect(() => to_grant_flags(argv.split(' '))).toThrow(message);
		}
		// under a builtin the command's grants supply the programs
		expect(to_grant_flags('check --allow-run-env=X'.split(' ')).grant_flags).toEqual([
			'--allow-run-env=X'
		]);
		expect(to_grant_flags('test --allow-run-write=vitest:src'.split(' ')).grant_flags).toEqual([
			'--allow-run-write=vitest:src'
		]);
		expect(
			to_grant_flags('run --allow-run=x --allow-run-write=x:out x.ts'.split(' ')).grant_flags
		).toEqual(['--allow-run=x', '--allow-run-write=x:out']);
	});
});
