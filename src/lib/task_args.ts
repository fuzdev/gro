import { argv_parse, type Args } from '@fuzdev/fuz_util/args.ts';

import { is_task_path, is_task_path_input, TASK_VERB } from './task.ts';
import { is_task_error, TaskError } from './task_error.ts';
import { to_optional_string, to_positionals } from './internal/task_positionals.ts';
import { echo_grant_flag, quote_grant_flag } from './internal/grant_flag_echo.ts';
import { shell_quote } from './internal/shell_quote.ts';

/**
 * The task the CLI names and its args, parsed from the CLI args.
 */
export interface CliTaskArgs {
	/**
	 * The first positional arg, `''` for none. It's `TASK_VERB`, a builtin's name, or anything else
	 * that was typed, as nothing here checks it.
	 */
	task_name: string;
	/**
	 * The path after `TASK_VERB`, `null` when absent or for any other `task_name`.
	 */
	task_path: string | null;
	args: Args;
}

/**
 * The builtin whose script args the CLI leaves unparsed, `gro run <path> ...rest`,
 * and which it runs like `node`, printing no timings.
 * @internal
 */
export const RUN_TASK_NAME = 'run';

/**
 * Matches the help flag, the one flag `gro run` takes before its path
 * and `gro task` takes with no path.
 */
const HELP_FLAG_MATCHER = /^--(no-)?help(=|$)/;

/**
 * The index in `cli_args` of the path of `gro task [flags] <path>`,
 * the first arg after `task` that doesn't start with `-`, before any `--`,
 * or `-1` when there's none.
 * Only `task` as the first arg counts, the documented form.
 */
const to_task_path_index = (cli_args: ReadonlyArray<string>): number => {
	if (cli_args[0] !== TASK_VERB) return -1;
	for (let i = 1; i < cli_args.length; i++) {
		const arg = cli_args[i]!;
		if (arg === '--') return -1;
		if (!arg.startsWith('-')) return i;
	}
	return -1;
};

/**
 * The index in `cli_args` of the script path of `gro run [gro flags] [--] <path> ...rest`,
 * the first arg after `run` that doesn't start with `-`, so a flag before the path never takes a value.
 * A `--` before it ends Gro's flags, and the path is whatever arg follows:
 * `gro run -- -a.js` runs `-a.js` and `gro run -- --` runs `--`.
 * `-1` when `cli_args` doesn't run a script.
 */
const to_run_path_index = (cli_args: ReadonlyArray<string>): number => {
	if (cli_args[0] !== RUN_TASK_NAME) return -1;
	for (let i = 1; i < cli_args.length; i++) {
		const arg = cli_args[i]!;
		if (arg === '--') return i + 1 < cli_args.length ? i + 1 : -1;
		if (!arg.startsWith('-')) return i;
	}
	return -1;
};

/**
 * Refuses a flag before the path of `gro task [flags] <path>`,
 * which would otherwise take the path as its value and list `src/` instead.
 * `gro task` with no path takes `--help`, which the listing ignores.
 * @param grant_flags - the grant flags split off the args, which the hint keeps after the command
 * @throws TaskError naming the form with the flags after the path
 */
const assert_no_task_flags_before_path = (
	cli_args: ReadonlyArray<string>,
	grant_flags: ReadonlyArray<string>
): void => {
	if (cli_args[0] !== TASK_VERB) return;
	const path_index = to_task_path_index(cli_args);
	const forwarded_index = cli_args.indexOf('--');
	const flags = cli_args.slice(
		1,
		path_index !== -1 ? path_index : forwarded_index === -1 ? cli_args.length : forwarded_index
	);
	if (!flags.length) return;
	if (path_index === -1 && flags.every((flag) => HELP_FLAG_MATCHER.test(flag))) return;
	// the refusal reads the first arg not starting with `-` as the path, which may be a flag's value,
	// as in `--max 3 x.task.ts`, so the hint takes the first task path instead,
	// and repeats every other arg before any `--` after it, in order
	const args = cli_args.slice(1, forwarded_index === -1 ? cli_args.length : forwarded_index);
	// a flag's own `=` value, like `--out=a.task.ts`, is never the path;
	// with no task path, the refusal's path is the hint's when only help flags,
	// which take no value, come before it, as in `gro task --help src/lib`
	const task_path_index = args.findIndex((arg) => !arg.startsWith('-') && is_task_path(arg));
	const hint_path_index =
		task_path_index === -1 && path_index !== -1 && flags.every((f) => HELP_FLAG_MATCHER.test(f))
			? path_index - 1
			: task_path_index;
	throw new TaskError(
		`\`gro ${TASK_VERB}\` takes no flags before the path, so flags for the task go after it: ` +
			to_path_first_hint(
				TASK_VERB,
				grant_flags,
				args,
				hint_path_index,
				true,
				false,
				forwarded_index === -1 ? [] : cli_args.slice(forwarded_index)
			)
	);
};

