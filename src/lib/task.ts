import type { Args } from '@fuzdev/fuz_util/args.ts';
import type { Logger } from '@fuzdev/fuz_util/log.ts';
import { posix_relative, posix_resolve, type PathId } from '@fuzdev/fuz_util/path.ts';
import type { Result } from '@fuzdev/fuz_util/result.ts';
import type { Timings } from '@fuzdev/fuz_util/timings.ts';
import type { Schema } from '@fuzdev/fuz_schema/schema.ts';
import type { GroConfig } from './gro_config.ts';
import type { ParsedSvelteConfig } from './svelte_config.ts';
import type { GroPackage } from './package_json.ts';
import { print_path } from './paths.ts';
import { load_module, type ImportModule } from './modules.ts';
import type { ModuleGraph } from './module_graph.ts';
import { GRO_BUILTIN_TASK_SUMMARIES, type GroBuiltinTasks } from './gro_builtin_tasks.ts';
import type { TaskArgsInput, TaskName } from './task_registry.ts';
import { print_error_with_causes } from './internal/error_report.ts';

// copied when this module loads, so a later patch of `Object.hasOwn` makes no other name a builtin
const { hasOwn } = Object;

export interface Task<
	TArgs = Args,
	TArgsSchema extends Schema<Args, Args> = Schema<Args, Args>, // TODO improve type? separate input/output?
	TReturn = unknown
> {
	run: (ctx: TaskContext<TArgs>) => TReturn | Promise<TReturn>;
	summary?: string;
	Args?: TArgsSchema;
}

export interface TaskContext<TArgs = object> {
	task_args: TArgs;
	config: GroConfig;
	/**
	 * Resolved on first access, so tasks that don't touch it
	 * never pay to read the SvelteKit config.
	 */
	svelte_config: Promise<ParsedSvelteConfig>;
	/**
	 * The project's module graph, loaded on first use.
	 */
	graph: ModuleGraph;
	log: Logger;
	timings: Timings;
	/**
	 * The running Gro, its version and package directory, as the root found it.
	 */
	gro: GroPackage;
	invoke_task: InvokeTask;
	/**
	 * The forwarded section the task reads as its own without naming a tool,
	 * like `--watch` in `gro test -- --watch`, frozen:
	 * for the task the CLI invoked, the CLI's first section after `--`, none when it starts with `gro`,
	 * and for any other task what its caller passed, none by default.
	 * The CLI refuses a builtin's flag-first section but `test`'s, so for any other builtin but `run`,
	 * and the plugins of `gro dev` and `gro build`, a non-empty one starts with a word, like a tool's name.
	 * Data about the command line, never inherited by the tasks this one invokes.
	 */
	implicit_rest_args: ReadonlyArray<string>;
	/**
	 * The CLI args from the first `--` on, frozen, the sections forwarded to the tools tasks run,
	 * passed unchanged to the tasks this one invokes. Data about the command line, as `invoke_task`
	 * was given it, none for `gro run`, whose args after its path are the script's.
	 */
	raw_rest_args: ReadonlyArray<string>;
}

/**
 * Invokes a task: a name always means a builtin, and a path always means a task file,
 * relative to the cwd and ending in `.task.ts` or `.task.js`.
 *
 * Literal names and paths are checked against `TaskRegistry`
 * and args against the task's `Args` schema input.
 * A literal task path not in the registry, or a name widened to `string`, takes loose `Args`.
 */
export type InvokeTask = <TName extends string>(
	task_name: InvokeTaskName<TName>,
	...rest: InvokeTaskRest<TName>
) => Promise<void>;

/**
 * A literal task file path, ending in `.task.ts` or `.task.js`.
 */
export type TaskPathLiteral = `${string}.task.ts` | `${string}.task.js`;

/**
 * A literal must be in `TaskRegistry` or be a task file path, a widened `string` passes through.
 */
export type InvokeTaskName<TName extends string> = string extends TName
	? TName
	: TName extends TaskName | TaskPathLiteral
		? TName
		: TaskName;

/**
 * Strips any leading `./` from a literal task path,
 * so `./src/lib/x.task.ts` keys the registry like `src/lib/x.task.ts`.
 */
export type TaskPathNormalized<TName extends string> = TName extends `./${infer TRest}`
	? TaskPathNormalized<TRest>
	: TName;

/**
 * The args `InvokeTask` accepts for `TName`:
 * the input type of the registered task's `Args` schema,
 * keyed by its name or normalized path, or loose `Args` for a task not in the registry.
 */
export type InvokeTaskArgs<TName extends string> =
	TaskPathNormalized<TName> extends infer TKey extends TaskName ? TaskArgsInput<TKey> : Args;

/**
 * Makes `args` required when the task's `Args` has required fields.
 */
export type InvokeTaskRest<TName extends string> =
	// eslint-disable-next-line @typescript-eslint/no-empty-object-type -- `{}` assignable means no required fields
	{} extends InvokeTaskArgs<TName>
		? [args?: InvokeTaskArgs<TName>, options?: InvokeTaskContextOptions]
		: [args: InvokeTaskArgs<TName>, options?: InvokeTaskContextOptions];

/**
 * The options a task's `invoke_task` takes, after the task name and args.
 */
