import type { Args } from '@fuzdev/fuz_util/args.ts';
import { Logger } from '@fuzdev/fuz_util/log.ts';
import { posix_join, posix_resolve, type PathId } from '@fuzdev/fuz_util/path.ts';
import { print_ms, print_timings, st } from '@fuzdev/fuz_util/print.ts';
import { create_stopwatch, Timings } from '@fuzdev/fuz_util/timings.ts';

import { RUN_TASK_NAME, type CliTaskArgs } from './task_args.ts';
import {
	merge_forwarded_args,
	to_forwarded_args,
	to_implicit_rest_args,
	to_unread_flag_sections
} from './forwarded_args.ts';
import { run_task } from './run_task.ts';
import {
	is_builtin_task_name,
	is_task_path,
	is_task_path_input,
	load_builtin_task,
	load_task,
	to_task_command,
	to_task_path,
	TASK_FILE_SUFFIX_TS,
	TASK_VERB,
	type BuiltinTaskImports,
	type TaskModuleMeta
} from './task.ts';
import { is_reported_error, is_task_error, ReportedError } from './task_error.ts';
import {
	TASK_PATH_SUFFIX_RULE,
	find_task_file_for_input,
	is_removed_builtin_prefix,
	to_removed_builtin_prefix_message,
	to_run_task_file_hint,
	to_task_path_hint,
	to_task_path_without_verb_message
} from './internal/task_hints.ts';
import type { GroPackage } from './package_json.ts';
import { log_builtin_tasks, log_error_reasons, log_tasks } from './task_logging.ts';
import type { GroConfig } from './gro_config.ts';
import type { CreateModuleGraph, ModuleGraph } from './module_graph.ts';
import type { ParsedSvelteConfig } from './svelte_config.ts';
import { task_registry_find, type TaskRegistryEntry } from './task_registry.ts';
import {
	GRO_BUILTIN_TASK_GRANTS,
	GRO_BUILTIN_TASK_SUMMARIES,
	type GroBuiltinTasks
} from './gro_builtin_tasks.ts';
import { GRO_BUILTIN_TASK_IMPORTS } from './gro_builtin_task_imports.ts';
import { LIB_DIR, SOURCE_DIR } from './constants.ts';
import { print_path } from './paths.ts';
import type { FileInfo } from './fs.ts';
import { is_fs_error } from './fs_error.ts';
import type { FsPaths } from './fs_paths.ts';
import type { ImportModule } from './modules.ts';
import type { Env } from './env.ts';
import type { Spawn } from './spawn.ts';
import type { ProcessOutput } from './stdout.ts';
import { format_error_detail } from './error_detail.ts';
import { to_own_section_reads } from './internal/forwarded_info_flags.ts';
import { escape_controls } from './escape_controls.ts';
import { shell_quote, shell_quote_args } from './internal/shell_quote.ts';

/**
 * The handles one run of Gro opens at its composition root, which `create_builtin_host` cuts
 * by a builtin's grants into its `host`, and by `GRO_CLI_GRANTS` into the CLI's own.
 */
export interface GroHandles {
	/**
	 * The run's boundary, built from the fs host module with the working directory and `HOME`,
	 * which opens the task's path and the paths of the hints for a missing one.
	 */
	readonly fs_paths: FsPaths;
	/**
	 * Loads the project's modules: its config, its tasks, and its genfiles.
	 */
	readonly import_module: ImportModule;
	/**
	 * The env host module's `env`, narrowed by a builtin's grants.
	 */
	readonly env: Env;
	/**
	 * The spawn host module's `spawn`, which builds the programs a builtin's grants name.
	 */
	readonly spawn: Spawn;
	/**
	 * The stdout host module's `stdout`.
	 */
	readonly stdout: ProcessOutput;
	/**
	 * The stderr host module's `stderr`.
	 */
	readonly stderr: ProcessOutput;
}

/**
 * What one run hands every task it invokes, its handles and the values the run decided,
 * passed unchanged to nested tasks and never onto a task's context,
 * but for a builtin's `host`, cut from the handles by its grants,
 * a frozen copy of `raw_rest_args`, the platform's `gro`, and on a builtin's context the plan's
 * `vitest_module_cache` and `diffs_policy`.
 */
