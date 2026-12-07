import { args_parse, type Args } from '@fuzdev/fuz_util/args.ts';
import type { Logger } from '@fuzdev/fuz_util/log.ts';
import type { Timings } from '@fuzdev/fuz_util/timings.ts';
import { st } from '@fuzdev/fuz_util/print.ts';
import { format_issue, type SchemaIssue } from '@fuzdev/fuz_schema/schema.ts';

import type { ModuleGraph } from './module_graph.ts';
import type { GroConfig } from './gro_config.ts';
import type { FsPaths } from './fs_paths.ts';
import type { ImportModule } from './modules.ts';
import type { invoke_task as base_invoke_task, GroPlatform, ListedTask } from './invoke_task.ts';
import {
	is_builtin_task_name,
	type InvokeTaskContextOptions,
	type TaskContext,
	type TaskModuleMeta
} from './task.ts';
import { is_reported_error, is_task_error, TaskError } from './task_error.ts';
import {
	create_builtin_host,
	type BuiltinHostRoot,
	type BuiltinInvokeGrant,
	type BuiltinTaskContext,
	type BuiltinTaskGrants
} from './builtin_host.ts';
import { log_task_help } from './task_logging.ts';
import { is_fs_error } from './fs_error.ts';
import { is_net_error } from './net_error.ts';
import { is_spawn_error } from './spawn_error.ts';
import { is_env_error } from './env_error.ts';
import { is_stdio_error } from './stdio_error.ts';
import { GRO_BUILTIN_TASK_SUMMARIES } from './gro_builtin_tasks.ts';

// copied when this module loads, so a later patch of `Object.hasOwn` doesn't change the refusal
// of a builtin by path, while the invokes check reads the frozen grants table;
// a guardrail against accidental pollution, not against a module built to defeat it
const { freeze, hasOwn, keys } = Object;

/**
 * A task's run: its return value as `output`, or why it failed, with the error.
 */
export type RunTaskResult =
	| {
			ok: true;
			output: unknown;
	  }
	| {
			ok: false;
			reason: string;
			error: Error;
	  };

/**
 * What `run_task` builds the task's context from:
 * `config`, `graph`, `log`, `timings`, and a frozen copy of `raw_rest_args`
 * become its fields of the same name, and the platform's `gro` its `gro`,
 * and `fs_paths`, `import_module`, `host_root`, and `platform` pass to the tasks it invokes,
 * never onto its context, but for a builtin's `host`, cut from them by its `grants`,
 * and its `vitest_module_cache` and `diffs_policy`, the platform's.
 */
export interface RunTaskOptions {
	/**
	 * The `invoke_task` the task's own `invoke_task` calls,
	 * passing it this task's `config`, `fs_paths`, `raw_rest_args`, `import_module`, `graph`,
	 * `timings`, and `log`.
	 */
	invoke_task: typeof base_invoke_task;
	config: GroConfig;
	/**
	 * The invoking root's boundary, passed to the tasks this task invokes.
	 */
	fs_paths: FsPaths;
	/**
	 * The CLI args from the first `--` on, the context's own frozen copy,
	 * passed to the tasks this task invokes.
	 */
	raw_rest_args: ReadonlyArray<string>;
	/**
	 * Loads the modules of the tasks this task invokes,
	 * and the project's modules a builtin granted `project_modules` loads.
	 */
	import_module: ImportModule;
	/**
	 * The root's handles, passed to the tasks this task invokes.
	 */
	host_root: BuiltinHostRoot;
	/**
	 * The root's platform, passed to the tasks this task invokes.
	 */
	platform: GroPlatform;
	/**
	 * The section the task reads as its own forwarded args without naming a tool,
	 * its context's own frozen copy, never passed to the tasks it invokes
	 * unless its `invoke_task` is given one.
	 */
	implicit_rest_args: ReadonlyArray<string>;
	/**
	 * The task's grants when it's a builtin that declares them, cutting `host_root` into its `host`,
	 * and `null` for a project task, whose context has no `host`.
	 */
	grants: BuiltinTaskGrants | null;
	graph: ModuleGraph;
	log: Logger;
	timings: Timings;
}