/**
 * Matches a script `gro run` likely runs, a JS or TS module, for its refusal's hint.
 */
const SCRIPT_PATH_MATCHER = /\.[cm]?[jt]sx?$/;

/**
 * The hint for a refused `gro <command> [flags] <path>`: the command with the path
 * at `path_index` in `args` first, or `<path>` when it's `-1`,
 * then every other arg in order, as written, so a `--no-x` or a flag's value stays the user's,
 * each quoted for a shell (`shell_quote`), so the hint is a command to run
 * once an `--allow-net` list, which prints elided (`quote_grant_flag`), is put back.
 * @param grant_flags - the grant flags given, kept right after the command, where they go
 * @param keep_pre_path_help - whether a `--help` before the path is the task's, kept,
 *   or Gro's own, like `gro run`'s, dropped
 * @param path_separated - whether the path follows a `--`, kept before it, which one like `-a.js` needs
 * @param rest - args appended after the others, like the forwarded sections from the first `--`
 */
const to_path_first_hint = (
	command: string,
	grant_flags: ReadonlyArray<string>,
	args: Array<string>,
	path_index: number,
	keep_pre_path_help: boolean,
	path_separated: boolean,
	rest: Array<string> = []
): string =>
	`\`gro ${command} ${[
		...grant_flags.map(quote_grant_flag),
		...(path_separated ? ['--'] : []),
		path_index === -1 ? '<path>' : shell_quote(args[path_index]!),
		...args
			.filter(
				(arg, i) =>
					i !== path_index &&
					(keep_pre_path_help ||
						(path_index !== -1 && i > path_index) ||
						!HELP_FLAG_MATCHER.test(arg))
			)
			.map(shell_quote),
		...rest.map(shell_quote)
	].join(' ')}\``;

/**
 * The grant flags that take a list after `=`, as gro reads them.
 */
const GRANT_FLAGS_LISTING: ReadonlySet<string> = new Set([
	'--allow-env',
	'--allow-read',
	'--allow-write',
	'--allow-net',
	'--allow-run',
	'--allow-run-in',
	'--allow-run-env',
	'--allow-run-write'
]);

/**
 * What follows a listing grant flag's `=` in the example a refusal shows:
 * `--allow-run-write` names a program first.
 */
const grant_flag_example = (name: string): string =>
	name === '--allow-run-write' ? 'vitest:src' : name === '--allow-net' ? 'example.com' : 'a,b';

/**
 * The grant flags that take no value, `-A` granting everything.
 */
const GRANT_FLAGS_BARE: ReadonlySet<string> = new Set(['-A', '--allow-temp']);

/**
 * Whether `arg` is spelled as a grant flag, `-A` or one starting `--allow-`, valid or not.
 */
const is_grant_flag_like = (arg: string): boolean => arg === '-A' || arg.startsWith('--allow-');

/**
 * The refusal of a listing grant flag with nothing after an `=`, or with no `=`.
 * @param flag - the flag as given, its `name` or `name=`
 */
const to_takes_a_list_error = (name: string, flag: string): TaskError =>
	new TaskError(
		`\`${name}\` takes a list after \`=\`, like \`${name}=${grant_flag_example(name)}\`: \`${flag}\``
	);

/**
 * Refuses a listing grant flag with no `=` among `misplaced`, before anything is said of its place:
 * moved, it would be refused again, and the arg after it, which a hint would print,
 * is likely its list, which can hold a credential.
 */
const assert_misplaced_grant_flags_list = (misplaced: ReadonlyArray<string>): void => {
	const flag = misplaced.find((arg) => GRANT_FLAGS_LISTING.has(arg));
	if (flag !== undefined) throw to_takes_a_list_error(flag, flag);
};