export interface InvokeTaskDeps extends GroHandles {
	/**
	 * The CLI args from the first `--` on, from `to_raw_rest_args`.
	 * The `gro` sections in them forward args to Gro tasks,
	 * and a task reads them, and an outside tool's section, from its context.
	 */
	readonly raw_rest_args: ReadonlyArray<string>;
	/**
	 * What differs between the Node gro and gro.
	 */
	readonly platform: GroPlatform;
	/**
	 * What the run decided for its command.
	 */
	readonly plan: CommandPlan;
}

/**
 * The parts of running tasks that differ between the Node gro and gro,
 * which the composition root hands every task's run in its `InvokeTaskDeps`.
 */
export interface GroPlatform {
	/**
	 * Creates the graph a top-level task's context holds, the Node gro's `create_node_module_graph`.
	 */
	readonly create_module_graph: CreateModuleGraph;
	/**
	 * Loads the project's Svelte config, memoized, called only when a task or genfile reads it,
	 * the Node gro's `load_default_svelte_config`, which reads it through Vite.
	 */
	readonly load_svelte_config: () => Promise<ParsedSvelteConfig>;
	/**
	 * The running Gro, every task's context's `gro`.
	 */
	readonly gro: GroPackage;
	/**
	 * The name the CLI runs as, which its builtins' listing tells a user to type:
	 * `gro` for the Node gro, and on gro the name it prints.
	 */
	readonly cli_name: string;
}

/**
 * The values gro decides natively for one command, which the composition root hands every
 * task's run in its `InvokeTaskDeps`, each constant on the Node gro, which decides none:
 * `run_task` gives a builtin's context `vitest_module_cache` and `diffs_policy`,
 * read only by `test` and `check`, and refuses a listed task's unlisted invokes by `listed_task`.
 */
export interface CommandPlan {
	/**
	 * Where `gro test` points Vitest's module cache, a directory no other tool's box writes
	 * but by an `--allow-run-write=` that covers it, and Gro's own code only under a write flag
	 * that does, which no Vitest reads by default, or `null` to turn the cache off:
	 * always on the Node gro, whose Vitest runs unconfined,
	 * and on gro where Vitest's box is wider than the grants table's
	 * or the run made no `node_modules/.vite/vitest`.
	 */
	readonly vitest_module_cache: string | null;
	/**
	 * The project task the policy file lists that the command runs on gro, whose entry names
	 * the builtins it and every project task it invokes by path may invoke, or `null`:
	 * always on the Node gro, which reads no policy file, and on gro for every other command.
	 */
	readonly listed_task: ListedTask | null;
	/**
	 * Whether the CLI diffs the project's policy file before `gro check` runs, unless
	 * `--no-policy_diff`, which `check` reads so it says when no diff ran: gro does, natively,
	 * and the Node gro never does.
	 */
	readonly diffs_policy: boolean;
}

/**
 * A project task `gro.policy.json` lists, which gro runs holding the grants of the builtins
 * its entry lists. Its run's `invoke_task` refuses any other builtin, a guardrail against
 * careless code, not a bound: a task can call `invoke_task` with deps of its own.
 */
export interface ListedTask {
	/**
	 * The task's path, relative to the project's root, its entry's key.
	 */
	readonly entry: string;
	/**
	 * The builtins the entry lists.
	 */
	readonly invokes: ReadonlyArray<string>;
	/**
	 * The command that runs the command line on the project's Node gro, unconfined,
	 * which a refusal names, spelled by gro, or `null` when the project has none.
	 */
	readonly node_command: string | null;
	/**
	 * Records a refusal of an invoke the entry doesn't list, so the run fails
	 * even when the task catches it.
	 */
	readonly refuse: () => void;
}

/**
 * What `invoke_task` runs one task with beside the run's `InvokeTaskDeps`,
 * each a value a nested invoke may differ in.
 */
