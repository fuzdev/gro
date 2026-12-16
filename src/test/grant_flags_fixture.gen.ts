import type { Gen } from '#lib/gen.ts';
import { to_grant_flags } from '#lib/task_args.ts';
import { is_task_error } from '#lib/task_error.ts';

/*

Writes the fixture gro's twin of `to_grant_flags` is held to:
each case's CLI args, the args after the CLI's own path, and what `to_grant_flags` makes of them,
the split or the refusal. The cases are here and the results are `to_grant_flags`'s,
so the fixture is never edited by hand, and `gro gen --check` fails when the function moves
until it's regenerated, the twin's test then failing where it hasn't followed.

A refusal is written as its kind, the flag it names, and its message. The kind and the flag
are each case's to declare, since a `TaskError` carries only its message, and this checks the
declaration against the message, so the twin compares kinds and flags, not the TS wording.

The command lines are enumerated, not picked: every line of up to `LENGTH` of `TOKENS`, in every
order, repeats included. A line's outcome is written by position, which args are grant flags,
or the refusal's kind with the arg it names and the command its hint names, so lines of
one shape share an outcome. Each distinct outcome is written once, with the first line that
reaches it, and each line as one character naming its outcome, so a change to a rule shows as
the lines it moves. An enumerated refusal's kind is read from its message, its flag and
command found among the line's args. A case in `CASES` is a line the enumeration is too short
to reach, or has no token for, and one it does reach is refused here.

*/

/**
 * Why `to_grant_flags` refuses a case's args.
 */
type RefusalKind =
	| 'before_command'
	| 'takes_no_value'
	| 'takes_a_list'
	| 'no_grant_flag'
	| 'run_env_without_run'
	| 'run_write_without_run';

/**
 * A refusal as a case declares it: its kind, and the flag it names, as written,
 * `null` for `run_env_without_run` and `run_write_without_run`, which name none;
 * for `before_command`, the command its hint names, `null` for `<command>`.
 */
type Refusal =
	| { kind: 'before_command'; flag: string; command: string | null }
	| {
			kind: Exclude<
				RefusalKind,
				'before_command' | 'run_env_without_run' | 'run_write_without_run'
			>;
			flag: string;
	  }
	| { kind: 'run_env_without_run' | 'run_write_without_run' };

interface GrantFlagsCase {
	name: string;
	argv: Array<string>;
	refusal?: Refusal;
}

const takes_no_value = (flag: string): Refusal => ({ kind: 'takes_no_value', flag });
const takes_a_list = (flag: string): Refusal => ({ kind: 'takes_a_list', flag });
const no_grant_flag = (flag: string): Refusal => ({ kind: 'no_grant_flag', flag });
const RUN_ENV_WITHOUT_RUN: Refusal = { kind: 'run_env_without_run' };
const RUN_WRITE_WITHOUT_RUN: Refusal = { kind: 'run_write_without_run' };