export interface InvokeTaskContextOptions {
	/**
	 * The config the invoked task runs with, defaults to the invoking task's.
	 * The invoked task still shares the invoking task's `graph`,
	 * so this config's `watch` doesn't apply.
	 */
	config?: GroConfig;
	/**
	 * The invoked task's `implicit_rest_args`, none by default,
	 * so a task forwards its own section only on purpose,
	 * like a wrapper passing `implicit_rest_args` to the `test` it invokes.
	 */
	implicit_rest_args?: ReadonlyArray<string>;
}

/**
 * The suffix of a TypeScript task file, which `gro task <path>` requires with `TASK_FILE_SUFFIX_JS`.
 */
export const TASK_FILE_SUFFIX_TS = '.task.ts';
/**
 * The suffix of a JS task file, which `gro task <path>` requires with `TASK_FILE_SUFFIX_TS`.
 */
export const TASK_FILE_SUFFIX_JS = '.task.js';
/**
 * Every task file suffix, the only files `gro task` runs and lists.
 */
export const TASK_FILE_SUFFIXES = [TASK_FILE_SUFFIX_TS, TASK_FILE_SUFFIX_JS];

/**
 * The CLI verb that runs or lists project tasks by path, `gro task [path]`.
 */
export const TASK_VERB = 'task';

/**
 * Whether `path` ends in a task file suffix, `.task.ts` or `.task.js`.
 */
export const is_task_path = (path: string): boolean =>
	path.endsWith(TASK_FILE_SUFFIX_TS) || path.endsWith(TASK_FILE_SUFFIX_JS);

/**
 * Whether a task input names a path rather than a builtin:
 * it contains a `/` or ends in a task file suffix.
 * Anything else is a builtin name, never looked up on the filesystem.
 */
export const is_task_path_input = (input: string): boolean =>
	input.includes('/') || is_task_path(input);

/**
 * Normalizes a task path to be relative to `project_root`,
 * the form tasks are displayed, keyed, and forwarded args by.
 * A relative `path` is relative to `project_root`, with or without a leading `./`.
 * @param path - a relative or absolute task path
 * @param project_root - the project root
 */
export const to_task_path = (path: string, project_root: string): string =>
	posix_relative(project_root, posix_resolve(project_root, path));

/**
 * The command that runs the task `name`, a builtin name or a normalized task path,
 * which is also the key its forwarded args are given by, like `gro check -- gro task src/x.task.ts --a`.
 */
export const to_task_command = (name: string): string =>
	is_task_path_input(name) ? `gro ${TASK_VERB} ${name}` : `gro ${name}`;

/**
 * Whether `name` is one of Gro's builtin tasks.
 */
export const is_builtin_task_name = (name: string): name is keyof GroBuiltinTasks =>
	hasOwn(GRO_BUILTIN_TASK_SUMMARIES, name);

/**
 * Imports each of Gro's builtin tasks by name, a literal import of its module,
 * so a builtin loads by a specifier relative to Gro's own module wherever Gro is loaded from,
 * never by a path built from a module's URL.
 * Gro's is the generated `GRO_BUILTIN_TASK_IMPORTS`, which `invoke_task` imports.
 */
export type BuiltinTaskImports = {
	readonly [TName in keyof GroBuiltinTasks]: () => Promise<GroBuiltinTasks[TName]>;
};

/**
 * A task file's module, which exports the `task`.
 */
export interface TaskModule {
	task: Task;
}

/**
 * A loaded task module with its id and display name.
 */
export interface TaskModuleMeta {
	/**
	 * The task file's path, `null` for a builtin, which loads by name from `BuiltinTaskImports`.
	 */
	id: PathId | null;
	/**
	 * The builtin name or normalized root-relative path the task is displayed and keyed by.
	 */
	name: string;
	mod: TaskModule;
}

/**
 * A loaded task module, or why it didn't load.
 */
export type LoadTaskResult = Result<{ value: TaskModuleMeta }, { reason: string }>;

/**
 * Imports the task module at `id`, displayed as `name`.
 * @param project_root - the absolute project root a failure names `id` relative to
 * @param import_module - loads the module
 */
export const load_task = async (
	id: PathId,
	name: string,
	project_root: PathId,
	import_module: ImportModule
): Promise<LoadTaskResult> => {
	const loaded = await load_module(id, import_module, validate_task_module);
	if (loaded.ok) return { ok: true, value: { id, name, mod: loaded.mod } };
	return {
		ok: false,
		reason:
			loaded.type === 'failed_import'
				? `Task module ${print_path(id, project_root)} failed to import: ${print_error_with_causes(loaded.error)}`
				: `Task module ${print_path(id, project_root)} has no \`task\` export with a \`run\` function.`
	};
};

/**
 * Imports the builtin task `name` from `builtin_tasks`.
 * @param builtin_tasks - imports each builtin by name
 */
export const load_builtin_task = async (
	name: keyof GroBuiltinTasks,
	builtin_tasks: BuiltinTaskImports
): Promise<LoadTaskResult> => {
	let mod: Record<string, any>;
	try {
		mod = await builtin_tasks[name]();
	} catch (error) {
		return {
			ok: false,
			reason: `Builtin task \`${name}\` failed to import: ${print_error_with_causes(error)}`
		};
	}
	if (!validate_task_module(mod)) {
		return {
			ok: false,
			reason: `Builtin task \`${name}\` has no \`task\` export with a \`run\` function.`
		};
	}
	return { ok: true, value: { id: null, name, mod } };
};

/**
 * Whether a module is a task module, exporting a `task` with a `run` function.
 * @param mod - the imported module
 */
export const validate_task_module = (mod: Record<string, any>): mod is TaskModule =>
	!!mod.task && typeof mod.task.run === 'function';