export interface InvokeTaskOptions {
	/**
	 * The Gro configuration, the invoking task's unless its `invoke_task` is given one.
	 */
	config: GroConfig;
	/**
	 * The `graph` from the invoking task,
	 * created from `config.watch` and closed on finish when absent.
	 * A nested task gets its invoking task's even when invoked with its own `config`,
	 * so its `config.watch` is ignored.
	 */
	graph?: ModuleGraph;
	/**
	 * The invoking task's timings, shared by nested tasks;
	 * absent for the top-level task, which creates them and prints them on success.
	 * The CLI passes its own for `gro run`, which prints none, like `node`.
	 */
	timings?: Timings;
	/**
	 * The invoking task's logger, which labels this task's logger as its child.
	 */
	parent_log?: Logger;
	/**
	 * The section this task reads as its own forwarded args without naming a tool,
	 * like `gro test -- --watch`, its context's `implicit_rest_args`,
	 * never passed on to the tasks it invokes unless its `invoke_task` is given one.
	 * `invoke_cli` passes the CLI-invoked task its first section after `--`
	 * (`to_implicit_rest_args`); absent, it's empty.
	 */
	implicit_rest_args?: ReadonlyArray<string>;
}

/**
 * Invokes a task by builtin name or by path.
 *
 * A name always means one of Gro's builtins, so a project task never shadows one.
 * A path, an input containing a `/` or ending in `.task.ts` or `.task.js`,
 * always means a task file, relative to the cwd (the project root) or absolute,
 * and must end in a task suffix.
 * The task is displayed, and its forwarded args keyed, by its builtin name
 * or its path relative to the project root, like `gro check -- gro task src/x.task.ts --a`.
 * Nothing is searched for: a bare name that's not a builtin is an error.
 *
 * @param deps - the run's handles and values, passed to the task's run and to nested tasks
 * @param task_name - a builtin name or a task path
 * @param args - the CLI args to pass to the task
 * @param options - the config and what the invoking task shares
 */
export const invoke_task = async (
	deps: InvokeTaskDeps,
	task_name: string,
	args: Args | undefined,
	options: InvokeTaskOptions
): Promise<void> => {
	const { fs_paths, raw_rest_args, import_module, platform } = deps;
	const {
		config,
		graph: initial_graph,
		timings: initial_timings,
		parent_log,
		implicit_rest_args = []
	} = options;
	const project_root = fs_paths.project.path;
	// Create child logger if parent exists, otherwise root logger,
	// labeled by the name the task is displayed by when it's a normalized path
	const log_label = is_task_path(task_name)
		? to_task_path(task_name, project_root)
		: task_name || 'gro';
	const log = parent_log ? parent_log.child(log_label) : new Logger(log_label);
	log.info('invoking', st('cyan', log_label));

	const resolved = await resolve_task(fs_paths, task_name);
	if (!resolved.ok) {
		log_error_reasons(log, resolved.reasons);
		throw new ReportedError();
	}
	const loaded =
		resolved.id === null
			? await load_builtin_task(resolved.name as keyof BuiltinTaskImports, GRO_BUILTIN_TASK_IMPORTS)
			: await load_task(resolved.id, resolved.name, project_root, import_module);
	if (!loaded.ok) {
		log_error_reasons(log, [loaded.reason]);
		throw new ReportedError();
	}
	const task = loaded.value;

	let forwarded: Args;
	try {
		forwarded = await to_forwarded_args(to_task_command(task.name), raw_rest_args, fs_paths);
	} catch (error) {
		if (!is_task_error(error)) throw error;
		log_error_reasons(log, [error.message]);
		throw new ReportedError();
	}
	// a forwarded `--help` would print the task's help in place of its run, and the step would pass,
	// a guardrail against a slip like the one each builtin's tool section has
	if (forwarded.help) {
		// the command as typed, a path quoted for a shell, not the key `to_task_command` matches by
		const command = is_task_path_input(task.name)
			? `gro ${TASK_VERB} ${shell_quote(task.name)}`
			: to_task_command(task.name);
		log_error_reasons(log, [
			`\`--help\` forwarded to \`${command}\` asks it for its help, not a run, ` +
				`so the step could pass without one - run \`${command} --help\``
		]);
		throw new ReportedError();
	}

	// the graph loads lazily, so a task that never uses it never loads chokidar
	const owns_graph = !initial_graph;
	const graph =
		initial_graph ?? platform.create_module_graph({ watch: config.watch, log: log.child('graph') });

	const owns_timings = !initial_timings;
	const timings = initial_timings ?? new Timings();

	const total_timing = create_stopwatch();

	log.info(
		`\u2192 ${st('cyan', task.name)} ${
			(task.mod.task.summary && st('gray', task.mod.task.summary)) ?? ''
		}`
	);

	const timing_to_run_task = timings.start('run task ' + task.name);
	let result;
	try {
		result = await run_task(deps, task, merge_forwarded_args(args, forwarded), {
			invoke_task,
			config,
			implicit_rest_args,
			// a name that resolved is a builtin, a path never is
			grants: is_builtin_task_name(task.name) ? GRO_BUILTIN_TASK_GRANTS[task.name] : null,
			graph,
			log,
			timings
		});
	} finally {
		// close only what we created, failed or not, a no-op when it never loaded
		if (owns_graph) await graph.close();
	}
	timing_to_run_task();
	if (!result.ok) {
		log.info(`${st('red', '\u{1f7a9}')} ${st('cyan', task.name)}`);
		log_error_reasons(log, [result.reason]);
		// an unexpected error's stack is logged here, once, as nothing above reports it
		if (!is_task_error(result.error) && !is_reported_error(result.error)) log.error(result.error);
		// reported, so the invoking task says only that this one failed and the CLI exits quietly,
		// with the original as `cause` for a task that catches it
		throw new ReportedError(undefined, { cause: result.error });
	}
	log.info(`\u2713 ${st('cyan', task.name)}`);

	// only the top-level task prints the timings, which nested tasks share
	if (owns_timings) {
		print_timings(timings, log);
		log.info(`\u{1f552} ${print_ms(total_timing())}`);
	}
};

