import { args_serialize, argv_parse } from '@fuzdev/fuz_util/args.ts';
import { describe, test, expect } from 'vitest';

import { to_grant_flags, to_raw_rest_args, to_run_script, to_task_args } from '#lib/task_args.ts';
import { to_forwarded_argv } from '#lib/forwarded_args.ts';
import { TaskError } from '#lib/task_error.ts';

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

	test("`gro task`'s hint quotes each arg for a shell and escapes its controls", () => {
		const run = () =>
			to_task_args(
				['task', '--m', 'a b', "it's", 'x\u001b[2J', 'src/x.task.ts', '--', '$y', ''],
				['--allow-read=a b']
			);
		expect(run).toThrow(
			"`gro task '--allow-read=a b' src/x.task.ts --m 'a b' 'it'\\''s' 'x\\u{1b}[2J' -- '$y' ''`"
		);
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
		// the args echoed as a shell reads them back
		expect(() => to_task_args(['a b', '--no-_'])).toThrow(": `'a b' --no-_`");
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

	test("a `--` before the path ends Gro's flags, the arg after it the path whatever it is", () => {
		// the rows of the gro binary's `run` table (`run_parses_its_options_up_to_the_file`)
		for (const [argv, positionals] of [
			[['--', '-a.js'], ['-a.js']],
			[['--', '--'], ['--']],
			[['--', 'help'], ['help']],
			[
				['--', 'a.js', '--', 'x'],
				['a.js', '--', 'x']
			],
			[
				['--', 'x.ts', '--help', '-A'],
				['x.ts', '--help', '-A']
			]
		] as const) {
			expect(to_task_args(['run', ...argv])).toEqual({
				task_name: 'run',
				task_path: null,
				args: { _: positionals }
			});
			expect(to_raw_rest_args(['run', ...argv])).toEqual([]);
		}
		expect(to_task_args(['run', '--help', '--', 'a.js'])).toEqual({
			task_name: 'run',
			task_path: null,
			args: { _: ['a.js'], help: true }
		});
		// a `--` with nothing after it names no path
		expect(to_task_args(['run', '--'])).toEqual({ task_name: 'run', task_path: null, args: {} });
		expect(to_raw_rest_args(['run', '--'])).toEqual(['--']);
		// another task's `--` still ends its args
		expect(to_task_args(['test', '--', 'x.ts'])).toEqual({
			task_name: 'test',
			task_path: null,
			args: {}
		});
		expect(to_raw_rest_args(['test', '--', 'x.ts'])).toEqual(['--', 'x.ts']);
	});

	test('a flag before a `--` and the path is a usage error keeping the path after its `--`', () => {
		for (const [argv, form] of [
			[['--x', '--', 'a.js'], '-- a.js --x'],
			[['--x', '--', '-a.js', 'y'], '-- -a.js --x y'],
			[['--x', '--', '--', '--'], '-- -- --x --']
		] as const) {
			expect(() => to_task_args(['run', ...argv])).toThrow(
				`flags for the script go after it: \`gro run ${form}\``
			);
		}
	});

	test("`gro run`'s hint drops a `--` before a path it found, which the script would get, keeping one after it", () => {
		for (const [argv, form] of [
			[['--x', '3', '--', 'a.js'], 'a.js --x 3'],
			[['--x', '3', '--', 'a.js', '--', 'y'], 'a.js --x 3 -- y'],
			[['--x', '3', 'a.js', '--', 'y'], 'a.js --x 3 -- y'],
			[['--x', '3', '--', 'script'], '<path> --x 3 -- script']
		] as const) {
			expect(() => to_task_args(['run', ...argv])).toThrow(
				`flags for the script go after it: \`gro run ${form}\``
			);
		}
	});

	test("`gro run`'s hint quotes each arg for a shell and escapes its controls, the `--` before a path kept", () => {
		expect(() => to_task_args(['run', '--x', 'a b', 'x.ts', "it's", 'c\u001b[7md'])).toThrow(
			"flags for the script go after it: `gro run x.ts --x 'a b' 'it'\\''s' 'c\\u{1b}[7md'`"
		);
		expect(() => to_task_args(['run', '--x=a b', '--', '-a b.js', 'y'])).toThrow(
			"flags for the script go after it: `gro run -- '-a b.js' '--x=a b' y`"
		);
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

	test('leaves everything after the run as written, for `to_task_args` to read', () => {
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

	test('refuses a grant flag after the command word, naming the command with it right after the word', () => {
		for (const [argv, message] of [
			[
				'task src/x.task.ts --allow-env=HOME',
				"`--allow-env=HOME` is the command's own arg where it is, not a grant: " +
					'grant flags go right after the command word, like `gro task --allow-env=HOME src/x.task.ts`'
			],
			// between the task's args, every grant flag moved, the run's first, naming the first moved
			[
				'task --allow-read=. src/x.task.ts --a 1 -A --b --allow-env=X',
				"`-A` is the command's own arg where it is, not a grant: grant flags go right after " +
					'the command word, like `gro task --allow-read=. -A --allow-env=X src/x.task.ts --a 1 --b`'
			],
			// a builtin's own args, a `--help` in the run kept in order among them
			[
				'check --help --watch --allow-env=X',
				"`--allow-env=X` is the command's own arg where it is, not a grant: " +
					'grant flags go right after the command word, like `gro check --allow-env=X --help --watch`'
			],
			// one after the first `--` is forwarded, kept as written
			[
				'test --allow-read=. --watch -A -- vitest --allow-env=Y',
				'like `gro test --allow-read=. -A --watch -- vitest --allow-env=Y`'
			],
			// a misspelled one too, which the run refuses once it's moved there
			['check --watch --allow-reed=.', 'like `gro check --allow-reed=. --watch`'],
			// a flag's value, as the arg parser reads a separate one as its own flag
			['task x.task.ts --name --allow-read=.', 'like `gro task --allow-read=. x.task.ts --name`'],
			// with no task path
			['task --help --watch -A', 'like `gro task -A --help --watch`'],
			// before `gro run`'s script path, where only `--help` goes
			['run --watch --allow-env=X x.ts', 'like `gro run --allow-env=X --watch x.ts`'],
			// a flag's separate value before the path, which `run` reads as the path, ending at the script
			// its refusal's hint names, or with none at the first `--`
			['run --max 3 --allow-env=X x.ts', 'like `gro run --allow-env=X --max 3 x.ts`'],
			['run --max 3 --allow-env=X script', 'like `gro run --allow-env=X --max 3 script`'],
			['run --max 3 -A -- x.ts', 'like `gro run -A --max 3 -- x.ts`'],
			[
				'run --help --allow-env=X --watch -A -- x.ts',
				'like `gro run --allow-env=X -A --help --watch -- x.ts`'
			],
			// quoted and escaped
			[
				['task', 'src/x y.task.ts', '--allow-env=\u001b'],
				"`--allow-env=\\u{1b}` is the command's own arg where it is, not a grant: " +
					"grant flags go right after the command word, like `gro task '--allow-env=\\u{1b}' 'src/x y.task.ts'`"
			]
		] as const) {
			const split = to_grant_flags(typeof argv === 'string' ? argv.split(' ') : argv);
			expect(() => to_task_args(split.cli_args, split.grant_flags)).toThrow(TaskError);
			expect(() => to_task_args(split.cli_args, split.grant_flags)).toThrow(message);
		}
	});

	test("leaves a grant flag that's the script's, forwarded, a flag's value, or with no command word", () => {
		for (const [argv, positionals] of [
			['run x.ts --allow-env=B', ['x.ts', '--allow-env=B']],
			['run --allow-env=A x.ts --allow-env=B -A', ['x.ts', '--allow-env=B', '-A']],
			['run --help x.ts -A', ['x.ts', '-A']],
			['run --help script -A', ['script', '-A']],
			// a path that names no module, then another that does, is the script with its args
			['run script --allow-env=B x.ts', ['script', '--allow-env=B', 'x.ts']],
			// a task's own flag can't start `--allow-`, but a snake_case one can start `--allow_`
			['task x.task.ts --allow_dirty', undefined],
			// after a `--`, the path is the script whatever it's spelled
			['run -- -A', ['-A']],
			['run --allow-read=. -- --allow-env=X x', ['--allow-env=X', 'x']],
			['check -- --allow-read=.', undefined],
			['test --watch -- vitest -A', undefined],
			['task x.task.ts --name=--allow-read=.', undefined],
			['check --watch=-A', undefined]
		] as const) {
			const split = to_grant_flags(argv.split(' '));
			expect(to_task_args(split.cli_args, split.grant_flags).args._).toEqual(positionals);
		}
		// after the script a refused `gro run`'s hint names, the flag is the script's, as in that hint
		expect(() => to_task_args('run --max 3 x.ts --allow-env=B'.split(' '))).toThrow(
			'`gro run` takes no flags before the path, so flags for the script go after it: ' +
				'`gro run x.ts --max 3 --allow-env=B`'
		);
		for (const argv of ['run --watch x.ts --allow-env=B', 'run --max 3 -- --allow-env=B x.ts']) {
			expect(() => to_task_args(argv.split(' '))).toThrow(
				'`gro run` takes no flags before the path'
			);
		}
		// a path where the command goes is refused later naming `gro task`, and a flag first lists
		for (const argv of [
			'src/x.task.ts --allow-read=.',
			'--watch -- -A',
			'--help --watch --allow-read=.'
		]) {
			expect(() => to_task_args(argv.split(' '))).not.toThrow();
		}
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

	test('a grant flag a refusal names alone prints escaped, and one in its hint quoted', () => {
		expect(() => to_grant_flags(['--allow-read=a b\u001b', 'my cmd'])).toThrow(
			'`--allow-read=a b\\u{1b}` comes before the command: grant flags go right after the command word, ' +
				"like `gro 'my cmd' '--allow-read=a b\\u{1b}'`"
		);
		expect(() => to_grant_flags(['--allow-env=\u001b'])).toThrow(
			"like `gro <command> '--allow-env=\\u{1b}'`"
		);
		for (const [argv, message] of [
			[['check', '--allow-reed=\u001b'], '`--allow-reed=\\u{1b}` is no grant flag'],
			[['check', '--allow-temp=\u001b'], '`--allow-temp` takes no value: `--allow-temp=\\u{1b}`']
		] as const) {
			expect(() => to_grant_flags(argv)).toThrow(message);
		}
	});

	test('a refusal prints each grant flag as typed but `--allow-net`', () => {
		const { cli_args, grant_flags } = to_grant_flags(
			'task --allow-read=. --allow-net=a.test src/x.task.ts --allow-env=HOME'.split(' ')
		);
		expect(() => to_task_args(cli_args, grant_flags)).toThrow(
			"`--allow-env=HOME` is the command's own arg where it is, not a grant: grant flags go right after " +
				'the command word, like `gro task --allow-read=. --allow-net=… --allow-env=HOME src/x.task.ts`'
		);
		for (const [argv, message] of [
			['check --allow-temp=a', '`--allow-temp` takes no value: `--allow-temp=a`'],
			['check --allow-reed=a', '`--allow-reed=a` is no grant flag'],
			// a name alone has nothing to hide, and a name that only holds it isn't one that starts with it
			['check --allow-nets', '`--allow-nets` is no grant flag'],
			['check --allow-ne=a', '`--allow-ne=a` is no grant flag'],
			['check --allow-env=a --allow-nets=a', '`--allow-nets=…` is no grant flag'],
			['--allow-run=a check', 'like `gro check --allow-run=a`'],
			['--allow-net=a check', 'like `gro check --allow-net=…`']
		] as const) {
			expect(() => to_grant_flags(argv.split(' ')), argv).toThrow(message);
		}
	});

	test('a misplaced grant flag that takes a list and has no `=` is told so, not where it goes', () => {
		const list = 'https://u:pw@x/';
		for (const [flag, example] of [
			['--allow-env', 'a,b'],
			['--allow-read', 'a,b'],
			['--allow-write', 'a,b'],
			['--allow-net', 'example.com'],
			['--allow-run', 'a,b'],
			['--allow-run-in', 'a,b'],
			['--allow-run-env', 'a,b'],
			['--allow-run-write', 'vitest:src']
		] as const) {
			const refused = `\`${flag}\` takes a list after \`=\`, like \`${flag}=${example}\`: \`${flag}\``;
			for (const argv of [
				// before the command word, whatever comes before it
				[flag],
				[flag, list, 'run', 'x.ts'],
				['-A', flag, list, 'check'],
				['--allow-read=.', flag, list],
				['--version', flag, list],
				// after the command's args
				['task', 'src/x.task.ts', flag],
				['task', 'src/x.task.ts', flag, list],
				['task', '--allow-read=.', 'src/x.task.ts', '-A', '--allow-env=X', flag, list],
				['check', '--watch', flag, list],
				['run', '--max', '3', flag, list, 'x.ts']
			]) {
				let message: string | undefined;
				try {
					const split = to_grant_flags(argv);
					to_task_args(split.cli_args, split.grant_flags);
				} catch (error) {
					if (!(error instanceof TaskError)) throw error;
					message = error.message;
				}
				expect(message, argv.join(' ')).toBe(refused);
			}
			// with its `=`, its place is what's wrong
			expect(() => to_grant_flags([`${flag}=a`, 'check'])).toThrow('comes before the command');
			expect(() => to_task_args(['check', '--watch', `${flag}=a`])).toThrow(
				"is the command's own arg where it is"
			);
			// past a script or a `--` it's no grant flag
			expect(() => to_task_args(['run', 'x.ts', flag, list])).not.toThrow();
			expect(() => to_task_args(['check', '--', flag, list])).not.toThrow();
			expect(() => to_grant_flags(['--', flag, list])).not.toThrow();
		}
		// one that takes no list is told its place
		for (const flag of ['-A', '--allow-temp']) {
			expect(() => to_grant_flags([flag, 'check'])).toThrow(
				`\`${flag}\` comes before the command: grant flags go right after the command word, like \`gro check ${flag}\``
			);
			expect(() => to_task_args(['check', '--watch', flag])).toThrow(
				`\`${flag}\` is the command's own arg where it is, not a grant: grant flags go right after the command word, like \`gro check ${flag} --watch\``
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

describe('to_run_script', () => {
	test('reads the script, its args verbatim, and the grant flags before it', () => {
		expect(to_run_script(['run', 'x.ts', '--help', '--', '-A'])).toEqual({
			path: 'x.ts',
			argv: ['--help', '--', '-A'],
			grant_flags: []
		});
		expect(to_run_script(['run', '-A', '--allow-read=.', '--', '-a.ts', 'b'])).toEqual({
			path: '-a.ts',
			argv: ['b'],
			grant_flags: ['-A', '--allow-read=.']
		});
	});

	test('is `null` for what the `run` task or a refusal answers, and for any other command', () => {
		for (const argv of [
			[],
			['run'],
			['run', '--'],
			['run', '--help', 'x.ts'],
			['run', '--allow-read=.', '--help', 'x.ts'],
			['run', '--watch', 'x.ts'],
			['run', '--allow-nope', 'x.ts'],
			['-A', 'run', 'x.ts'],
			['task', 'x.task.ts'],
			['x.ts']
		]) {
			expect(to_run_script(argv), argv.join(' ')).toBe(null);
		}
	});
});
