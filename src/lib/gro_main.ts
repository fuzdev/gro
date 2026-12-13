/**
 * The Gro CLI's body, which a root of the CLI calls with what it opened:
 * the Node gro's entry, `invoke.ts`, and `binary_main`, the body of gro's CLI root,
 * made for the entry gro generates for a command.
 *
 * It splits off the grant flags, warning that they confine nothing, which is Node's case alone,
 * since on gro the pre-pass splits them off before any JS runs and the root hands them over,
 * then parses the CLI args, loads the project's config, and invokes what the args name,
 * the CLI's primary concept, a task; to learn more about them, see `src/docs/task.md`.
 * It imports no host module itself and reads nothing of the process itself:
 * the root opens the handles, reads the log level, and picks the project loader and the platform,
 * and before anything logs `gro_main` configures fuz_util's `Logger` and `st` once from them,
 * colored when both output streams' `colors` are, at the root's level,
 * for every logger the run makes, a task's own included.
 * The root reports what `gro_main` throws with `log_cli_error`,
 * taking the exit code from `to_exit_code`:
 * `invoke.ts` exits with it, and `binary_main` sets it, so the run ends on its own.
 *
 * @module
 */

import {
	Logger,
	configure_log_colors,
	configure_log_level,
	type LogLevel
} from '@fuzdev/fuz_util/log.ts';
import { configure_print_colors, st, style_text_ansi } from '@fuzdev/fuz_util/print.ts';

import { invoke_cli, type CommandPlan, type GroHandles, type GroPlatform } from './invoke_task.ts';
import { to_grant_flags, to_raw_rest_args, to_task_args, type CliTaskArgs } from './task_args.ts';
import { ReportedError, TaskError, is_reported_error, is_task_error } from './task_error.ts';
import { load_gro_config } from './gro_config.ts';
import { create_builtin_host } from './builtin_host.ts';
import { GRO_CLI_GRANTS } from './gro_builtin_tasks.ts';
import { print_error_with_causes } from './internal/error_report.ts';
import { escape_controls } from './escape_controls.ts';

/**
 * What a root of the CLI hands `gro_main`, everything it reaches: the run's handles,
 * its stderr taking the warning for grant flags that confine nothing, and the values it read.
 * It mixes data, `args`, with capabilities on purpose: both are what one root opened for one
 * run, the args being that run's input rather than a handle, and a root builds the whole
 * set together, so splitting them would add a parameter and separate nothing.
 */
export interface GroMainDeps extends GroHandles {
	/**
	 * The CLI args after the CLI's own path, as the `args` host module has them.
	 */
	readonly args: ReadonlyArray<string>;
	/**
	 * The grant flags the root's runtime split off `args` and enforces natively, as written,
	 * in order, which `gro_main` only names, putting them back right after the command word
	 * in a refusal's hint; `null` on a runtime that enforces none, the Node gro,
	 * whose `args` still hold them, so `gro_main` splits them off and warns they confine nothing.
	 */
	readonly grant_flags: ReadonlyArray<string> | null;
	/**
	 * Creates the module graph, loads the Svelte config, and names the running Gro.
	 */
	readonly platform: GroPlatform;
	/**
	 * What the run decided for its command: Vitest's module cache, whether the policy file
	 * was diffed, and the listed task the command runs.
	 */
	readonly plan: CommandPlan;
	/**
	 * `PUBLIC_LOG_LEVEL` as the root read it, the level of every logger the run makes,
	 * `undefined` when it's unset, leaving fuz_util's default.
	 */
	readonly log_level: string | undefined;
}

/**
 * Runs the Gro CLI on `deps.args`.
 * @throws `ReportedError` - for a failure already reported, like a usage error or a failed task
 * @throws for a failure not yet reported, like one loading the config, which the root reports
 * with `log_cli_error`
 */