/**
 * Validates `unparsed_args` against the task's `Args` and runs the task,
 * or logs its help for `--help`.
 * A failure, invalid args or a thrown error, is returned, not thrown,
 * so the invoking `invoke_task` reports it once.
 * @param task_meta - the loaded task module
 * @param unparsed_args - the args before validation, forwarded args already merged
 * @param options - what the task's context is built from
 */
export const run_task = async (
	task_meta: TaskModuleMeta,
	unparsed_args: Args,
	options: RunTaskOptions
): Promise<RunTaskResult> => {
	const {
		invoke_task,
		config,
		fs_paths,
		raw_rest_args,
		import_module,
		host_root,
		platform,
		implicit_rest_args,
		grants,
		graph,
		log,
		timings
	} = options;
	const { task } = task_meta.mod;
	const { listed_task } = platform;

	if (unparsed_args.help) {
		log_task_help(log, task_meta);
		return { ok: true, output: null };
	}

	// a builtin's task run by path, or re-exported from a project module, has grants but no name,
	// and a path is a file, while a builtin's grants are known before it starts only by its name
	if (!grants && hasOwn(task, 'grants')) {
		const error = new TaskError(to_builtin_by_path_message(task_meta.name, task.summary));
		return { ok: false, reason: error.message, error };
	}

	// Parse and validate args.
	let args = unparsed_args;
	if (task.Args) {
		const parsed = args_parse(unparsed_args, task.Args);
		if (!parsed.ok) {
			const error = new TaskError(
				`Failed task args validation for task '${task_meta.name}':\n${parsed.issues
					.map((issue) => format_issue(issue) + to_flag_value_hint(issue, unparsed_args))
					.join('\n')}`
			);
			return { ok: false, reason: error.message, error };
		}
		args = parsed.value;
	}

	// the registry typing is for callers, the runtime takes any name and args
	const invoke_any_task = async (
		invoked_task_name: string,
		invoked_args?: Args,
		invoked_options?: InvokeTaskContextOptions
	): Promise<void> => {
		await invoke_task(invoked_task_name, invoked_args, {
			config: invoked_options?.config ?? config,
			fs_paths,
			raw_rest_args,
			import_module,
			host_root,
			platform,
			// none unless the invoking task passes one on purpose
			...(invoked_options?.implicit_rest_args && {
				implicit_rest_args: invoked_options.implicit_rest_args
			}),
			graph,
			timings,
			parent_log: log
		});
	};
	const ctx: TaskContext<Args> = {
		task_args: args,
		config,
		get svelte_config() {
			return platform.load_svelte_config();
		},
		graph,
		log,
		timings,
		gro: platform.gro,
		invoke_task: grants
			? async (invoked_task_name, invoked_args, invoked_options) => {
					const invoke = to_invoke_grant(grants, invoked_task_name);
					if (!invoke) {
						throw new TaskError(
							`Task ${st('cyan', task_meta.name)} invokes \`${invoked_task_name}\`, which its grants don't name.`
						);
					}
					// the closure holds the invoked builtin only when the arg is on, as parsed with its default
					// and its `no-` dual: where the run is held
					// to its closure, an invoke without it fails on a grant the closure lacks, and this names
					// the cause first, a guardrail against Gro's own drift, not a bound on project code;
					// the arg is read as an own property, so one added to `Object.prototype` sets nothing
					const { when } = invoke;
					if (
						when !== undefined &&
						!(hasOwn(args, when) && (args as Record<string, unknown>)[when] === true)
					) {
						throw new TaskError(
							`Task ${st('cyan', task_meta.name)} invokes \`${invoked_task_name}\` with its \`${when}\` arg off, ` +
								`and its grants invoke \`${invoked_task_name}\` only when it's on.`
						);
					}
					await invoke_any_task(invoked_task_name, invoked_args, invoked_options);
				}
			: listed_task
				? async (invoked_task_name, invoked_args, invoked_options) => {
						// a guardrail against careless code: an `invoke_task` with options of its own
						// passes it, and only the run's native checks bound what the invoke reaches
						if (
							is_builtin_task_name(invoked_task_name) &&
							!listed_task.invokes.includes(invoked_task_name)
						) {
							listed_task.refuse();
							throw new TaskError(
								to_unlisted_invoke_message(task_meta.name, invoked_task_name, listed_task)
							);
						}
						await invoke_any_task(invoked_task_name, invoked_args, invoked_options);
					}
				: invoke_any_task,
		implicit_rest_args: freeze([...implicit_rest_args]),
		raw_rest_args: freeze([...raw_rest_args])
	};
	if (grants) {
		const builtin_ctx = ctx as BuiltinTaskContext<Args>;
		builtin_ctx.host = create_builtin_host(host_root, grants, { fs_paths, import_module });
		builtin_ctx.vitest_module_cache = platform.vitest_module_cache;
		builtin_ctx.diffs_policy = platform.diffs_policy;
	}

	// Run the task.
	let output: unknown; // TODO generic
	try {
		output = await task.run(ctx);
	} catch (error) {
		return {
			ok: false,
			reason: is_task_error(error)
				? error.message
				: // already reported, like a failed nested `invoke_task`,
					// or a host module's, the task's own failure like a missing file, its stack logged
					is_reported_error(error) || is_host_module_error(error)
					? `Task ${st('cyan', task_meta.name)} failed.`
					: `Unexpected error running task ${st(
							'cyan',
							task_meta.name
						)}. If this is unexpected try running \`npm install\` and \`gro clean\`.`,
			error
		};
	}
	return { ok: true, output };
};