const CASES: Array<GrantFlagsCase> = [
	// no args, which the enumeration starts after, and lines longer than it reaches
	{ name: 'empty', argv: [] },
	{ name: 'command_with_task_args', argv: ['check', '--watch', '--build'] },
	// the run right after the command word
	{
		name: 'temp_with_empty_value',
		argv: ['check', '--allow-temp='],
		refusal: takes_no_value('--allow-temp=')
	},
	{ name: 'read_list', argv: ['check', '--allow-read=a,b/c'] },
	{ name: 'read_value_with_equals', argv: ['check', '--allow-read=a=b'] },
	{ name: 'read_repeated', argv: ['check', '--allow-read=a', '--allow-read=b'] },
	// only the spelling is checked: a list's names are the grant's to refuse
	{ name: 'read_list_of_empty_names', argv: ['check', '--allow-read=,'] },
	{
		name: 'write_without_value',
		argv: ['check', '--allow-write'],
		refusal: takes_a_list('--allow-write')
	},
	{ name: 'env', argv: ['check', '--allow-env=CI,HOME'] },
	{
		name: 'env_without_value',
		argv: ['check', '--allow-env'],
		refusal: takes_a_list('--allow-env')
	},
	{
		name: 'run_without_value',
		argv: ['check', '--allow-run'],
		refusal: takes_a_list('--allow-run')
	},
	{ name: 'run_in', argv: ['check', '--allow-run-in=node_modules/.bin'] },
	{
		name: 'run_in_without_value',
		argv: ['check', '--allow-run-in'],
		refusal: takes_a_list('--allow-run-in')
	},
	{ name: 'run_env', argv: ['check', '--allow-run-env=NODE_OPTIONS'] },
	{
		name: 'run_env_without_value',
		argv: ['check', '--allow-run-env'],
		refusal: takes_a_list('--allow-run-env')
	},
	{ name: 'run_write', argv: ['test', '--allow-run-write=vitest:src', '--', '-u'] },
	{
		name: 'run_write_repeated',
		argv: ['check', '--allow-run-write=vitest:src', '--allow-run-write=eslint:src,test']
	},
	// the program and directories aren't read here, gro's to check
	{ name: 'run_write_unread', argv: ['test', '--allow-run-write=src'] },
	{
		name: 'run_write_without_value',
		argv: ['test', '--allow-run-write'],
		refusal: takes_a_list('--allow-run-write')
	},
	{
		name: 'run_write_empty',
		argv: ['test', '--allow-run-write='],
		refusal: takes_a_list('--allow-run-write=')
	},
	// a flag's name is matched whole, so a longer one is no grant flag
	{
		name: 'run_write_misspelled',
		argv: ['test', '--allow-run-writes=vitest:src'],
		refusal: no_grant_flag('--allow-run-writes=vitest:src')
	},
	{
		name: 'every_flag',
		argv: [
			'check',
			'-A',
			'--allow-temp',
			'--allow-read=.',
			'--allow-write=.',
			'--allow-env=CI',
			'--allow-run=git',
			'--allow-run-in=bin',
			'--allow-run-env=X',
			'--allow-run-write=git:out',
			'--watch'
		]
	},
	{ name: 'run_then_task_args', argv: ['check', '--allow-read=.', '--watch', 'x'] },
	{ name: 'run_then_forwarded', argv: ['check', '-A', '--', 'gro', 'test', '--allow-read=.'] },
	// lookalikes: spelled `--allow-*` in the run, refused, or not spelled so, ending the run
	{
		name: 'lookalike_all_long',
		argv: ['check', '--allow-all'],
		refusal: no_grant_flag('--allow-all')
	},
	{ name: 'lookalike_no_dash', argv: ['check', '--allowread=.', '--allow-read=.'] },
	// `--help` in the run steps over it, kept for the command
	{ name: 'help_before', argv: ['check', '--help', '--allow-read=.', '--watch'] },
	{ name: 'help_between', argv: ['check', '--allow-read=.', '--help', '--allow-write=.'] },
	{ name: 'help_after', argv: ['check', '-A', '--help', '--watch'] },
	{ name: 'help_twice', argv: ['check', '--help', '-A', '--help'] },
	// a forwarded section's own command line is forwarded as written
	{ name: 'in_gro_section', argv: ['check', '--', 'gro', 'check', '-A'] },
	// a path in the command slot is no command word, so there's no run
	{ name: 'path_command_bare_task_file', argv: ['x.task.ts', '-A'] },
	{ name: 'path_command_js_task_file', argv: ['x.task.js', '-A'] },
	{ name: 'path_command_slash', argv: ['a/b', '-A'] },
	{ name: 'path_command_dot', argv: ['./check', '-A'] },
	{ name: 'path_command_lookalike', argv: ['x.task.ts', '--allow-net=x'] },
	{ name: 'empty_command', argv: ['', '-A'] },
	// `gro task` and `gro run`
	{ name: 'task_path_after_run', argv: ['task', '--allow-read=.', 'src/x.task.ts', '--a'] },
	{ name: 'run_script', argv: ['run', '--allow-read=.', 'x.ts', '--allow-write=.'] },
	{ name: 'run_help', argv: ['run', '--help', '--allow-read=.', 'x.ts'] },
	{ name: 'run_run_env_with_run', argv: ['run', '--allow-run-env=X', '--allow-run=git', 'x.ts'] },
	{
		name: 'run_run_env_with_run_in',
		argv: ['run', '--allow-run-in=bin', '--allow-run-env=X', 'x.ts']
	},
	{
		name: 'run_run_env_with_all',
		argv: ['run', '-A', '--allow-run-env=X', 'x.ts'],
		refusal: RUN_ENV_WITHOUT_RUN
	},
	{
		name: 'run_run_write_alone',
		argv: ['run', '--allow-run-write=x:out', 'x.ts'],
		refusal: RUN_WRITE_WITHOUT_RUN
	},
	{
		name: 'run_run_write_with_run_in',
		argv: ['run', '--allow-run-in=bin', '--allow-run-write=x:out', 'x.ts'],
		refusal: RUN_WRITE_WITHOUT_RUN
	},
	{
		name: 'run_run_write_with_all',
		argv: ['run', '-A', '--allow-run-write=x:out', 'x.ts'],
		refusal: RUN_WRITE_WITHOUT_RUN
	},
	{
		name: 'run_run_write_with_run',
		argv: ['run', '--allow-run=x', '--allow-run-write=x:out', 'x.ts']
	},
	{ name: 'run_run_write_after_run', argv: ['run', 'x.ts', '--allow-run-write=x:out'] },
	{ name: 'check_run_write_alone', argv: ['check', '--allow-run-write=vitest:src'] }
];