/**
 * A resolved task's module id and display name, or why it didn't resolve.
 * A builtin's `id` is `null`, as it loads by name from `GRO_BUILTIN_TASK_IMPORTS`.
 */
export type ResolveTaskResult =
	{ ok: true; id: PathId | null; name: string } | { ok: false; reasons: Array<string> };

/**
 * Resolves a builtin name or a task path to the task module's id and display name,
 * with no search: a name is a builtin or an error, a path is a task file or an error.
 * @param fs_paths - stats the task file, and for a name that's no builtin, the file it hints
 * @param task_name - a builtin name or a task path, relative to the project of `fs_paths`
 */
export const resolve_task = async (
	fs_paths: FsPaths,
	task_name: string
): Promise<ResolveTaskResult> => {
	const project_root = fs_paths.project.path;
	if (!is_task_path_input(task_name)) {
		if (task_name === TASK_VERB) {
			return {
				ok: false,
				reasons: [
					`\`${TASK_VERB}\` is the CLI verb \`gro ${TASK_VERB} <path>\`, not a builtin: ` +
						`invoke a project task by its path, like \`${LIB_DIR}foo${TASK_FILE_SUFFIX_TS}\`.`
				]
			};
		}
		if (is_builtin_task_name(task_name)) {
			return { ok: true, id: null, name: task_name };
		}
		return { ok: false, reasons: await to_no_builtin_reasons(fs_paths, task_name, project_root) };
	}
	if (!is_task_path(task_name)) {
		if (is_removed_builtin_prefix(task_name)) {
			return { ok: false, reasons: [to_removed_builtin_prefix_message(task_name)] };
		}
		const reasons = [
			`\`${escape_controls(task_name)}\` is not a task path: ${TASK_PATH_SUFFIX_RULE}.`
		];
		const hint = await to_task_path_hint(task_name, fs_paths);
		if (hint !== null) reasons.push(hint);
		return { ok: false, reasons };
	}
	const name = to_task_path(task_name, project_root);
	const id = posix_resolve(project_root, name);
	const stat = await stat_path(fs_paths, id);
	if (!stat.ok) {
		return { ok: false, reasons: [`Can't read \`${escape_controls(name)}\`: ${stat.message}`] };
	}
	const { info } = stat;
	if (info?.kind !== 'file') {
		return {
			ok: false,
			reasons: [
				info
					? `\`${escape_controls(name)}\` is not a task file: it's a directory or a special file.`
					: `No task file at \`${escape_controls(name)}\`.`
			]
		};
	}
	return { ok: true, id, name };
};