export interface CliGrantFlags {
	/**
	 * The grant flags, as written, in order.
	 */
	grant_flags: Array<string>;
	/**
	 * The CLI args without them, everything else verbatim.
	 */
	cli_args: Array<string>;
}

/**
 * Splits off the grant flags right after the command word,
 * as in `gro check --allow-run=git --allow-run-env='GIT_*' --watch`
 * or `gro task --allow-read=. src/x.task.ts`.
 * A `--help` among them stays in `cli_args`, so `gro run --help --allow-read=. x.ts` asks for `run`'s help.
 * A grant flag after any other arg stays too: `to_task_args` refuses one the command would read as its own.
 * Only the flags' spelling is checked, not the names or directories they list.
 * @param cli_args - the args after the CLI's own path, the command word first
 * @throws TaskError for a grant flag before the command word, the first that takes a list and has
 *   no `=`, else the first, for one right after the command word that's misspelled,
 *   lacks its value, or has one it doesn't take, and for `gro run` when one needs another
 *   that isn't given, like `--allow-run-write` without `--allow-run`
 */
export const to_grant_flags = (cli_args: ReadonlyArray<string>): CliGrantFlags => {
	const leading_end = cli_args.findIndex((arg) => arg === '--' || !arg.startsWith('-'));
	const misplaced = cli_args
		.slice(0, leading_end === -1 ? undefined : leading_end)
		.filter(is_grant_flag_like);
	if (misplaced.length) {
		assert_misplaced_grant_flags_list(misplaced);
		const flag = misplaced[0]!;
		// the command word after the flags, if any, before any `--`
		const end = cli_args.indexOf('--');
		const command = cli_args
			.slice(0, end === -1 ? undefined : end)
			.find((arg) => !arg.startsWith('-'));
		throw new TaskError(
			`\`${echo_grant_flag(flag)}\` comes before the command: grant flags go right after the command word, ` +
				`like \`gro ${command === undefined ? '<command>' : shell_quote(command)} ${quote_grant_flag(flag)}\``
		);
	}
	const grant_flags: Array<string> = [];
	const command = cli_args[0];
	// with no command word, the args start with a flag or `--`, or with a path the CLI refuses
	// there, its flags the task's, and there's no run
	const has_command =
		command !== undefined && !command.startsWith('-') && !is_task_path_input(command);
	let end = has_command ? 1 : cli_args.length;
	const help_flags: Array<string> = [];
	for (; end < cli_args.length; end++) {
		const flag = cli_args[end]!;
		if (flag === '--help') {
			help_flags.push(flag);
			continue;
		}
		if (!is_grant_flag_like(flag)) break;
		const equals_index = flag.indexOf('=');
		const name = equals_index === -1 ? flag : flag.slice(0, equals_index);
		if (GRANT_FLAGS_BARE.has(name)) {
			if (equals_index !== -1)
				throw new TaskError(`\`${name}\` takes no value: \`${echo_grant_flag(flag)}\``);
		} else if (GRANT_FLAGS_LISTING.has(name)) {
			if (equals_index === -1 || equals_index === flag.length - 1) {
				throw to_takes_a_list_error(name, flag);
			}
		} else {
			throw new TaskError(
				`\`${echo_grant_flag(flag)}\` is no grant flag: they're ${[
					...GRANT_FLAGS_BARE,
					...GRANT_FLAGS_LISTING
				]
					.map((f) => `\`${f}\``)
					.join(', ')}`
			);
		}
		grant_flags.push(flag);
	}
	if (
		command === RUN_TASK_NAME &&
		grant_flags.some((f) => f.startsWith('--allow-run-env=')) &&
		!grant_flags.some((f) => f.startsWith('--allow-run=') || f.startsWith('--allow-run-in='))
	) {
		throw new TaskError(
			`\`--allow-run-env\` passes variables to the programs \`--allow-run\` or \`--allow-run-in\` grants, ` +
				`and \`gro ${RUN_TASK_NAME}\` was given neither`
		);
	}
	if (
		command === RUN_TASK_NAME &&
		grant_flags.some((f) => f.startsWith('--allow-run-write=')) &&
		!grant_flags.some((f) => f.startsWith('--allow-run='))
	) {
		throw new TaskError(
			`\`--allow-run-write\` lets a program \`--allow-run\` grants write, ` +
				`and \`gro ${RUN_TASK_NAME}\` was given no \`--allow-run\``
		);
	}
	return {
		grant_flags,
		cli_args: grant_flags.length ? [command!, ...help_flags, ...cli_args.slice(end)] : [...cli_args]
	};
};