/**
 * The words a message of each kind holds, checking a case's declared kind against `to_grant_flags`.
 */
const REFUSAL_WORDS: Record<RefusalKind, string> = {
	before_command: 'comes before the command',
	takes_no_value: 'takes no value',
	takes_a_list: 'takes a list after `=`',
	no_grant_flag: 'is no grant flag',
	run_env_without_run: 'passes variables to the programs',
	run_write_without_run: 'lets a program `--allow-run` grants write'
};

/**
 * Throws unless `message` is the refusal `refusal` declares: its kind's words,
 * the flag it names in backticks where the message names it, first or last, since a
 * message that lists names its flag's name too, and for `before_command` the hint's command.
 */
const check_refusal = (name: string, refusal: Refusal, message: string): void => {
	const holds = (() => {
		if (!message.includes(REFUSAL_WORDS[refusal.kind])) return false;
		switch (refusal.kind) {
			case 'run_env_without_run':
			case 'run_write_without_run':
				return true;
			case 'takes_no_value':
			case 'takes_a_list':
				return message.endsWith(`: \`${refusal.flag}\``);
			case 'no_grant_flag':
				return message.startsWith(`\`${refusal.flag}\` `);
			case 'before_command':
				return (
					message.startsWith(`\`${refusal.flag}\` `) &&
					message.endsWith(`\`gro ${refusal.command ?? '<command>'} ${refusal.flag}\``)
				);
		}
	})();
	if (!holds)
		throw Error(`grant flag case ${name} declares ${JSON.stringify(refusal)}: ${message}`);
};

/**
 * What `to_grant_flags` makes of a case's args: the split, or the refusal it declares,
 * with the message of the `TaskError` thrown.
 */
const to_result = ({
	name,
	argv,
	refusal
}: GrantFlagsCase):
	{ cli_args: Array<string>; grant_flags: Array<string> } | { refusal: Refusal; error: string } => {
	let split;
	try {
		split = to_grant_flags(argv);
	} catch (error) {
		if (!is_task_error(error)) throw error;
		if (!refusal) throw Error(`grant flag case ${name} declares no refusal: ${error.message}`);
		check_refusal(name, refusal, error.message);
		return { refusal, error: error.message };
	}
	if (refusal) throw Error(`grant flag case ${name} declares a refusal it doesn't get`);
	return { cli_args: split.cli_args, grant_flags: split.grant_flags };
};

