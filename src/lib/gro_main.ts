/**
 * The Gro CLI's body, which a root of the CLI calls with what it opened:
 * the Node gro's entry, `invoke.ts`, and `binary_main`, the body of gro's CLI root.
 *
 * `gro_main` parses the CLI args, loads the project's config, and invokes the task the args name
 * (`src/docs/task.md`). It imports no host module and reads nothing of the process itself:
 * the root opens the handles, reads the log level, and picks the project loader and the platform.
 * The root reports what `gro_main` throws with `log_cli_error`,
 * and takes the exit code from `to_exit_code`.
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
import { to_grant_flag_names } from './internal/grant_flag_echo.ts';
import { escape_controls } from './escape_controls.ts';

/**
 * What a root of the CLI hands `gro_main`, everything it reaches:
 * the run's handles and the values the root read.
 */
export interface GroMainDeps extends GroHandles {
	/**
	 * The CLI args after the CLI's own path, as the `args` host module has them.
	 */
	readonly args: ReadonlyArray<string>;
	/**
	 * The grant flags the root's runtime split off `args` and enforces natively, as written,
	 * in order. `gro_main` only names them, in a refusal's hint.
	 * `null` on the Node gro, which enforces none: its `args` still hold them,
	 * so `gro_main` splits them off and warns on `stderr` that they confine nothing.
	 */
	readonly grant_flags: ReadonlyArray<string> | null;
	readonly platform: GroPlatform;
	readonly plan: CommandPlan;
	/**
	 * `PUBLIC_LOG_LEVEL` as the root read it, the level of every logger the run makes,
	 * `undefined` when it's unset, leaving fuz_util's default.
	 */
	readonly log_level: string | undefined;
}

/**
 * Runs the Gro CLI on `deps.args`.
 *
 * It first configures fuz_util's `Logger` and `st` for every logger the run makes, a task's own
 * included: at `deps.log_level`, and colored when both output streams' `colors` are.
 * @throws ReportedError for a failure already reported, like a usage error or a failed task
 * @throws Error for a failure not yet reported, like one loading the config,
 * for the root to report with `log_cli_error`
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
 * `PUBLIC_LOG_LEVEL`'s value as a `LogLevel`, `undefined` for unset or empty,
 * which leaves fuz_util's default.
 * @throws TaskError for a value that isn't a level
 */
const to_cli_log_level = (value: string | undefined): LogLevel | undefined => {
	if (!value) return undefined;
	if ((LOG_LEVELS as ReadonlyArray<string>).includes(value)) return value as LogLevel;
	throw new TaskError(
		`\`PUBLIC_LOG_LEVEL\` is '${escape_controls(value)}', not one of ${LOG_LEVELS.join(', ')}`
	);
};

/**
 * The warning for grant flags given to a Gro that doesn't enforce them, each named once,
 * without its value.
 * Write it straight to stderr, not through a logger, so no log level hides it.
 */
export const to_grant_flags_unenforced_message = (grant_flags: ReadonlyArray<string>): string =>
	`grant flags have no effect on the Node gro, which confines nothing: ` +
	to_grant_flag_names(grant_flags)
		.map((name) => `\`${name}\``)
		.join(', ');

/**
 * Logs an error `gro_main` threw, or another the root caught, the way the CLI reports it:
 * a `TaskError`'s message with no stack under `gro`, as the CLI's usage errors print,
 * nothing for a `ReportedError`, and anything else with its stack and causes.
 * @param label - the logger's label for an error other than a `TaskError`, like its origin
 */
export const log_cli_error = (error: unknown, label: string): void => {
	if (is_task_error(error)) {
		new Logger('gro').error(st('red', error.message));
	} else if (!is_reported_error(error)) {
		new Logger(label).error(print_error_with_causes(error));
	}
};

/**
 * The code the CLI exits with for an uncaught error: its own `exit_code`, or without one, for a
 * `ReportedError`, its `cause`'s, as when `gro test` fails with Vitest's code.
 * `1` when that isn't an integer from 1 to 255 (a process exit code is a byte, so `256` would
 * exit `0`), for a nested task's failure, and for any other error's `cause`.
 */
export const to_exit_code = (error: unknown): number => {
	const read = (value: unknown): unknown =>
		(value as { exit_code?: unknown } | null | undefined)?.exit_code;
	const exit_code = read(error) ?? (is_reported_error(error) ? read(error.cause) : undefined);
	return typeof exit_code === 'number' &&
		Number.isInteger(exit_code) &&
		exit_code > 0 &&
		exit_code < 256
		? exit_code
		: 1;
};