/**
 * Stats a path from outside, following symlinks, `info` `null` when nothing is there
 * or a file is where a directory would be, both meaning no task is at the path,
 * and any other fs failure the message for a reason, never thrown.
 */
const stat_path = async (
	fs_paths: FsPaths,
	path: string
): Promise<{ ok: true; info: FileInfo | null } | { ok: false; message: string }> => {
	try {
		const opened = await fs_paths.open_path(path);
		return { ok: true, info: await opened.dir.stat(opened.path) };
	} catch (error) {
		if (is_fs_error(error, 'not_a_directory')) return { ok: true, info: null };
		if (is_fs_error(error)) return { ok: false, message: format_error_detail(error) };
		throw error;
	}
};

/**
 * A name that could be a task file's stem, the only kind the missing-builtin error hints a path for.
 */
const TASK_STEM_MATCHER = /^[\w-]+$/;

/**
 * The error for a bare name that's not a builtin:
 * the builtin list and, for a name that could be a file's stem,
 * the path that runs a project task of that name, with one stat to say whether that file exists.
 */
const to_no_builtin_reasons = async (
	fs_paths: FsPaths,
	task_name: string,
	project_root: string
): Promise<Array<string>> => {
	const reasons = [
		`No builtin \`${escape_controls(task_name)}\`.`,
		`Builtins: ${Object.keys(GRO_BUILTIN_TASK_SUMMARIES).join(', ')}`
	];
	if (!TASK_STEM_MATCHER.test(task_name)) return reasons; // like `task.ts`, no sensible path to hint
	const hint_path = LIB_DIR + task_name + TASK_FILE_SUFFIX_TS;
	const hint_file = await stat_path(fs_paths, posix_join(project_root, hint_path));
	if (!hint_file.ok) {
		reasons.push(`Can't read \`${hint_path}\`: ${hint_file.message}`);
		return reasons;
	}
	reasons.push(
		hint_file.info !== null
			? `\`${hint_path}\` exists, run it by path: \`gro task ${hint_path}\``
			: `Project tasks run by path, like \`gro task ${hint_path}\` (no file there).`
	);
	return reasons;
};

/**
 * Invokes what the CLI's args name:
 * `gro` lists the builtins and usage, importing no task module;
 * `gro <name>` runs a builtin;
 * `gro task` lists the project's tasks under `src/`, importing each;
 * `gro task <dir>` lists the tasks under `dir`;
 * `gro task <path>` runs the task file at `path`.
 * A path without `gro task` is an error with a hint, as listing is never a fallthrough.
 * A builtin's section after `--` that starts with a flag is refused, as no builtin reads one
 * but `test` its first (`to_unread_flag_sections`), so it would be dropped;
 * `gro run` is exempt: a `--` before its path ends Gro's flags (`to_task_args`),
 * and after its path every arg is the script's.
 * @param deps - the run's handles and values, passed to the task it invokes,
 * its `fs_paths` opening the paths the args name and its `platform` naming the running Gro
 * @param task_args - the parsed CLI args
 * @param config - the Gro configuration
 */
