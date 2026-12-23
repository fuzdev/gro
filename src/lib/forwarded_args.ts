/**
 * Reads the args forwarded after a `--`, from the CLI args from the first `--` on
 * (`raw_rest_args`, see `to_raw_rest_args` in `task_args.ts`): sections that start with a tool's name
 * hold verbatim args for that tool, and sections that start with `gro` hold parsed args for a Gro task.
 * A tool's args are scanned, never reparsed or reserialized.
 *
 * @module
 */

import { args_extract_aliases, argv_parse, type Args } from '@fuzdev/fuz_util/args.ts';
import type { AnySchema } from '@fuzdev/fuz_schema/schema.ts';

import { is_task_path_input, TASK_VERB, to_task_path } from './task.ts';
import { TaskError } from './task_error.ts';
import type { FsPaths } from './fs_paths.ts';
import { to_optional_string, to_positionals } from './internal/task_positionals.ts';
import { shell_quote_args } from './internal/shell_quote.ts';
import { to_task_path_without_verb_message } from './internal/task_hints.ts';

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
 * Gets the verbatim args of the first section after a `--`, which the CLI gives the task it invokes
 * as its `implicit_rest_args`, for a tool the section doesn't name, like `gro test -- --watch` for Vitest.
 * Empty when the first section starts with `gro`, as it's a Gro task's.
 * A section naming the task's own tool is returned too, and `to_forwarded_argv` also reads it,
 * so a task that reads both has to drop it from its `implicit_rest_args`.
 * @param raw_rest_args - the CLI args from the first `--` on
 */
export const to_implicit_rest_args = (raw_rest_args: ReadonlyArray<string>): Array<string> => {
	if (!raw_rest_args.length) return [];
	// only the section right after the first `--`, empty when another `--` follows at once
	const end = raw_rest_args.indexOf('--', 1);
	const section = raw_rest_args.slice(1, end === -1 ? undefined : end);
	return section[0] === GRO_COMMAND ? [] : section;
};

/**
 * Gets the sections of `raw_rest_args` that start with a flag and that the task doesn't read, in order.
 * A tool's section starts with the tool's name and a Gro task's with `gro`,
 * so a flag-first section is read only as a task's first section, like `gro test -- --watch`.
 * Sections count by position, empty ones included, so in `-- -- --dry` the flag-first one is the second.
 * The CLI refuses these for a builtin rather than drop them,
 * since `gro publish -- --dry` would otherwise publish.
 * @param raw_rest_args - the CLI args from the first `--` on, from `to_raw_rest_args`
 * @param reads_first_section - whether the task reads its first section, its `implicit_rest_args`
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
 * `--name`, `--name=<value>`, `--no-name`, or `--no-name=<value>`,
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
 * @returns the value, `''` for `--name=`, and the next arg even when it's a flag, or `null` when the
 * flag is absent or is the last arg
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
 * Merges `forwarded` args over `args` into a new object, adding the forwarded keys last,
 * where a spread keeps an overridden key at its original position.
 * `args_parse` resolves a `no-x` pair given both ways to the later key,
 * so a forwarded `--color` overrides a direct `-C` (an alias of `no-color`).
 * @param args - the direct args, if any
 * @param forwarded - the args forwarded to this command, which win over `args`
 * @param schema - the task's `Args`, whose aliases match keys, so a forwarded `-n` replaces a direct
 * `--name`. Without it keys match only by spelling, and `args_parse` prefers the direct `--name`
 */
export const merge_forwarded_args = (
	args: Args | undefined,
	forwarded: Args,
	schema?: AnySchema
): Args => {
	const aliases = schema && args_extract_aliases(schema).aliases;
	const to_canonical = (key: string): string => aliases?.get(key) ?? key;
	const forwarded_keys = new Set(Object.keys(forwarded).map(to_canonical));
	// `fromEntries` and spread define own keys, so an own `__proto__` arg stays an own key
	const unforwarded = args
		? Object.fromEntries(
				Object.entries(args).filter(([key]) => !forwarded_keys.has(to_canonical(key)))
			)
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
 *   a section names a path without `gro task`, or a flag replaces a section's positional args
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
				`Malformed args following a \`--\`. Expected gro taskname: \`${shell_quote_args(argv)}\``
			);
		}
		let command = GRO_COMMAND + ' ' + task_name;
		if (task_name === TASK_VERB) {
			const task_path = to_optional_string(positionals.shift());
			if (!task_path) {
				throw new TaskError(
					`Malformed args following a \`--\`. Expected a path after \`gro task\`: \`${shell_quote_args(argv)}\``
				);
			}
			command += ' ' + to_task_path(task_path, root);
		} else if (is_task_path_input(task_name)) {
			// a forwarded section can run a task but not list one
			throw new TaskError(await to_task_path_without_verb_message(task_name, fs_paths, false));
		}
		if (!positionals.length) delete (args as Args)._;
		forwarded_args_by_command[command] = args;
	}
	return forwarded_args_by_command;
};
