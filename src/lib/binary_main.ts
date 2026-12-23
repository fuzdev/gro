/**
 * The body of gro's CLI root, as `invoke.ts` is the Node gro's: made for the entry the
 * binary generates for a command to call with the host modules every command's run grants.
 *
 * Such an entry imports those rows and this module and makes one call. This module is Gro's
 * embedded code, whose origin holds no grant, so it imports no granted host module itself:
 * it builds the `FsPaths`, the project loader, and gro's `GroPlatform` from what the entry
 * hands it, runs `gro_main`, and reports what that throws with `log_cli_error`, setting the
 * exit code from `to_exit_code` rather than exiting, so the run ends on its own, leaving the
 * binary to print its own report after. It fails the run too, caught or not, when code asked
 * for what only the Node gro has (the Svelte config or the module graph), and, for a project
 * task the policy file lists, when the task's run invoked a builtin its entry doesn't list.
 * Code that catches such a refusal and then calls `exit` ends the run first, with its own code.
 *
 * @module
 */

import { gro_main, log_cli_error, to_exit_code } from './gro_main.ts';
import { create_fs_paths } from './fs_paths.ts';
import { TaskError } from './task_error.ts';
import type { Env } from './env.ts';
import type { Fs } from './fs.ts';
import type { Spawn } from './spawn.ts';
import type { ProcessOutput } from './stdout.ts';
import type { GroPlatform, ListedTask } from './invoke_task.ts';
import type { ModuleGraph } from './module_graph.ts';
import { to_file_url } from '@fuzdev/fuz_util/path.ts';
import { Logger } from '@fuzdev/fuz_util/log.ts';
import { st } from '@fuzdev/fuz_util/print.ts';

/**
 * What gro's generated entry hands `binary_main`: the host modules it imported, as they
 * export them, and the run's `plan`, the values gro read or decided natively, written into
 * the entry's text as JSON.
 */
export interface BinaryMainDeps {
	/**
	 * The CLI args after the binary's own path, its grant flags already split off into the plan's
	 * `grant_flags`, the args host module's `args`.
	 */
	readonly args: ReadonlyArray<string>;
	/**
	 * The fs host module's `fs`, the project its `project`.
	 */
	readonly fs: Fs;
	/**
	 * The env host module's `env`.
	 */
	readonly env: Env;
	/**
	 * The spawn host module's `spawn`.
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
	/**
	 * The cwd host module's `cwd`, the working directory, which the `FsPaths` refuse to remove.
	 */
	readonly cwd: () => string;
	/**
	 * The exit host module's `set_exit_code`, which takes the code of a failed run.
	 */
	readonly set_exit_code: (code: number) => void;
	/**
	 * Imports a project module by its `file:` URL, `(url) => import(url)` in the entry, so the
	 * import resolves from the project's origin, where Gro's embedded code may import no file.
	 */
	readonly import_url: (url: string) => Promise<Record<string, any>>;
	/**
	 * What gro read and decided for the run.
	 */
	readonly plan: BinaryMainPlan;
}

/**
 * The values gro read or decided natively for one run of a command, which its entry hands
 * `binary_main` as one JSON value, each unset one `null`.
 */
export interface BinaryMainPlan {
	/**
	 * `HOME`, which gro reads and the `FsPaths` refuse to remove, `null` when it's unset.
	 */
	readonly home: string | null;
	/**
	 * `PUBLIC_LOG_LEVEL` as gro read it, unparsed, the CLI's `log_level`, `null` when it's unset.
	 */
	readonly log_level: string | null;
	/**
	 * The binary's version, every task's context's `gro.version`.
	 */
	readonly version: string;
	/**
	 * The binary's name, which its builtins' listing tells a user to type.
	 */
	readonly cli_name: string;
	/**
	 * The command line as a refusal of what only the Node gro has names it, gro's name and
	 * its command word, spelled and escaped by gro.
	 */
	readonly command_line: string;
	/**
	 * The grant flags gro split off the command line and enforces natively, as written, in order,
	 * which `args` no longer holds, handed to `gro_main` for the hints that name the whole command.
	 */
	readonly grant_flags: ReadonlyArray<string>;
	/**
	 * The command that runs the command line on the project's Node gro, which such a refusal tells
	 * a user to run: its program, `node_modules/.bin/gro` for the Gro the project installed or
	 * `./dist/gro.js` in Gro's own checkout, and each arg, quoted and escaped by gro as its own
	 * messages spell a command, so this module spells nothing; `null` when the project has none.
	 */
	readonly node_command: string | null;
	/**
	 * Where the run's box gives Vitest its module cache, an absolute path in Vitest's own tool
	 * directory, `null` when Vitest's box is wider than the grants table's or the run made no
	 * such directory, the command plan's `vitest_module_cache`.
	 */
	readonly vitest_module_cache: string | null;
	/**
	 * Whether gro diffed the policy file on the run's thread before the entry ran, the command
	 * plan's `diffs_policy`: `gro check` unless `--no-policy_diff`.
	 */
	readonly diffs_policy: boolean;
	/**
	 * The project task `gro.policy.json` lists that the command runs, its entry's key and the
	 * builtins it lists, or `null` for any other command, the command plan's `listed_task`.
	 */
	readonly listed_task: { readonly entry: string; readonly invokes: ReadonlyArray<string> } | null;
}