/**
 * One of each kind of arg the split reads: command words and paths in the command slot, each
 * flag of the run spelled well, without its value, and with one it doesn't take, `--help` and
 * the spellings of it that end the run, lookalikes, a lone `--` and `gro` after it, a task arg,
 * and a positional. Only `--help` itself steps over the run, so `-h`, `--help=x`, and `--no-help`
 * end it as any other flag does; a bare `-` is no grant flag, ending the run, and is passed over
 * in the scan before the command; and flags past the run, or in a `--` section, are the
 * command's or forwarded as written.
 */
const TOKENS: Array<string> = [
	'check',
	'run',
	'task',
	'src/x.task.ts',
	'x.ts',
	'-A',
	'-A=x',
	'--allow-temp',
	'--allow-temp=x',
	'--allow-read=.',
	'--allow-read',
	'--allow-read=',
	'--allow-write=.',
	'--allow-env=CI',
	'--allow-run=git',
	'--allow-run-in=bin',
	'--allow-run-env=X',
	'--allow-run-write=git:out',
	'--allow-run-write',
	'--help',
	'-h',
	'--help=x',
	'--no-help',
	'--allow-net=x',
	'--allow-',
	'--allow-READ=.',
	'-allow-read=.',
	'-a',
	'-AA',
	'-',
	'--',
	'gro',
	'--watch',
	'--version',
	'x'
];

/**
 * The longest line enumerated.
 */
const LENGTH = 3;

/**
 * What `to_grant_flags` makes of a line, by position in its args: the args that are grant
 * flags, or the refusal, the arg its flag is and the arg its hint's command is, where it
 * names one.
 */
type Outcome =
	| { outcome: 'split'; grant_flags: Array<number> }
	| {
			outcome: 'refused';
			kind: RefusalKind;
			flag: number | null;
			command: number | null;
	  };

/**
 * The characters that name the outcomes, in the order lines reach them: printable ASCII that
 * JSON doesn't escape. An outcome gained or lost renames those after it, so a diff is read
 * from `outcomes`.
 */
const OUTCOME_KEYS =
	'abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789!#$%&()*+,-./:;<=>?@[]^_{|}~';

const to_line = (stem: string, token: string): string => (stem ? `${stem} ${token}` : token);

const to_argv = (line: string): Array<string> => (line ? line.split(' ') : []);

/**
 * The position in `argv` of `arg`, the first, throwing on none. Where the arg repeats, the
 * first stands for any: the twin compares the args at the positions, which are the same.
 */
const position = (line: string, argv: Array<string>, arg: string): number => {
	const index = argv.indexOf(arg);
	if (index === -1) throw Error(`\`${line}\`: its refusal names ${arg}, which it doesn't hold`);
	return index;
};

/**
 * The outcome of `line`, its refusal read from the message: the kind whose words it holds,
 * the flag it names in backticks, and for `before_command` the hint's command,
 * each checked by `check_refusal`.
 */
