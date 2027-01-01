/**
 * The grants a builtin task declares, and the `host` its context gets, cut from the run's handles by
 * them.
 *
 * Gro's tasks are exported, so a builtin that imported a granted host module would lend its grant to
 * every importer. It declares its `task.grants` instead, which the genfile of `gro_builtin_tasks.ts`
 * writes to `GRO_BUILTIN_TASK_GRANTS`, and to `src/builtin_grants.json` for gro to read before any
 * JS runs. Run `gro gen` after changing them.
 *
 * The cut is a guardrail on either runtime, against a builtin's own mistakes, never a boundary
 * (`src/docs/task.md`, under "a builtin's `host` and `grants`").
 *
 * @module
 */

import type { Args } from '@fuzdev/fuz_util/args.ts';
import type { Schema } from '@fuzdev/fuz_schema/schema.ts';

import type { Env } from './env.ts';
import type { FsPaths, FsRemovablePaths } from './fs_paths.ts';
import type { SpawnProgram, SpawnProgramOptions } from './spawn.ts';
import type { ProcessOutput } from './stdout.ts';
import type { GroBuiltinTasks } from './gro_builtin_tasks.ts';
import type { GroHandles } from './invoke_task.ts';
import type { ImportModule } from './modules.ts';
import type { InvokeTaskRest, TaskContext } from './task.ts';
import { SpawnError } from './spawn_error.ts';
import { find_local_cli, to_local_cli_path } from './cli.ts';
import { create_record } from './internal/records.ts';

// copied at load, and the host and its `programs` are null-prototype records, a guardrail against
// accidental prototype pollution widening a host
const { freeze, hasOwn } = Object;

/**
 * A program a builtin starts, keyed in its grants by its role.
 * A role is its tool's name with `_cli` (`eslint_cli`, `vitest_cli`, `git_cli`),
 * the tool's dashes dropped or made underscores (`sveltekit_cli`, `svelte_check_cli`),
 * and the tool is the product when its program is named otherwise (`typescript_cli` runs `tsc`).
 */
export interface BuiltinProgramGrant {
	/** The program, as `spawn.program` resolves it. */
	readonly name: string;
	/**
	 * Whether the program is the project's own install, `node_modules/.bin/<name>`,
	 * never one on `PATH`, as `find_local_cli` looks.
	 */
	readonly local?: true;
	/** The host variables passed beyond the base set, or `'all'` (`SpawnProgramOptions.pass_env`). */
	readonly pass_env?: ReadonlyArray<string> | 'all';
	/** The variables left out of what `pass_env: 'all'` passes. */
	readonly omit_env?: ReadonlyArray<string>;
	/** The variables set for the program, whatever the host's are. */
	readonly env?: Readonly<Record<string, string>>;
	/**
	 * The tool directories the program writes on its own. On gro the program's box writes each one the
	 * project declares a dependency for, and no other tool directory unless an `--allow-run-write=`
	 * covers it. Nothing reads this on Node, where no box holds a program.
	 */
	readonly write?: ReadonlyArray<BuiltinToolDir>;
}

/**
 * A directory a tool writes on its own, relative to the project root,
 * which a program's grant names as its `write`:
 * SvelteKit's whole output, the modules it generates for a build and for a dev server,
 * and its route types;
 * its generated tsconfig and types in `node_modules/$app`;
 * Vite's bundled config, written and removed as a config loads;
 * and Vitest's own cache.
 * `node_modules/.vite`, the optimized dependencies a later `dev` loads, is no tool's,
 * and neither is fuz_css's `.fuz/cache`, whose entries a later `dev` or `build` trusts.
 */
export type BuiltinToolDir =
	| '.svelte-kit'
	| '.svelte-kit/generated/build'
	| '.svelte-kit/generated/dev'
	| '.svelte-kit/types'
	| 'node_modules/$app'
	| 'node_modules/.vite-temp'
	| 'node_modules/.vite/vitest';

/** The filesystem a builtin reaches, each path relative to the project root, `.` the project. */
export interface BuiltinFsGrant {
	readonly read?: ReadonlyArray<string>;
	readonly write?: ReadonlyArray<string>;
}

