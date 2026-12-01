import { argv_parse, type Args } from '@fuzdev/fuz_util/args.ts';

import { is_task_path, is_task_path_input, TASK_VERB, to_task_path } from './task.ts';
import { TaskError } from './task_error.ts';
import type { FsPaths } from './fs_paths.ts';
import {
	is_removed_builtin_prefix,
	to_removed_builtin_prefix_message,
	to_task_path_without_verb_message
} from './internal/task_hints.ts';

/**
 * The task the CLI names and its args, parsed from the CLI args.
 */
export interface CliTaskArgs {
	/**
	 * The first positional arg: a builtin name, `TASK_VERB`, or `''` for none.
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
 * The index in `cli_args` of the path of `gro <command> [flags] <path>`,
 * the first arg after `command` that doesn't start with `-`, before any `--`,
 * or `-1` when there's none.
 * Only `command` as the first arg counts, the documented form.
 */
const to_path_index = (cli_args: ReadonlyArray<string>, command: string): number => {
	if (cli_args[0] !== command) return -1;
	for (let i = 1; i < cli_args.length; i++) {
		const arg = cli_args[i]!;
		if (arg === '--') return -1;
		if (!arg.startsWith('-')) return i;
	}
	return -1;
};

/**
 * The index in `cli_args` of the script path of `gro run [gro flags] <path> ...rest`,
 * so a flag before the path never takes a value,
 * or `-1` when `cli_args` doesn't run a script.
 */
const to_run_path_index = (cli_args: ReadonlyArray<string>): number =>
	to_path_index(cli_args, RUN_TASK_NAME);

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
	const path_index = to_path_index(cli_args, TASK_VERB);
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
 * then every other arg in order, raw, so a `--no-x` or a flag's value stays as written.
 * @param grant_flags - the grant flags given, kept right after the command, where they go
 * @param keep_pre_path_help - whether a `--help` before the path is the task's, kept,
 *   or Gro's own, like `gro run`'s, dropped
 * @param rest - args appended verbatim, like the forwarded sections from the first `--`
 */
const to_path_first_hint = (
	command: string,
	grant_flags: ReadonlyArray<string>,
	args: Array<string>,
	path_index: number,
	keep_pre_path_help: boolean,
	rest: Array<string> = []
): string =>
	`\`gro ${command} ${[
		...grant_flags,
		path_index === -1 ? '<path>' : args[path_index]!,
		...args.filter(
			(arg, i) =>
				i !== path_index &&
				(keep_pre_path_help ||
					(path_index !== -1 && i > path_index) ||
					!HELP_FLAG_MATCHER.test(arg))
		),
		...rest
	].join(' ')}\``;

/**
 * The grant flags that take a list after `=`, as gro reads them.
 */
const GRANT_FLAGS_LISTING: ReadonlySet<string> = new Set([
	'--allow-env',
	'--allow-read',
	'--allow-write',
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
	name === '--allow-run-write' ? 'vitest:src' : 'a,b';

/**
 * The grant flags that take no value, `-A` granting everything.
 */
const GRANT_FLAGS_BARE: ReadonlySet<string> = new Set(['-A', '--allow-temp']);

/**
 * Whether `arg` is spelled as a grant flag, `-A` or one starting `--allow-`, valid or not.
 */
const is_grant_flag_like = (arg: string): boolean => arg === '-A' || arg.startsWith('--allow-');

/**
 * The CLI args with the grant flags split off.
 */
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
 * Splits the grant flags off the CLI args: the run of them right after the command word,
 * like `gro check --allow-run=git --allow-run-env='GIT_*' --watch` or `gro task --allow-read=. src/x.task.ts`,
 * the grammar of `gro run`, which enforces them.
 * A `--help` in the run is kept for the command, as `gro run` takes it among its flags,
 * so `gro run --help --allow-read=. x.ts` splits off the grant and asks for `run`'s help,
 * never handing the grant flag to the script.
 * Anything after the run is the command's, so a flag spelled `--allow-*` there is a task arg,
 * and everything from the first `--` is forwarded as written.
 * Only the flags' spelling is checked here, not the names or directories they list.
 * @param cli_args - the args after the CLI's own path, the command word first
 * @throws TaskError for a grant flag before the command word, a flag in the run spelled
 *   `--allow-*` that's no grant flag, one that lists with no list or `--allow-temp` with a value,
 *   `gro run` given `--allow-run-env` with neither `--allow-run` nor `--allow-run-in`,
 *   and `gro run` given `--allow-run-write` with no `--allow-run`
 */
export const to_grant_flags = (cli_args: ReadonlyArray<string>): CliGrantFlags => {
	for (const arg of cli_args) {
		if (arg === '--' || !arg.startsWith('-')) break;
		if (is_grant_flag_like(arg)) {
			// the command word after the flags, if any, before any `--`
			const end = cli_args.indexOf('--');
			const command =
				cli_args.slice(0, end === -1 ? undefined : end).find((a) => !a.startsWith('-')) ??
				'<command>';
			throw new TaskError(
				`\`${arg}\` comes before the command: grant flags go right after the command word, ` +
					`like \`gro ${command} ${arg}\``
			);
		}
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
			if (equals_index !== -1) throw new TaskError(`\`${name}\` takes no value: \`${flag}\``);
		} else if (GRANT_FLAGS_LISTING.has(name)) {
			if (equals_index === -1 || equals_index === flag.length - 1) {
				throw new TaskError(
					`\`${name}\` takes a list after \`=\`, like \`${name}=${grant_flag_example(name)}\`: \`${flag}\``
				);
			}
		} else {
			throw new TaskError(
				`\`${flag}\` is no grant flag: they're ${[...GRANT_FLAGS_BARE, ...GRANT_FLAGS_LISTING]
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
 * Parses the task and its `args` from the CLI args, ignoring anything after any `--`.
 * `gro task <path>` consumes one more positional, the path, and refuses a flag before it.
 * `gro run [--help] <path> ...rest` refuses any other flag before the path
 * and appends the path and `rest` verbatim to the positionals,
 * unparsed and including any `--`, so the script gets exactly what follows its path.
 * @throws TaskError when a flag replaces the positional args, like `--_` or `--no-_`,
 *   `gro run` has a flag other than `--help` before its path,
 *   or `gro task` has a flag before its path or one other than `--help` with none
 * @param cli_args - the args after the CLI's own path, the task name first, as in the `args` host module,
 *   with no grant flags, which `to_grant_flags` splits off
 * @param grant_flags - the grant flags split off, which a refusal's hint keeps
 */
export const to_task_args = (
	cli_args: ReadonlyArray<string>,
	grant_flags: ReadonlyArray<string> = []
): CliTaskArgs => {
	assert_no_task_flags_before_path(cli_args, grant_flags);
	const run_path_index = to_run_path_index(cli_args);
	const forwarded_index = cli_args.indexOf('--');
	const end =
		run_path_index !== -1
			? run_path_index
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
			// and repeats every other arg after `run`, the script's included, in order
			const run_args = cli_args.slice(1);
			throw new TaskError(
				`\`gro ${RUN_TASK_NAME}\` takes no flags before the path, so flags for the script go after it: ` +
					to_path_first_hint(
						RUN_TASK_NAME,
						grant_flags,
						run_args,
						run_args.findIndex((arg) => !arg.startsWith('-') && SCRIPT_PATH_MATCHER.test(arg)),
						false
					)
			);
		}
		positionals.push(...cli_args.slice(run_path_index));
	}
	if (!positionals.length) delete (args as Args)._; // enable schema defaults
	return { task_name, task_path, args };
};

type Positional = string | number | boolean;

const to_optional_string = (v: Positional | undefined): string | null =>
	v === undefined ? null : String(v);

/**
 * Gets the positional args parsed from `argv`,
 * throwing a usage error when a flag like `--_` or `--no-_` replaced them.
 */
const to_positionals = (args: Args, argv: Array<string>): Array<Positional> => {
	const positionals: unknown = args._;
	if (Array.isArray(positionals)) return positionals;
	throw new TaskError(
		`\`_\` holds the positional args and can't be set by a flag like \`--_\` or \`--no-_\`: \`${argv.join(' ')}\``
	);
};

/**
 * Gets the array of raw string args starting with the first `--`, if any.
 * `gro run <path> ...rest` has none, as everything after the path is the script's.
 * @param cli_args - the args after the CLI's own path, as in the `args` host module
 */
export const to_raw_rest_args = (cli_args: ReadonlyArray<string>): Array<string> => {
	if (to_run_path_index(cli_args) !== -1) return [];
	const forwarded_index = cli_args.indexOf('--');
	return forwarded_index === -1 ? [] : cli_args.slice(forwarded_index);
};

/**
 * Splits `raw_rest_args` into its sections, each the verbatim args after a `--`
 * up to the next, skipping empty sections.
 */
const to_forwarded_sections = (raw_rest_args: ReadonlyArray<string>): Array<Array<string>> => {
	const sections: Array<Array<string>> = [];
	let section: Array<string> | undefined;
	for (const arg of raw_rest_args) {
		if (arg === '--') {
			if (section?.length) sections.push(section);
			section = [];
		} else if (section) {
			section.push(arg);
		}
	}
	if (section?.length) sections.push(section);
	return sections;
};

/**
 * The command that marks a forwarded section as args to a Gro task.
 */
const GRO_COMMAND = 'gro';

/**
 * Gets the verbatim args forwarded to the outside tool `command`, unparsed,
 * from the section after a `--` whose first arg is `command`, the last one when several are.
 * Given `gro check -- eslint --max-warnings -1 -- tsc --noEmit`,
 * `'eslint'` returns `['--max-warnings', '-1']`.
 * Gro tasks get parsed args with `to_forwarded_args` instead.
 * A literal `--` can't be forwarded, as it separates the sections.
 * @param command - the tool's CLI name, the section's first arg
 * @param raw_rest_args - the CLI args from the first `--` on, from `to_raw_rest_args`
 * @returns the args after `command`, empty when no section names it
 */
export const to_forwarded_argv = (
	command: string,
	raw_rest_args: ReadonlyArray<string>
): Array<string> =>
	to_forwarded_sections(raw_rest_args)
		.findLast((section) => section[0] === command)
		?.slice(1) ?? [];

/**
 * Gets the verbatim args of the first section after a `--`,
 * the section the CLI gives the task it invokes as its `implicit_rest_args`,
 * for a tool the task runs without the section naming it, like `gro test -- --watch` for vitest.
 * A first section starting with `gro` is a Gro task's, so it's none;
 * a task drops one starting with its own tool's name, an explicit section `to_forwarded_argv` reads.
 * @param raw_rest_args - the CLI args from the first `--` on
 * @returns the first section's args, empty when absent
 */
export const to_implicit_rest_args = (raw_rest_args: ReadonlyArray<string>): Array<string> => {
	if (!raw_rest_args.length) return [];
	// only the section right after the first `--`, empty when another `--` follows at once
	const end = raw_rest_args.indexOf('--', 1);
	const section = raw_rest_args.slice(1, end === -1 ? undefined : end);
	return section[0] === GRO_COMMAND ? [] : section;
};

/**
 * Gets the sections of `raw_rest_args` that start with a flag, which no builtin reads:
 * a tool's section starts with the tool's name and a Gro task's with `gro`,
 * so a flag-first section is read only as a task's first section, like `gro test -- --watch`.
 * Sections count by position, empty ones included, so in `-- -- --dry` the flag-first one is the second.
 * The CLI refuses these for a builtin rather than drop them,
 * since `gro publish -- --dry` would otherwise publish.
 * @param raw_rest_args - the CLI args from the first `--` on, from `to_raw_rest_args`
 * @param reads_first_section - whether the task reads its first section, its `implicit_rest_args`
 * @returns each flag-first section's args that the task doesn't read, in order
 */
export const to_unread_flag_sections = (
	raw_rest_args: ReadonlyArray<string>,
	reads_first_section: boolean
): Array<Array<string>> => {
	const sections: Array<Array<string>> = [];
	for (const arg of raw_rest_args) {
		if (arg === '--') sections.push([]);
		else sections.at(-1)?.push(arg);
	}
	return sections.filter(
		(section, i) => section[0]?.startsWith('-') && !(i === 0 && reads_first_section)
	);
};

/**
 * Whether `forwarded_argv` names the flag `name`, by a scan of flag names, not a parse:
 * `--name`, `--name=…`, `--no-name`, or `--no-name=…`,
 * and a one-character `name` also as a short flag starting `-name`, like `-o` or `-odist`
 * (not a later letter of a group like `-wo`).
 * Tasks use it to drop a flag of their own that the user's forwarded text overrides.
 * @param forwarded_argv - the verbatim forwarded args, from `to_forwarded_argv`
 * @param name - the flag name without dashes
 * @param ignore_case - match the long forms case-insensitively, for tools like `tsc`
 */
export const has_forwarded_flag = (
	forwarded_argv: Array<string>,
	name: string,
	ignore_case = false
): boolean => {
	const target = ignore_case ? name.toLowerCase() : name;
	return forwarded_argv.some((arg) => {
		if (arg.startsWith('--')) {
			const equals_index = arg.indexOf('=');
			let flag = equals_index === -1 ? arg.slice(2) : arg.slice(2, equals_index);
			if (ignore_case) flag = flag.toLowerCase();
			return flag === target || flag === 'no-' + target;
		}
		return name.length === 1 && arg.length > 1 && arg[0] === '-' && arg[1] === name;
	});
};

/**
 * Gets the value of the last flag `name` in `forwarded_argv`, by a scan, not a parse:
 * `--name value` or `--name=value`, and for a one-character `short`, `-short value` or `-shortvalue`,
 * not inside a group of short flags like `-wo dir`.
 * @param forwarded_argv - the verbatim forwarded args, from `to_forwarded_argv`
 * @param name - the long flag name without dashes
 * @param short - the one-character short flag name, if any
 * @returns the value, or `null` when the flag is absent or has no value
 */
export const to_forwarded_flag_value = (
	forwarded_argv: Array<string>,
	name: string,
	short?: string
): string | null => {
	let value: string | null = null;
	for (let i = 0; i < forwarded_argv.length; i++) {
		const arg = forwarded_argv[i]!;
		const next = forwarded_argv[i + 1];
		if (arg === '--' + name || (short !== undefined && arg === '-' + short)) {
			value = next ?? null;
			i++;
		} else if (arg.startsWith('--' + name + '=')) {
			value = arg.slice(name.length + 3);
		} else if (short !== undefined && arg.length > 2 && arg.startsWith('-' + short)) {
			value = arg.slice(2);
		}
	}
	return value;
};

/**
 * Gets the parsed args forwarded to the Gro task `command`,
 * like `gro test` given `gro check -- gro test --coverage`, or `{}` when none are.
 * Outside tools get verbatim args with `to_forwarded_argv` instead.
 * @param command - `gro` and the task name, from `to_task_command`
 * @param raw_rest_args - the CLI args from the first `--` on, from `to_raw_rest_args`
 * @param fs_paths - its project is the root a section's task path is relative to
 * @throws TaskError when a `gro` section is malformed, see `to_forwarded_args_by_command`
 */
export const to_forwarded_args = async (
	command: string,
	raw_rest_args: ReadonlyArray<string>,
	fs_paths: FsPaths
): Promise<Args> => (await to_forwarded_args_by_command(raw_rest_args, fs_paths))[command] ?? {};

/**
 * Merges `forwarded` args over `args`, moving each forwarded key after every key of `args`.
 * `args_parse` resolves a `no-x` pair given both ways to the later key,
 * so a forwarded `--color` overrides a direct `-C` (an alias of `no-color`),
 * where a spread keeps the overridden key at its original position.
 * Keys match by spelling, not by schema alias, so a forwarded alias (`-n`) doesn't displace
 * a direct canonical key (`--name`), which `args_parse` prefers.
 * @param args - the direct args, if any, not mutated
 * @param forwarded - the args forwarded to this command, which win over `args`
 * @returns a new object with the keys of `args` not in `forwarded`, then the keys of `forwarded`
 */
export const merge_forwarded_args = (args: Args | undefined, forwarded: Args): Args => {
	// `fromEntries` and spread define own keys, so an own `__proto__` arg stays an own key
	const unforwarded = args
		? Object.fromEntries(Object.entries(args).filter(([key]) => !Object.hasOwn(forwarded, key)))
		: {};
	return { ...unforwarded, ...forwarded };
};

/**
 * Parses each Gro task section of `raw_rest_args`, those after a `--` whose first arg is `gro`,
 * into args keyed by `gro` and the task name: `-- gro test --a` is keyed `gro test`,
 * and `-- gro task src/lib/x.task.ts --a` is keyed by `gro task` and the normalized path.
 * Other sections are left verbatim for outside tools, see `to_forwarded_argv`.
 * When a task has several sections, the last one wins.
 * @param raw_rest_args - the CLI args from the first `--` on, from `to_raw_rest_args`
 * @param fs_paths - its project is the root a section's task path is relative to,
 *   and it stats a path given without `gro task` for the error's hint
 * @returns the forwarded args of each Gro task command
 * @throws TaskError when a `gro` section names no task, a `gro task` section no path,
 *   a section names a path without `gro task` or a task with the removed `gro/` prefix,
 *   or a flag replaces a section's positional args
 */
export const to_forwarded_args_by_command = async (
	raw_rest_args: ReadonlyArray<string>,
	fs_paths: FsPaths
): Promise<Record<string, Args | undefined>> => {
	const root = fs_paths.project.path;
	const forwarded_args_by_command: Record<string, Args> = {};
	for (const argv of to_forwarded_sections(raw_rest_args)) {
		if (argv[0] !== GRO_COMMAND) continue;
		const args = argv_parse(argv.slice(1));
		const positionals = to_positionals(args, argv);
		const task_name = to_optional_string(positionals.shift());
		if (!task_name) {
			throw new TaskError(
				`Malformed args following a \`--\`. Expected gro taskname: \`${argv.join(' ')}\``
			);
		}
		let command = GRO_COMMAND + ' ' + task_name;
		if (task_name === TASK_VERB) {
			const task_path = to_optional_string(positionals.shift());
			if (!task_path) {
				throw new TaskError(
					`Malformed args following a \`--\`. Expected a path after \`gro task\`: \`${argv.join(' ')}\``
				);
			}
			command += ' ' + to_task_path(task_path, root);
		} else if (is_removed_builtin_prefix(task_name)) {
			throw new TaskError(to_removed_builtin_prefix_message(task_name));
		} else if (is_task_path_input(task_name)) {
			// a forwarded section can run a task but not list one
			throw new TaskError(await to_task_path_without_verb_message(task_name, fs_paths, false));
		}
		if (!positionals.length) delete (args as Args)._;
		forwarded_args_by_command[command] = args;
	}
	return forwarded_args_by_command;
};
