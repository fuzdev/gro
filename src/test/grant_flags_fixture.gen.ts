import type { Gen } from '#lib/gen.ts';
import { echo_grant_flag, quote_grant_flag } from '#lib/internal/grant_flag_echo.ts';
import { to_grant_flags } from '#lib/task_args.ts';
import { is_task_error } from '#lib/task_error.ts';

import { enumerate, refuse_enumerated_cases, to_argv } from './enumerated_fixture_helpers.ts';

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
	{ name: 'net', argv: ['check', '--allow-net=example.com,localhost:3000'] },
	// the hosts aren't read here, gro's to check
	{ name: 'net_unread', argv: ['check', '--allow-net=https://example.com/'] },
	{
		name: 'net_without_value',
		argv: ['check', '--allow-net'],
		refusal: takes_a_list('--allow-net')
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
			'--allow-net=a.test:1',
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
	// before the command word, a flag that lists and has no `=`, its list typed after a space,
	// is refused as that and not for its place, whatever comes before it
	...[
		'--allow-env',
		'--allow-read',
		'--allow-write',
		'--allow-net',
		'--allow-run',
		'--allow-run-in',
		'--allow-run-env',
		'--allow-run-write'
	].map((flag) => ({
		name: `${flag.slice(2).replaceAll('-', '_')}_before_command_without_value`,
		argv: [flag, 'https://u:pw@a.test/', 'check'],
		refusal: takes_a_list(flag)
	})),
	{
		name: 'net_before_command_after_all_without_value',
		argv: ['-A', '--allow-read=.', '--allow-net', 'https://u:pw@a.test/', 'check'],
		refusal: takes_a_list('--allow-net')
	},
	{
		name: 'net_before_command',
		argv: ['--allow-net=https://u:pw@a.test/', 'check'],
		refusal: {
			kind: 'before_command',
			flag: '--allow-net=https://u:pw@a.test/',
			command: 'check'
		}
	},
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
	{ name: 'path_command_lookalike', argv: ['x.task.ts', '--allow-watch=x'] },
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
 * Flags whose name starts with `--allow-net`, each printed alone and in a command line,
 * so the twin prints them the same: what ends the name, an `=`, any other character no name holds,
 * or nothing, and names that go on past `--allow-net`.
 */
const NET_ECHOES: Array<string> = [
	'--allow-net',
	'--allow-net=',
	'--allow-net=https://u:pw@a.test/?a=b',
	'--allow-net:https://u:pw@a.test/?a=b',
	'--allow-net https://u:pw@a.test/',
	'--allow-net\nhttps://u:pw@a.test/',
	'--allow-net\u001bhttps://u:pw@a.test/',
	'--allow-net\u00e9u:pw',
	'--allow-net\u{1f600}u:pw',
	'--allow-net/u:pw',
	"--allow-net'u:pw",
	'--allow-nets',
	'--allow-nets=u:pw',
	'--allow-net-A_9:u:pw',
	'--allow-net_x=u:pw'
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
 * the flag it names in backticks, as printed (`echo_grant_flag`), where the message names it,
 * first or last, since a message that lists names its flag's name too,
 * and for `before_command` the hint's command.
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
				return message.startsWith(`\`${echo_grant_flag(refusal.flag)}\` `);
			case 'before_command':
				return (
					message.startsWith(`\`${echo_grant_flag(refusal.flag)}\` `) &&
					message.endsWith(
						`\`gro ${refusal.command ?? '<command>'} ${echo_grant_flag(refusal.flag)}\``
					)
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
	'--allow-net=a.test:1',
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
	'--allow-watch=x',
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
		const printed =
			kind === 'takes_no_value' || kind === 'takes_a_list'
				? /: `([^`]*)`$/.exec(message)?.[1]
				: /^`([^`]*)` /.exec(message)?.[1];
		// as typed, or an `--allow-net` list elided
		const flag = argv.find((arg) => arg === printed || echo_grant_flag(arg) === printed);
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

/**
 * Every grant flag `to_grant_flags` knows, in the order its refusal of an unknown one lists them,
 * split by whether it takes a list, so a flag no case names is held to the twin's too.
 */
const to_known_flags = (): { bare: Array<string>; listing: Array<string> } => {
	const refusal = (flag: string): string | null => {
		try {
			to_grant_flags(['check', flag]);
			return null;
		} catch (error) {
			if (!is_task_error(error)) throw error;
			return error.message;
		}
	};
	const flags = [
		...(refusal('--allow-')?.split(` ${REFUSAL_WORDS.no_grant_flag}: they're `)[1] ?? '').matchAll(
			/`([^`]*)`/g
		)
	].map((match) => match[1]!);
	const bare: Array<string> = [];
	const listing: Array<string> = [];
	for (const flag of flags) {
		const message = refusal(flag);
		if (message !== null) check_refusal(flag, takes_a_list(flag), message);
		(message === null ? bare : listing).push(flag);
	}
	if (!bare.length || !listing.length) throw Error('no grant flags are listed');
	return { bare, listing };
};

export const gen: Gen = async ({ origin_path }) => {
	const { outcomes, enumerated, lines } = await enumerate(
		[{ prefix: '', tokens: TOKENS, length: LENGTH }],
		to_outcome
	);
	refuse_enumerated_cases(CASES, lines, 'grant flag');
	const fixture = {
		description:
			"Each case's CLI args, the args after the CLI's own path, and what `to_grant_flags` " +
			'(`src/lib/task_args.ts`) makes of them: the grant flags split off and the CLI args left, ' +
			'or its refusal, the kind and flag the case declares, checked against the message it refuses with. ' +
			'Each of `outcomes` is one an enumerated line reaches, with the first that does, by position: ' +
			"the args that are grant flags, or the refusal with the arg its flag is and its hint's command, if any. " +
			'Each of `enumerated` holds, by the start of a line, what `to_grant_flags` makes of it followed by each of `tokens`, ' +
			"a character each, an outcome's `key`. " +
			'Each of `net_echoes` is a flag as `echo_grant_flag` and `quote_grant_flag` ' +
			'(`src/lib/internal/grant_flag_echo.ts`) print it. ' +
			"`flags` is every grant flag the refusal of an unknown one lists, by whether it's bare or takes a list. " +
			`Generated by ${origin_path}, never edited by hand.`,
		flags: to_known_flags(),
		net_echoes: NET_ECHOES.map((flag) => ({
			flag,
			echoed: echo_grant_flag(flag),
			quoted: quote_grant_flag(flag)
		})),
		outcomes,
		enumerated,
		cases: CASES.map((c) => ({ name: c.name, argv: c.argv, ...to_result(c) }))
	};
	return {
		filename: '../../crates/gro_cli/tests/fixtures/verb/grant_flags.json',
		content: JSON.stringify(fixture, null, '\t') + '\n'
	};
};
