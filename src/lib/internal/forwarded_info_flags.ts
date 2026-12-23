/**
 * The forwarded flags and sections a builtin refuses in its own run.
 *
 * One that forwards a section to its tool refuses the tool's help and version flags there,
 * which make the tool print in place of running and exit 0, so the step would pass without running.
 * It's a guardrail against slips, not a complete check: only the exact forms are refused,
 * so a deliberate spelling (`--help=x`, a bundle like `-hv`, tsc's `-?`) still reaches the tool.
 *
 * `gro format` and `gro gen` read no tool's section, so each refuses the CLI's first one rather than
 * drop it: `gro format -- src/a.ts` would format the whole project. That check covers a section
 * starting with a word, as the CLI refuses a flag-first one for them before they run
 * (`to_unread_flag_sections`).
 *
 * @module
 */

import { TaskError } from '../task_error.ts';
import { shell_quote_args } from './shell_quote.ts';

/**
 * Refuses `--help` and `-h` in `forwarded_argv`, and with `version`, `--version` and `-v`,
 * each as a whole arg.
 * @param tool - the tool the args are forwarded to, named in the message
 * @param forwarded_argv - the args forwarded to it, from its section
 * @param version - whether the tool reads a version flag in place of running;
 *   Vitest and Vite ignore one after the command Gro gives them, so they pass `false`
 * @throws TaskError naming the flag, the tool, and running the tool directly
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
 * The CLI gives a task no `gro` section there (`to_implicit_rest_args`).
 * @param task_name - the builtin's name, named in the message
 * @param implicit_rest_args - the task context's
 * @throws TaskError naming the section and where the task's own args go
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
 * What a builtin that refuses any first section (`assert_no_implicit_rest_args`) reads after `--`,
 * the reason that refusal and the CLI's of a flag-first section both give.
 */
export const to_own_section_reads = (task_name: string): string =>
	`reads no section after \`--\` but a \`-- gro ${task_name} \u2026\` one`;
