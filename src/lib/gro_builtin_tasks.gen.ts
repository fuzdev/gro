import type { Gen } from './gen.ts';
import { fs } from './fs.ts';
import { create_fs_paths } from './fs_paths.ts';
import { cwd } from './cwd.ts';
import {
	task_registry_find_builtins,
	task_registry_render_builtin_imports,
	task_registry_render_builtins,
	type BuiltinTaskEntry
} from './task_registry.ts';
import type { BuiltinTaskGrants } from './builtin_host.ts';
import { GIT_LOCAL_PASS_ENV } from './git.ts';
import { import_module_node } from './internal/node_import_module.ts';
import { posix_dirname } from '@fuzdev/fuz_util/path.ts';
import type { AnySchema } from '@fuzdev/fuz_schema/schema.ts';
import {
	get_schema_fields,
	resolve_schema_meta,
	unwrap_schema
} from '@fuzdev/fuz_schema/introspect.ts';

/**
 * The grants of the CLI's own steps before any task, rendered as `GRO_CLI_GRANTS`,
 * which `gro_main` cuts its host by, as `run_task` cuts a builtin's by `GRO_BUILTIN_TASK_GRANTS`:
 * reading the project, to resolve the command, and loading the project's code,
 * its config and the task modules `gro task` lists.
 * Exported for Gro's own fixtures, which read the table's sources, not its generated output,
 * so one `gro gen` pass is enough.
 *
 * @nodocs
 */
export const cli_grants = {
	// resolves a task path and lists the project's tasks
	fs: { read: ['.'] },
	// loads the project's code: its `gro.config.ts`, and the task modules `gro task` lists
	project_modules: true
} as const satisfies BuiltinTaskGrants;

/**
 * What a program needs from outside the project wherever a run of gro may start it,
 * a command's closure, `gro task`, or `gro run` when `--allow-run=` names it,
 * rendered into the JSON's `program_needs` for gro alone: the Node gro runs no box and reads none of it.
 * A row is keyed by the program: `match` says whether it applies to a program granted by that name
 * or to one whose pinned file is that program, as a rustup proxy is whatever name it's run by;
 * `run_by_tools` says a command takes it whenever it may start any program, since its tools run that program;
 * `pass_env` is what its `pass_env` may name with no `--allow-run-env=`, exact names but git's own glob;
 * and `execute_writes` lets its own box, and no other program's, execute what it writes,
 * as cargo runs the build scripts and tests it builds.
 * What each reads, gro knows by the key: git its home config and the project's git directories,
 * cargo its config files and the registry and git caches of its home, rustup its settings and toolchains.
 */
const program_needs: Record<
	string,
	{
		match: 'name' | 'file';
		run_by_tools?: true;
		pass_env: ReadonlyArray<string>;
		execute_writes?: true;
	}
> = {
	git: { match: 'name', run_by_tools: true, pass_env: GIT_LOCAL_PASS_ENV },
	// never `CARGO_*`, which holds the registry tokens every build script would see
	cargo: { match: 'name', pass_env: ['CARGO_HOME', 'CARGO_TARGET_DIR'], execute_writes: true },
	rustup: { match: 'file', pass_env: ['RUSTUP_HOME', 'RUSTUP_TOOLCHAIN'] }
};

/**
 * The args a builtin's `Args` holds, by name: a boolean's default, `null` for any other arg,
 * or `null` for a builtin with no `Args`, whose args Node passes unparsed.
 * `gro` reads a command line against it as `args_parse` would:
 * a key it doesn't hold or a boolean given a value refused, a `no-` dual synced
 * only where both are booleans, and a `when` invoke's arg defaulted when the command line sets nothing.
 * @throws Error for a boolean with no plain default, or an arg with aliases, which gro doesn't read
 */