export const gro_main = async (deps: GroMainDeps): Promise<void> => {
	const { fs_paths, import_module, env, spawn, stdout, stderr, platform, plan } = deps;

	// once, before anything logs, one decision for both streams, since a styled string can't know
	// which stream it's written to
	const colors = stdout.colors && stderr.colors;
	configure_log_colors(colors);
	configure_print_colors(colors ? style_text_ansi : null);
	configure_log_level(to_cli_log_level(deps.log_level));

	const host = create_builtin_host(deps, GRO_CLI_GRANTS);

	let args: ReadonlyArray<string>;
	let grant_flags: ReadonlyArray<string>;
	if (deps.grant_flags === null) {
		// the root enforces no grant flags, so any here reach a run that confines nothing
		try {
			({ cli_args: args, grant_flags } = to_grant_flags(deps.args));
		} catch (error) {
			if (!is_task_error(error)) throw error;
			new Logger('gro').error(st('red', error.message)); // a usage error, no stack trace
			throw new ReportedError();
		}
		if (grant_flags.length) {
			// straight to stderr, as the only notice that nothing is confined, which no log level hides
			await stderr.write(to_grant_flags_unenforced_message(grant_flags) + '\n');
		}
	} else {
		// split off and enforced before any JS ran, so they're only named here, never applied
		args = deps.args;
		grant_flags = deps.grant_flags;
	}

	let task_args: CliTaskArgs;
	try {
		task_args = to_task_args(args, grant_flags);
	} catch (error) {
		if (!is_task_error(error)) throw error;
		new Logger('gro').error(st('red', error.message)); // a usage error, no stack trace
		throw new ReportedError();
	}
	await invoke_cli(
		{
			fs_paths,
			import_module,
			env,
			spawn,
			stdout,
			stderr,
			raw_rest_args: to_raw_rest_args(args),
			platform,
			plan
		},
		task_args,
		// the project's config is its code, loaded through the CLI's host as its row grants
		await load_gro_config(fs_paths, host.import_module)
	);
};

const LOG_LEVELS: ReadonlyArray<LogLevel> = ['off', 'error', 'warn', 'info', 'debug'];

/**
 * `PUBLIC_LOG_LEVEL`'s value as a `LogLevel`, unset or empty leaving fuz_util's default.
 * @throws `TaskError` for any other value, before the config or any task loads
 */
const to_cli_log_level = (value: string | undefined): LogLevel | undefined => {
	if (!value) return undefined;
	if ((LOG_LEVELS as ReadonlyArray<string>).includes(value)) return value as LogLevel;
	throw new TaskError(
		`\`PUBLIC_LOG_LEVEL\` is '${escape_controls(value)}', not one of ${LOG_LEVELS.join(', ')}`
	);
};

/**
 * The warning, once per run, for grant flags given to a Gro that doesn't enforce them,
 * written to the run's stderr, not through a logger, so no log level hides it.
 * @param grant_flags - the flags, as written
 */
export const to_grant_flags_unenforced_message = (grant_flags: ReadonlyArray<string>): string =>
	`grant flags have no effect on the Node gro, which confines nothing: ` +
	grant_flags.map((flag) => `\`${escape_controls(flag)}\``).join(', ');

/**
 * Logs an error `gro_main` threw, or another the root caught, the way the CLI reports it:
 * a `TaskError`'s message with no stack under `gro`, as the CLI's usage errors print,
 * like a config refusal, nothing for a `ReportedError`, already reported,
 * and anything else with its stack and causes.
 * @param error - what was thrown, any value
 * @param label - the logger's label for an error other than a `TaskError`, like its origin
 */
export const log_cli_error = (error: unknown, label: string): void => {
	if (is_task_error(error)) {
		// a known failure, so its message with no stack
		new Logger('gro').error(st('red', error.message));
	} else if (!is_reported_error(error)) {
		// `print_error` reads properties, so a thrown `undefined` or `null` would throw here
		new Logger(label).error(
			error == null ? `Unknown error: ${error}` : print_error_with_causes(error as Error)
		);
	}
};

/**
 * The code the CLI exits with for an uncaught error:
 * a `TaskError`'s `exit_code`, like `gro run`'s script's own, when it's an integer from 1 to 255
 * (a process exit code is a byte, so `256` would exit `0`)
 * and it's the uncaught error itself, as when thrown from `gro.config.ts` before any task runs,
 * or failed the task the CLI invoked (the `cause` of `invoke_task`'s `ReportedError`),
 * and `1` otherwise, including for a nested task's failure.
 */
export const to_exit_code = (error: unknown): number => {
	const value = error as
		{ exit_code?: unknown; cause?: { exit_code?: unknown } } | null | undefined;
	const exit_code = value?.exit_code ?? value?.cause?.exit_code;
	return typeof exit_code === 'number' &&
		Number.isInteger(exit_code) &&
		exit_code > 0 &&
		exit_code < 256
		? exit_code
		: 1;
};