/**
 * The line that fails a run whose listed task `entry` refused an invoke its entry doesn't list,
 * printed when the task caught the refusal, the key quoted as the policy file's texts quote it.
 */
const to_unlisted_invoke_fails = (entry: string): string =>
	`an invoke gro.policy.json's tasks[${JSON.stringify(entry)}].invokes doesn't list ` +
	'fails the run, whether or not the task caught it';

/**
 * The line that fails a run whose code asked for `what`, which only the Node gro has,
 * printed when the code caught the refusal, ending with `node_run`, the refusal's next step.
 */
const to_node_only_fails = (what: string, node_run: string): string =>
	`a refusal of ${what}, which only the Node gro has, fails the run, whether or not the code caught it${node_run}`;

/**
 * Runs the Gro CLI on `deps.args` with what gro's entry hands it, reporting a failure
 * and setting the exit code from it, or to 1, printing why, when it succeeded after a refusal
 * its code caught: of what only the Node gro has, or of a listed task's unlisted invoke.
 * Code that calls `exit` ends the run before either.
 * @throws only when reading what `gro_main` threw throws, as from an `exit_code` getter that throws,
 * which leaves the entry's rejection to fail the run
 */
export const binary_main = async (deps: BinaryMainDeps): Promise<void> => {
	const { args, fs, env, spawn, stdout, stderr, import_url, plan } = deps;
	// a binding the task's code can't reach decides whether the run fails here; the lines, each once in the
	// order the refusals came, are what a patched `Set.prototype` could hide
	let failed = false;
	const failures: Set<string> = new Set();
	const fail = (line: string): void => {
		failed = true;
		failures.add(line);
	};
	const listed = plan.listed_task;
	const listed_task: ListedTask | null =
		listed === null
			? null
			: {
					entry: listed.entry,
					invokes: listed.invokes,
					node_command: plan.node_command,
					refuse: () => fail(to_unlisted_invoke_fails(listed.entry))
				};
	try {
		await gro_main({
			args,
			grant_flags: plan.grant_flags,
			fs_paths: create_fs_paths(fs, { cwd: deps.cwd(), home: plan.home ?? undefined }),
			import_module: (id) => import_url(to_file_url(id)),
			env,
			spawn,
			stdout,
			stderr,
			log_level: plan.log_level ?? undefined,
			platform: create_binary_platform(plan, fail),
			plan: {
				vitest_module_cache: plan.vitest_module_cache,
				diffs_policy: plan.diffs_policy,
				listed_task
			}
		});
	} catch (error) {
		log_cli_error(error, 'gro');
		deps.set_exit_code(to_exit_code(error));
		return;
	}
	if (failed) {
		deps.set_exit_code(1);
		const log = new Logger('gro');
		for (const line of failures) log.error(st('red', line));
	}
};

/**
 * gro's platform: the running Gro has no package directory, and the module graph and the
 * Svelte config, read through Node's machinery, refuse naming the command and its Node run, each
 * as gro spelled it, or for a task the policy file lists, its entry to drop so `gro task` falls
 * back to the Node gro, each refusal handed to `fail` so the run fails when the code catches it
 * (`binary_main`), a guardrail against code written for Node that would otherwise run less without
 * saying so.
 * @param plan - the run's plan, as gro's entry handed it
 * @param fail - records the line that fails the run after a refusal its code caught
 */
const create_binary_platform = (
	plan: BinaryMainPlan,
	fail: (line: string) => void
): GroPlatform => {
	const { node_command, command_line, listed_task, cli_name } = plan;
	// the next step, which both the refusal and the line that fails the run end with: a listed
	// task run by hand on the Node gro would run on gro again the next time
	const node_run =
		node_command === null
			? ', and this project installs none: npm i -D @fuzdev/gro'
			: listed_task === null
				? `: run \`${node_command}\``
				: `; run it on the Node gro, by dropping ${listed_task.entry} from gro.policy.json's tasks, ` +
					`so ${cli_name} task falls back to it`;
	const refuse = (what: string): Promise<never> => {
		fail(to_node_only_fails(what, node_run));
		return Promise.reject(
			new TaskError(`\`${command_line}\` needs ${what}, which only the Node gro has${node_run}`)
		);
	};
	const graph: ModuleGraph = {
		modules: () => refuse('the module graph'),
		dependents: () => refuse('the module graph'),
		watch: () => refuse('the module graph'),
		// it never loads, so it closes without loading
		close: () => Promise.resolve()
	};
	return {
		create_module_graph: () => graph,
		load_svelte_config: () => refuse('the Svelte config'),
		gro: { version: plan.version, dir: null },
		cli_name: plan.cli_name
	};
};