/** What a builtin task needs, declared as its `task.grants`, the data its `host` is cut by. */
export interface BuiltinTaskGrants {
	readonly fs?: BuiltinFsGrant;
	/**
	 * The environment variables the task reads, by exact name, through `host.env`, narrowed to them.
	 */
	readonly env?: ReadonlyArray<string>;
	readonly programs?: Readonly<Record<string, BuiltinProgramGrant>>;
	/**
	 * Whether the task loads the project's modules, like genfiles, which run as project code,
	 * through the run's project loader, `host.import_module`.
	 */
	readonly project_modules?: true;
	/** Whether the task writes to standard output, `host.stdout`. */
	readonly stdout?: true;
	/** Whether the task writes to standard error, `host.stderr`. */
	readonly stderr?: true;
	/**
	 * The builtins the task invokes, by name, each run with its own grants,
	 * marked with what narrows the invoke;
	 * invoking any other task through its own `invoke_task` is an error.
	 */
	readonly invokes?: Readonly<Partial<Record<keyof GroBuiltinTasks, BuiltinInvokeGrant>>>;
}

/**
 * How a builtin invokes another, data a runtime reads to know which builtins
 * a command's closure holds, and with what grants, from its command line.
 * `{}` marks nothing: the invoke may run whatever the invoking task's args are.
 */
export interface BuiltinInvokeGrant {
	/**
	 * A boolean arg of the invoking task, the invoke running only when it's `true`
	 * once parsed, its default and its `no-` dual applied,
	 * so the closure holds the invoked builtin only when the command's args leave it on:
	 * `check`'s `build` under `--build`, and its `test` unless `--no-test`;
	 * an invoke when it's not is an error.
	 */
	readonly when?: string;
	/**
	 * The invoke runs with its `check` arg set, writing no source, so the closure holds the invoked
	 * builtin's grants without their writes to the project, its programs' tool directories aside,
	 * and the same for the builtins it invokes in turn:
	 * `check`'s `gen` and `format`, invoked with `check: true`.
	 * A builtin some invoke marks so is check-capable: a command line that runs it
	 * with its own `--check`, like `gro gen --check`, holds the same grants, its writes dropped.
	 * The mark is data for a runtime that holds a command to its closure's grants;
	 * nothing enforces it on Node, where a forwarded arg can run the invoke in write mode.
	 */
	readonly check?: true;
}

/**
 * The programs a builtin's grants name, by role, each built by the run's `spawn` with the grant's
 * environment. A `local` one is looked for only in the project's `node_modules/.bin`.
 * A role the grants don't list throws `SpawnError` `not_granted`.
 */
export interface BuiltinPrograms<TRole extends string = string> {
	/** @throws `SpawnError` - `not_found` and the rest `Spawn.program` throws, or `not_granted` */
	program(role: TRole): SpawnProgram;
	/**
	 * @returns the program, or `null` when it isn't found
	 * @throws `SpawnError` - as `Spawn.find` does, or `not_granted`
	 * @throws `TaskError` - for a `local` grant, as `find_local_cli` throws
	 */
	find(role: TRole): SpawnProgram | null;
}

/**
 * The handles a builtin task gets, each present only when its grants name it.
 * `fs_paths` is the run's whole `FsPaths`, typed with its removals only when they name a `write`.
 */
export type BuiltinHost<TGrants extends BuiltinTaskGrants = BuiltinTaskGrants> = object &
	(TGrants extends { fs: BuiltinFsGrant }
		? {
				readonly fs_paths: TGrants extends { fs: { write: ReadonlyArray<string> } }
					? FsRemovablePaths
					: FsPaths;
			}
		: unknown) &
	(TGrants extends { env: ReadonlyArray<string> } ? { readonly env: Env } : unknown) &
	(TGrants extends { stdout: true } ? { readonly stdout: ProcessOutput } : unknown) &
	(TGrants extends { stderr: true } ? { readonly stderr: ProcessOutput } : unknown) &
	(TGrants extends { project_modules: true } ? { readonly import_module: ImportModule } : unknown) &
	(TGrants extends { programs: infer TPrograms }
		? { readonly programs: BuiltinPrograms<Extract<keyof TPrograms, string>> }
		: unknown);