/**
 * Refuses an arg spelled as a grant flag after the command word, where the command would take it
 * as its own arg: after a `gro task` path, among a builtin's own args, and before the script's path
 * of `gro run`, whose args after that path are the script's. So the `--allow-` prefix is reserved
 * for grant flags before the first `--`, and a task's own flag can't start with it.
 * An arg is matched whole, so a flag's own `=` value, like `--name=--allow-read=.`, is that flag's.
 * Nothing is refused with no command word, a path or flag first, as there's nothing to move the flag after.
 * @param cli_args - the CLI args with the run of grant flags after the command word split off
 * @param grant_flags - the grant flags split off, which the hint keeps first
 * @throws TaskError naming the first such arg that takes a list and has no `=`, or with none,
 *   the first such arg and the command line with every grant flag right after the command word,
 *   the ones given there first, every other arg in order, an `--allow-net` list elided (`echo_grant_flag`)
 */
const assert_no_grant_flags_after_command = (
	cli_args: ReadonlyArray<string>,
	grant_flags: ReadonlyArray<string>
): void => {
	const command = cli_args[0];
	if (command === undefined || command.startsWith('-') || is_task_path_input(command)) return;
	const run_path_index = to_run_path_index(cli_args);
	const forwarded_index = cli_args.indexOf('--');
	const unforwarded_end = forwarded_index === -1 ? cli_args.length : forwarded_index;
	// `gro run -- <path>` ends at its path, so a path spelled like a grant flag is the script;
	// a flag other than `--help` before an unseparated path refuses the run,
	// and its hint names a script past what run read as the path, which may be a flag's value
	const run_path_may_be_a_value =
		run_path_index !== -1 &&
		cli_args[run_path_index - 1] !== '--' &&
		cli_args.slice(1, run_path_index).some((arg) => !HELP_FLAG_MATCHER.test(arg));
	const run_script_index = run_path_may_be_a_value
		? cli_args.findIndex(
				(arg, i) =>
					i >= run_path_index &&
					i < unforwarded_end &&
					!arg.startsWith('-') &&
					SCRIPT_PATH_MATCHER.test(arg)
			)
		: -1;
	const end =
		run_path_index === -1
			? unforwarded_end
			: !run_path_may_be_a_value
				? run_path_index
				: run_script_index === -1
					? unforwarded_end
					: run_script_index;
	const is_misplaced = (arg: string, i: number): boolean => i < end && is_grant_flag_like(arg);
	const misplaced = cli_args.filter(is_misplaced);
	if (!misplaced.length) return;
	assert_misplaced_grant_flags_list(misplaced);
	throw new TaskError(
		`\`${echo_grant_flag(misplaced[0]!)}\` is the command's own arg where it is, not a grant: ` +
			`grant flags go right after the command word, like \`gro ${[
				shell_quote(command),
				...grant_flags.map(quote_grant_flag),
				...misplaced.map(quote_grant_flag),
				...cli_args.filter((arg, i) => i > 0 && !is_misplaced(arg, i)).map(shell_quote)
			].join(' ')}\``
	);
};

/**
 * Parses the task and its `args` from the CLI args, ignoring everything from the first `--`,
 * except for `gro run`.
 *
 * - `gro task <path>` takes one more positional, the path, and no flag before it.
 *   With no path it takes only `--help` or `--no-help`.
 * - `gro run [--help] [--] <path> ...rest` takes the same flags before the path. The path and `rest`
 *   are the positionals, unparsed and with any `--`, so the script gets exactly what follows its path.
 *   After a `--` the next arg is the path, whatever it is.
 *
 * `args._` is absent, not empty, with no positionals left, so a schema's default applies.
 * @throws TaskError for a flag those forms don't take, an arg spelled as a grant flag where the
 *   command would read it as its own, and a flag that replaces the positional args, like `--_`
 * @param cli_args - the args after the CLI's own path, the task name first, as in the `args` host module,
 *   with no grant flags, which `to_grant_flags` splits off
 * @param grant_flags - the grant flags split off, which a refusal's hint keeps
 */