/**
 * The hint for a boolean arg the args parser gave a string, as it does the arg after a flag,
 * so `--check src` reads `src` as `check`'s value: say to move the flag after the other args.
 * None for `'true'` or `'false'`, as `--check=true` writes one, which no move fixes.
 * @param issue - an issue of the task's `Args`
 * @param unparsed_args - the args the issue's path reads its value from
 */
const to_flag_value_hint = (issue: SchemaIssue, unparsed_args: Args): string => {
	if (issue.kind !== 'boolean' || issue.received !== 'string' || issue.path.length !== 1) return '';
	const name = String(issue.path[0]);
	const value = hasOwn(unparsed_args, name) ? unparsed_args[name] : undefined;
	if (typeof value !== 'string' || value === 'true' || value === 'false') return '';
	const flag = (name.length === 1 ? '-' : '--') + name;
	return `; a flag takes the arg after it as its value, so put ${flag} after the task's other args`;
};

// an error from a host module, from any copy of Gro, which a broken install doesn't explain
const is_host_module_error = (error: unknown): boolean =>
	is_fs_error(error) ||
	is_spawn_error(error) ||
	is_net_error(error) ||
	is_env_error(error) ||
	is_stdio_error(error);

/**
 * How `grants` invokes `task_name`, `undefined` when its `invokes` doesn't name it,
 * read as an own property, so a name added to `Object.prototype` grants no invoke.
 */
const to_invoke_grant = (
	grants: BuiltinTaskGrants,
	task_name: string
): BuiltinInvokeGrant | undefined => {
	const { invokes } = grants;
	if (!invokes || !hasOwn(invokes, task_name)) return undefined;
	return invokes[task_name as keyof typeof invokes];
};

/**
 * The refusal of the project task `name`'s invoke of the builtin `invoked`,
 * which the entry of `listed`, the task the command runs, doesn't list.
 */
const to_unlisted_invoke_message = (name: string, invoked: string, listed: ListedTask): string =>
	`Task ${st('cyan', name)} invokes \`${invoked}\`, which gro.policy.json's ` +
	`tasks[${JSON.stringify(listed.entry)}].invokes doesn't list: list it there` +
	(listed.node_command === null
		? '.'
		: `, or run \`${listed.node_command}\` on the Node gro, unconfined.`);

/**
 * The refusal of a task with `grants` that wasn't invoked as a builtin by name,
 * naming the builtin whose summary it has, when one does.
 */
const to_builtin_by_path_message = (name: string, summary: string | undefined): string => {
	const builtin = keys(GRO_BUILTIN_TASK_SUMMARIES).find(
		(builtin_name) =>
			GRO_BUILTIN_TASK_SUMMARIES[builtin_name as keyof typeof GRO_BUILTIN_TASK_SUMMARIES] ===
			summary
	);
	return (
		`Task ${st('cyan', name)} declares \`grants\`, so it runs only as a builtin, by name` +
		(builtin === undefined ? '.' : `: \`gro ${builtin}\`, or \`invoke_task('${builtin}')\`.`)
	);
};