export const invoke_cli = async (
	deps: InvokeTaskDeps,
	task_args: CliTaskArgs,
	config: GroConfig
): Promise<void> => {
	const { fs_paths, raw_rest_args, import_module, platform } = deps;
	const { task_name, task_path, args } = task_args;
	// the CLI's own task reads the first section as its own, the tasks it invokes never do
	const implicit_rest_args = to_implicit_rest_args(raw_rest_args);

	if (!task_name) {
		// gro answers `gro` alone and `gro -v` alone natively, printing what this prints
		const log = new Logger('gro');
		if (args.version || args.v) {
			log.info(`${st('gray', 'v')}${st('cyan', platform.gro.version || '[no version]')}`);
			return;
		}
		log_builtin_tasks(log, platform.cli_name);
		return;
	}

	if (task_name === TASK_VERB) {
		if (task_path !== null && is_task_path(task_path)) {
			await invoke_task(deps, task_path, args, { config, implicit_rest_args });
			return;
		}
		await list_tasks(fs_paths, task_path, config, import_module, new Logger('gro task'));
		return;
	}

	if (is_task_path_input(task_name) && !is_removed_builtin_prefix(task_name)) {
		const log = new Logger('gro');
		log_error_reasons(log, [await to_task_path_without_verb_message(task_name, fs_paths)]);
		throw new ReportedError();
	}

	// a builtin reads no flag-first section but `test`'s first, so one would be dropped,
	// and `gro publish -- --dry` would publish; a project task by path owns its sections,
	// and `gro run`'s args after its path are the script's, its usage printed without one
	if (is_builtin_task_name(task_name) && task_name !== RUN_TASK_NAME) {
		const reads_first_section = task_name === 'test';
		const unread = to_unread_flag_sections(raw_rest_args, reads_first_section);
		if (unread.length) {
			const reads_tool_sections = BUILTIN_TOOL_SECTION_READERS.has(task_name);
			log_error_reasons(
				new Logger('gro'),
				unread.map((section) =>
					to_unread_flag_section_message(
						task_name,
						reads_first_section,
						reads_tool_sections,
						section
					)
				)
			);
			throw new ReportedError();
		}
	}

	// `gro run` is like `node`, so the CLI gives it timings no one prints
	await invoke_task(deps, task_name, args, {
		config,
		implicit_rest_args,
		timings: task_name === RUN_TASK_NAME ? new Timings() : undefined
	});
};

/**
 * The builtins whose own run, or a plugin it runs, reads a section naming a tool
 * (`to_forwarded_argv`), like `gro check -- vitest --watch`;
 * a builtin that reaches one only through a builtin it invokes, like `publish` through `check`, isn't one.
 * Only these are offered a tool's section for args they refuse,
 * as a section naming a tool no one reads would be dropped, and `gro publish -- npm --dry` would publish.
 * @internal
 */
export const BUILTIN_TOOL_SECTION_READERS: ReadonlySet<keyof GroBuiltinTasks> = new Set([
	'build',
	'check',
	'dev',
	'lint',
	'test',
	'typecheck',
	'upgrade'
]);

/**
 * The builtins of `BUILTIN_TOOL_SECTION_READERS` that reach a tool's section only through the
 * plugins they run, the project's config choosing them, so one may run none that reads it,
 * like a project with no SvelteKit app or library.
 * @internal
 */
export const BUILTIN_PLUGIN_RUNNERS: ReadonlySet<keyof GroBuiltinTasks> = new Set(['build', 'dev']);

/**
 * The builtins that read no section after `--` but a `gro` one naming them,
 * each refusing any first section in its run (`assert_no_implicit_rest_args`),
 * so the CLI's refusal of a flag-first section gives the same reason (`to_own_section_reads`).
 * @internal
 */
export const BUILTIN_OWN_SECTION_READERS: ReadonlySet<keyof GroBuiltinTasks> = new Set([
	'format',
	'gen'
]);

/**
 * The refusal of a flag-first section the builtin `task_name` doesn't read,
 * naming the section, each arg quoted for a shell (`shell_quote`), and the places it offers:
 * before the `--` or in a `gro` section for the task's own args,
 * and in a section naming a tool when the builtin reads one,
 * on the condition that a plugin reads it when only its plugins can.
 * @param reads_first_section - whether the builtin reads its first section, as `test` does
 * @param reads_tool_sections - whether the builtin reads a tool's section (`BUILTIN_TOOL_SECTION_READERS`)
 */
