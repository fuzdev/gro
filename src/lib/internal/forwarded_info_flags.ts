import { TaskError } from '../task_error.ts';
import { shell_quote_args } from './shell_quote.ts';

/*

A builtin that forwards a section to its tool refuses the tool's help and version flags there,
which make the tool print in place of running and exit 0, so the step would pass without running.
It's a guardrail against slips, not a complete check: only the exact forms are refused,
so a deliberate spelling (`--help=x`, a bundle like `-hv`, tsc's `-?`) still reaches the tool.
It lives under `internal/` because it's no API: each builtin calls it where it reads its section.

A builtin that reads no section, and has a flag making it only check, refuses the section the CLI
gives it after a bare `--`, which it would otherwise drop: `gro format -- src/a.ts` would format
the whole project. The CLI refuses a flag-first section for every builtin before it runs
(`to_unread_flag_sections`), so `gro format -- --check` never reaches this check,
which covers a first section starting with a word, like a path or a tool's name.

*/

/**
 * Refuses `--help` and `-h` in `forwarded_argv`, and with `version`, `--version` and `-v`,
 * each as a whole arg.
 * @param tool - the tool the args are forwarded to, named in the message
 * @param forwarded_argv - the args forwarded to it, from its section
 * @param version - whether the tool reads a version flag in place of running;
 *   Vitest and Vite ignore one after the command Gro gives them, so they pass `false`
 * @throws `TaskError` naming the flag, the tool, and running the tool directly
 */
export const assert_no_forwarded_info_flag = (
	tool: string,
	forwarded_argv: ReadonlyArray<string>,
	version: boolean
): void => {
	for (const flag of forwarded_argv) {
		const kind =
			flag === '--help' || flag === '-h'
				? 'help'
				: version && (flag === '--version' || flag === '-v')
					? 'version'
					: null;
		if (kind === null) continue;
		throw new TaskError(
			`\`${flag}\` forwarded to ${tool} asks it for its ${kind}, not a run, ` +
				`so the step could pass without one - run \`${tool} ${flag}\` directly`
		);
	}
};

/**
 * Refuses a nonempty `implicit_rest_args` for a builtin that reads no section after `--` but a `gro` one naming it,
 * so its own args written there are refused rather than dropped.
 * A `gro` section never reaches it: the one naming this task merges into its args, and any other is dropped.
 * @param task_name - the builtin's name, named in the message
 * @param implicit_rest_args - the task context's, the CLI's first section,
 *   empty for a task another task invokes
 * @throws `TaskError` naming the section and where the task's own args go
 */
export const assert_no_implicit_rest_args = (
	task_name: string,
	implicit_rest_args: ReadonlyArray<string>
): void => {
	if (!implicit_rest_args.length) return;
	throw new TaskError(
		`\`gro ${task_name}\` ${to_own_section_reads(task_name)}, so it refuses ` +
			`\`-- ${shell_quote_args(implicit_rest_args)}\` rather than drop it: its own args go before the \`--\``
	);
};

/**
 * What a builtin that refuses any first section in its run (`assert_no_implicit_rest_args`) reads
 * after `--`, the one reason its refusal and the CLI's of a flag-first section both give:
 * no section but a `gro` one naming it, which merges into its args.
 * @param task_name - the builtin's name
 */
export const to_own_section_reads = (task_name: string): string =>
	`reads no section after \`--\` but a \`-- gro ${task_name} \u2026\` one`;