/** The builtins a builtin's grants let it invoke, `never` when they name none. */
export type BuiltinInvokes<TGrants extends BuiltinTaskGrants> = TGrants extends {
	invokes: infer TInvokes;
}
	? Extract<keyof TInvokes, keyof GroBuiltinTasks>
	: never;

/**
 * A builtin's `invoke_task`, typed to the builtins its grants' `invokes` name,
 * each taking its own `Args`, so invoking any other fails to compile.
 */
export type BuiltinInvokeTask<TName extends keyof GroBuiltinTasks> = <TInvoked extends TName>(
	task_name: TInvoked,
	...rest: InvokeTaskRest<TInvoked>
) => Promise<void>;

/**
 * A builtin task's context: a project task's, its `invoke_task` typed by its grants' `invokes`,
 * the `host` cut by its grants, and the command plan's `vitest_module_cache` and `diffs_policy`.
 */
export interface BuiltinTaskContext<
	TArgs = object,
	TGrants extends BuiltinTaskGrants = BuiltinTaskGrants
> extends Omit<TaskContext<TArgs>, 'invoke_task'> {
	invoke_task: BuiltinInvokeTask<BuiltinInvokes<TGrants>>;
	host: BuiltinHost<TGrants>;
	/**
	 * Where `gro test` points Vitest's module cache, `null` to turn it off,
	 * the command plan's `vitest_module_cache`.
	 */
	vitest_module_cache: string | null;
	/**
	 * Whether the CLI diffs the project's policy file before `gro check` runs,
	 * the command plan's `diffs_policy`.
	 */
	diffs_policy: boolean;
}

/**
 * A builtin task, a `Task` with the `grants` its `host` is cut by,
 * so a module re-exporting the `task` carries them.
 */
export interface BuiltinTask<TArgs = Args, TGrants extends BuiltinTaskGrants = BuiltinTaskGrants> {
	run: (ctx: BuiltinTaskContext<TArgs, TGrants>) => unknown;
	summary?: string;
	Args?: Schema<Args, Args>;
	grants: TGrants;
}

/**
 * Cuts the run's handles by a builtin's grants into its `host`, a frozen null-prototype record
 * holding each handle only when the grants name it. `env` is narrowed to the grant's names, while
 * `fs_paths` isn't narrowed to its paths.
 */
export const create_builtin_host = <TGrants extends BuiltinTaskGrants>(
	handles: GroHandles,
	grants: TGrants
): BuiltinHost<TGrants> => {
	const host: Record<string, unknown> = create_record({});
	if (grants.fs) host.fs_paths = handles.fs_paths;
	if (grants.env) host.env = handles.env.narrow(grants.env);
	if (grants.stdout) host.stdout = handles.stdout;
	if (grants.stderr) host.stderr = handles.stderr;
	if (grants.project_modules) host.import_module = handles.import_module;
	const { programs } = grants;
	if (programs) {
		const { spawn } = handles;
		/** The grant of `role` and the program's environment, refusing a role it doesn't grant. */
		const to_granted = (
			role: string
		): { grant: BuiltinProgramGrant; options: SpawnProgramOptions } => {
			const grant = hasOwn(programs, role) ? programs[role] : undefined;
			if (!grant) throw new SpawnError('not_granted', role);
			const options: SpawnProgramOptions = {};
			if (grant.pass_env !== undefined) options.pass_env = grant.pass_env;
			if (grant.omit_env !== undefined) options.omit_env = grant.omit_env;
			if (grant.env !== undefined) options.env = grant.env;
			return { grant, options };
		};
		host.programs = freeze(
			create_record({
				program: (role: string): SpawnProgram => {
					const { grant, options } = to_granted(role);
					return spawn.program(grant.local ? to_local_cli_path(grant.name) : grant.name, options);
				},
				find: (role: string): SpawnProgram | null => {
					const { grant, options } = to_granted(role);
					return grant.local
						? find_local_cli(spawn, grant.name, options)
						: spawn.find(grant.name, options);
				}
			})
		);
	}
	return freeze(host) as BuiltinHost<TGrants>;
};