const to_args_record = (
	name: string,
	Args: AnySchema | undefined
): Record<string, boolean | null> | null => {
	if (!Args) return null;
	const record: Record<string, boolean | null> = {};
	for (const field of get_schema_fields(Args)) {
		if (resolve_schema_meta(field.schema, 'aliases')) {
			throw Error(
				`\`${name}\`'s arg \`${field.name}\` has aliases, which the grants table doesn't record`
			);
		}
		if (unwrap_schema(field.schema).kind !== 'boolean') {
			record[field.name] = null;
		} else if (field.has_default && typeof field.default === 'boolean') {
			record[field.name] = field.default;
		} else {
			throw Error(
				`\`${name}\`'s boolean arg \`${field.name}\` has no default the grants table can record`
			);
		}
	}
	return record;
};

/**
 * Renders the CLI's own grants and each builtin's, `null` for one that declares none,
 * as JSON for gro to read natively before any JS runs, the same data as
 * `GRO_CLI_GRANTS` and `GRO_BUILTIN_TASK_GRANTS` in the same order, the builtins sorted by name,
 * each builtin's args (`to_args_record`), and each builtin's summary,
 * as `GRO_BUILTIN_TASK_SUMMARIES` holds it, which gro lists the builtins by,
 * and the program needs (`program_needs`).
 */
const render_grants_json = (entries: Array<BuiltinTaskEntry>, origin_path: string): string => {
	const builtins: Record<string, BuiltinTaskGrants | null> = {};
	const args: Record<string, Record<string, boolean | null> | null> = {};
	const summaries: Record<string, string> = {};
	for (const { name, grants, Args, summary } of entries) {
		builtins[name] = grants;
		args[name] = to_args_record(name, Args);
		summaries[name] = summary;
	}
	const table = {
		description:
			`The grants of the CLI's own steps before any task, and of each builtin task by name, ` +
			`\`null\` for one that declares none, as \`GRO_CLI_GRANTS\` and \`GRO_BUILTIN_TASK_GRANTS\` ` +
			`hold them, for gro to read before any JS runs, the args each builtin's \`Args\` holds, ` +
			`a boolean's default or \`null\` for any other arg, \`null\` for a builtin with no \`Args\`, ` +
			`each builtin's summary, as \`GRO_BUILTIN_TASK_SUMMARIES\` holds it, which gro lists the builtins by, ` +
			`and what each program gro may start needs from outside the project, by program, which gro alone reads. ` +
			`Generated by ${origin_path}, never edited by hand.`,
		cli: cli_grants,
		builtins,
		args,
		summaries,
		program_needs
	};
	return JSON.stringify(table, null, '\t') + '\n';
};

/**
 * Writes `GroBuiltinTasks`, the builtin summaries and grants, the CLI's own grants,
 * and the literal import of each builtin, from Gro's own tasks,
 * and the grants and summaries again as JSON in `src/builtin_grants.json`.
 *
 * @nodocs
 */
export const gen: Gen = {
	generate: async ({ origin_id, origin_path }) => {
		// it removes nothing, so it has no `HOME` to protect
		const fs_paths = create_fs_paths(fs, { cwd: cwd(), home: undefined });
		// Gro's `src/lib/`, this genfile's own directory
		const opened = await fs_paths.open_dir_path(posix_dirname(origin_id));
		if (!opened) throw Error(`no directory at ${posix_dirname(origin_id)}`);
		const src_lib = opened.readonly();
		const entries = await task_registry_find_builtins(
			src_lib,
			import_module_node,
			fs_paths.project.path
		);
		const dir = posix_dirname(origin_id);
		return [
			task_registry_render_builtins(entries, cli_grants, dir, origin_path),
			{
				filename: 'gro_builtin_task_imports.ts',
				content: task_registry_render_builtin_imports(entries, dir, origin_path)
			},
			{ filename: '../builtin_grants.json', content: render_grants_json(entries, origin_path) }
		];
	},
	inputs: { patterns: ['*.task.ts'] }
};