export const to_task_args = (
	cli_args: ReadonlyArray<string>,
	grant_flags: ReadonlyArray<string> = []
): CliTaskArgs => {
	assert_no_grant_flags_after_command(cli_args, grant_flags);
	assert_no_task_flags_before_path(cli_args, grant_flags);
	const run_path_index = to_run_path_index(cli_args);
	const forwarded_index = cli_args.indexOf('--');
	// a `--` before the script's path ends Gro's flags and is neither Gro's nor the script's
	const run_separated = run_path_index !== -1 && cli_args[run_path_index - 1] === '--';
	const end =
		run_path_index !== -1
			? run_path_index - (run_separated ? 1 : 0)
			: forwarded_index === -1
				? cli_args.length
				: forwarded_index;
	const raw_argv = cli_args.slice(0, end);
	const args = argv_parse(raw_argv);
	const positionals = to_positionals(args, raw_argv);
	const task_name = to_optional_string(positionals.shift()) ?? '';
	const task_path = task_name === TASK_VERB ? to_optional_string(positionals.shift()) : null;
	if (run_path_index !== -1) {
		if (Object.keys(args).some((key) => key !== '_' && key !== 'help')) {
			// the refusal reads the first arg not starting with `-` as the path,
			// which may be a flag's value, as in `--max 3 x.ts`,
			// so the hint takes the first arg naming a JS or TS module instead, `<path>` with none,
			// and repeats every other arg after `run`, the script's included, in order;
			// a path after a `--` is the path, kept after its `--`, which one like `-a.js` needs;
			// a `--` before a path the matcher found is dropped, as the script would get it as an arg
			const run_args = cli_args.slice(1);
			let hint_path_index: number;
			if (run_separated) {
				run_args.splice(end - 1, 1);
				hint_path_index = end - 1;
			} else {
				hint_path_index = run_args.findIndex(
					(arg) => !arg.startsWith('-') && SCRIPT_PATH_MATCHER.test(arg)
				);
				const separator_index = run_args.indexOf('--');
				if (separator_index !== -1 && separator_index < hint_path_index) {
					run_args.splice(separator_index, 1);
					hint_path_index--;
				}
			}
			throw new TaskError(
				`\`gro ${RUN_TASK_NAME}\` takes no flags before the path, so flags for the script go after it: ` +
					to_path_first_hint(
						RUN_TASK_NAME,
						grant_flags,
						run_args,
						hint_path_index,
						false,
						run_separated
					)
			);
		}
		positionals.push(...cli_args.slice(run_path_index));
	}
	if (!positionals.length) delete (args as Args)._; // enable schema defaults
	return { task_name, task_path, args };
};

/**
 * The script `gro run` runs, as the CLI args name it.
 */
export interface CliRunScript {
	path: string;
	/**
	 * Everything after the path, verbatim.
	 */
	argv: Array<string>;
	/**
	 * The grant flags before the path, as written, in order.
	 */
	grant_flags: Array<string>;
}

/**
 * Reads the script `gro run [grant flags] [--] <path> ...rest` runs, whether or not it exists.
 * `null` when `cli_args` run none: for another command, one with no path, one with `--help`
 * or `--no-help` before the path, and one `to_grant_flags` or `to_task_args` refuses,
 * whose refusal is theirs to throw.
 * @param cli_args - the args after the CLI's own path, grant flags included
 */
export const to_run_script = (cli_args: ReadonlyArray<string>): CliRunScript | null => {
	if (cli_args[0] !== RUN_TASK_NAME) return null;
	try {
		const { cli_args: args, grant_flags } = to_grant_flags(cli_args);
		const path_index = to_run_path_index(args);
		if (path_index === -1 || 'help' in to_task_args(args, grant_flags).args) return null;
		return { path: args[path_index]!, argv: args.slice(path_index + 1), grant_flags };
	} catch (error) {
		if (is_task_error(error)) return null;
		throw error;
	}
};

/**
 * The CLI args from the first `--` on, that `--` included, or empty without one.
 * `gro run <path> ...rest` has none, as everything after the path is the script's.
 * @param cli_args - the args after the CLI's own path, as in the `args` host module
 */
export const to_raw_rest_args = (cli_args: ReadonlyArray<string>): Array<string> => {
	if (to_run_path_index(cli_args) !== -1) return [];
	const forwarded_index = cli_args.indexOf('--');
	return forwarded_index === -1 ? [] : cli_args.slice(forwarded_index);
};