const to_unread_flag_section_message = (
	task_name: keyof GroBuiltinTasks,
	reads_first_section: boolean,
	reads_tool_sections: boolean,
	section: Array<string>
): string => {
	const section_args = shell_quote_args(section);
	const reads = reads_first_section
		? 'reads a section starting with a flag only right after the first `--`'
		: BUILTIN_OWN_SECTION_READERS.has(task_name)
			? to_own_section_reads(task_name)
			: 'reads no section starting with a flag';
	const before = `put the args before the \`--\` (\`gro ${task_name} ${section_args}\`)`;
	const forward = `forward them as \`-- gro ${task_name} ${section_args}\``;
	const tool = BUILTIN_PLUGIN_RUNNERS.has(task_name)
		? `or name the tool, when a plugin reads its section (\`-- <tool> ${section_args}\`)`
		: `or name the tool that reads them (\`-- <tool> ${section_args}\`)`;
	return (
		`\`gro ${task_name}\` ${reads}, so it refuses \`-- ${section_args}\` rather than drop it: ` +
		(reads_tool_sections ? `${before}, ${forward}, ${tool}` : `${before} or ${forward}`)
	);
};

/**
 * Lists the task files under `dir`, importing each to read its summary,
 * then reports each task that fails to load and fails.
 * @param dir - the directory the user named, `null` for the default `src/`
 */
const list_tasks = async (
	fs_paths: FsPaths,
	dir: string | null,
	config: GroConfig,
	import_module: ImportModule,
	log: Logger
): Promise<void> => {
	const dir_id = posix_resolve(fs_paths.project.path, dir ?? SOURCE_DIR);
	const stat = await stat_path(fs_paths, dir_id);
	if (!stat.ok) {
		log_error_reasons(log, [
			`Can't read \`${escape_controls(dir ?? SOURCE_DIR)}\`: ${stat.message}`
		]);
		throw new ReportedError();
	}
	if (stat.info?.kind !== 'directory') {
		// the user named no path, so don't blame one
		if (dir === null) {
			log_error_reasons(log, [
				`\`gro ${TASK_VERB}\` lists the tasks under \`${SOURCE_DIR}\`, and there's no \`${SOURCE_DIR}\` directory here: ` +
					`run a task file with \`gro ${TASK_VERB} <path>\` or list a directory's with \`gro ${TASK_VERB} <dir>\`.`
			]);
			throw new ReportedError();
		}
		const reasons = [
			`\`${escape_controls(dir)}\` is not a directory or a task file: ${TASK_PATH_SUFFIX_RULE}.`
		];
		if (is_builtin_task_name(dir)) {
			reasons.push(`\`${dir}\` is a builtin: run it with \`gro ${dir}\`.`);
		} else {
			const hint = await to_task_path_hint(dir, fs_paths);
			if (hint !== null) reasons.push(hint);
		}
		log_error_reasons(log, reasons);
		throw new ReportedError();
	}
	let entries: Array<TaskRegistryEntry>;
	try {
		entries = await task_registry_find(fs_paths, dir_id, config.search_filters);
	} catch (error) {
		if (!is_fs_error(error)) throw error;
		log_error_reasons(log, [
			`Can't read \`${escape_controls(dir ?? SOURCE_DIR)}\`: ${format_error_detail(error)}`
		]);
		throw new ReportedError();
	}
	const modules: Array<TaskModuleMeta> = [];
	const reasons: Array<string> = [];
	for (const { id, name } of entries) {
		const loaded = await load_task(id, name, fs_paths.project.path, import_module);
		if (loaded.ok) modules.push(loaded.value);
		else reasons.push(loaded.reason);
	}
	// list what loads, so one broken task hides none of the others
	if (modules.length || !reasons.length)
		log_tasks(log, modules, print_path(dir_id, fs_paths.project.path));
	// a directory with no tasks beside a task file of its name, like `update/` and `update.task.ts`
	if (!modules.length && !reasons.length && dir !== null) {
		const task_file = await find_task_file_for_input(dir, fs_paths);
		if (task_file !== null) log.info(to_run_task_file_hint(task_file));
	}
	if (reasons.length) {
		log_error_reasons(log, reasons);
		throw new ReportedError();
	}
};