const to_outcome = (line: string): Outcome => {
	const argv = to_argv(line);
	let split;
	try {
		split = to_grant_flags(argv);
	} catch (error) {
		if (!is_task_error(error)) throw error;
		const { message } = error;
		const kinds = (Object.keys(REFUSAL_WORDS) as Array<RefusalKind>).filter((kind) =>
			message.includes(REFUSAL_WORDS[kind])
		);
		if (kinds.length !== 1) throw Error(`\`${line}\`: no one kind of refusal: ${message}`);
		const kind = kinds[0]!;
		if (kind === 'run_env_without_run' || kind === 'run_write_without_run') {
			check_refusal(line, { kind }, message);
			return { outcome: 'refused', kind, flag: null, command: null };
		}
		// named last by a flag's value, first otherwise, as `check_refusal` reads it
		const flag =
			kind === 'takes_no_value' || kind === 'takes_a_list'
				? /: `([^`]*)`$/.exec(message)?.[1]
				: /^`([^`]*)` /.exec(message)?.[1];
		if (flag === undefined) throw Error(`\`${line}\`: no flag named: ${message}`);
		if (kind === 'before_command') {
			const hinted = /`gro (.*) [^ ]*`$/.exec(message)?.[1];
			const command = hinted === undefined || hinted === '<command>' ? null : hinted;
			check_refusal(line, { kind, flag, command }, message);
			return {
				outcome: 'refused',
				kind,
				flag: position(line, argv, flag),
				command: command === null ? null : position(line, argv, command)
			};
		}
		check_refusal(line, { kind, flag }, message);
		return {
			outcome: 'refused',
			kind,
			flag: position(line, argv, flag),
			command: null
		};
	}
	// the grant flags are a run of the args in order, the rest the CLI args in order
	const grant_flags: Array<number> = [];
	for (const flag of split.grant_flags) {
		grant_flags.push(argv.indexOf(flag, (grant_flags.at(-1) ?? -1) + 1));
	}
	const rest = argv.filter((_, index) => !grant_flags.includes(index));
	if (grant_flags.includes(-1) || JSON.stringify(rest) !== JSON.stringify(split.cli_args)) {
		throw Error(`\`${line}\`: the split isn't a partition of its args`);
	}
	return { outcome: 'split', grant_flags };
};

export const gen: Gen = ({ origin_path }) => {
	const outcomes: Map<string, { key: string; line: string; outcome: Outcome }> = new Map();
	const lines: Set<string> = new Set();
	const to_key = (line: string): string => {
		lines.add(line);
		const outcome = to_outcome(line);
		const json = JSON.stringify(outcome);
		let found = outcomes.get(json);
		if (!found) {
			const key = OUTCOME_KEYS[outcomes.size];
			if (key === undefined) throw Error('more distinct outcomes than characters to name them');
			outcomes.set(json, (found = { key, line, outcome }));
		}
		return found.key;
	};
	for (const token of TOKENS) {
		if (token.includes(' ') || !token) throw Error(`the token \`${token}\` isn't one arg`);
	}
	const after: Record<string, string> = {};
	let stems = [''];
	for (let length = 1; length <= LENGTH; length++) {
		for (const stem of stems)
			after[stem] = TOKENS.map((token) => to_key(to_line(stem, token))).join('');
		if (length < LENGTH)
			stems = stems.flatMap((stem) => TOKENS.map((token) => to_line(stem, token)));
	}

	const names: Set<string> = new Set();
	for (const { name, argv } of CASES) {
		if (names.has(name)) throw Error(`two grant flag cases are named ${name}`);
		names.add(name);
		if (argv.length > 0 && lines.has(argv.join(' '))) {
			throw Error(`the grant flag case ${name} is enumerated`);
		}
	}
	const fixture = {
		description:
			"Each case's CLI args, the args after the CLI's own path, and what `to_grant_flags` " +
			'(`src/lib/task_args.ts`) makes of them: the grant flags split off and the CLI args left, ' +
			'or its refusal, the kind and flag the case declares, checked against the message it refuses with. ' +
			'Each of `outcomes` is one an enumerated line reaches, with the first that does, by position: ' +
			"the args that are grant flags, or the refusal with the arg its flag is and its hint's command, if any. " +
			'`enumerated` holds, by the start of a line, what `to_grant_flags` makes of it followed by each of `tokens`, ' +
			"a character each, an outcome's `key`. " +
			`Generated by ${origin_path}, never edited by hand.`,
		outcomes: [...outcomes.values()].map(({ key, line, outcome }) => ({
			key,
			argv: to_argv(line),
			...outcome
		})),
		enumerated: { tokens: TOKENS, after },
		cases: CASES.map((c) => ({ name: c.name, argv: c.argv, ...to_result(c) }))
	};
	return {
		filename: '../../crates/gro_cli/tests/fixtures/verb/grant_flags.json',
		content: JSON.stringify(fixture, null, '\t') + '\n'
	};
};
