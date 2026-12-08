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
 * export them, and the values gro read natively, written into the entry's text.
 * It mixes data with capabilities on purpose, as `GroMainDeps` does: the entry builds the
 * whole set for one run, and splitting it would add a parameter and separate nothing.
 */
export interface BinaryMainDeps {
	/**
	 * The CLI args after the binary's own path, its grant flags already split off,
	 * the args host module's `args`.
	 */
	readonly args: ReadonlyArray<string>;
	/**
	 * The fs host module's root, the project its `project`.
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
	 * `HOME`, which gro reads and the `FsPaths` refuse to remove, absent when it's unset.
	 */
	readonly home: string | undefined;
	/**
	 * `PUBLIC_LOG_LEVEL` as gro read it, unparsed, the CLI's `log_level`, absent when it's unset.
	 */
	readonly log_level: string | undefined;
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
	 * The command that runs the command line on the project's Node gro, which such a refusal tells
	 * a user to run: its program, `node_modules/.bin/gro` for the Gro the project installed or
	 * `./dist/gro.js` in Gro's own checkout, and each arg, quoted and escaped by gro as its own
	 * messages spell a command, so this module spells nothing; `null` when the project has none.
	 */
	readonly node_command: string | null;
	/**
	 * Where the run's box gives Vitest its module cache, an absolute path in Vitest's own tool
	 * directory, `null` when Vitest's box is wider than the grants table's or the run made no
	 * such directory, the platform's `vitest_module_cache`.
	 */
	readonly vitest_module_cache: string | null;
	/**
	 * Whether gro diffed the policy file on the run's thread before the entry ran, as the run's
	 * plan says, the platform's `diffs_policy`: `gro check` unless `--no-policy_diff`.
	 */
	readonly diffs_policy: boolean;
	/**
	 * The project task `gro.policy.json` lists that the command runs, its entry's key and the
	 * builtins it lists, or `null` for any other command, the platform's `listed_task`.
	 */
	readonly listed_task: { entry: string; invokes: ReadonlyArray<string> } | null;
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
 * @throws only when reading what `gro_main` threw throws, as from an `exit_code` getter that throws,
 * which leaves the entry's rejection to fail the run
 */
export const binary_main = async (deps: BinaryMainDeps): Promise<void> => {
	const { args, fs, env, spawn, stdout, stderr, import_url } = deps;
	// a binding the task's code can't reach decides whether the run fails here; the lines, each once in the
	// order the refusals came, are what a patched `Set.prototype` could hide
	let failed = false;
	const failures: Set<string> = new Set();
	const fail = (line: string): void => {
		failed = true;
		failures.add(line);
	};
	const listed = deps.listed_task;
	const listed_task: ListedTask | null =
		listed === null
			? null
			: {
					entry: listed.entry,
					invokes: listed.invokes,
					node_command: deps.node_command,
					refuse: () => fail(to_unlisted_invoke_fails(listed.entry))
				};
	try {
		await gro_main({
			args,
			fs_paths: create_fs_paths(fs, { cwd: deps.cwd(), home: deps.home }),
			host_root: { env, spawn, stdout, stderr },
			import_module: (id) => import_url(to_file_url(id)),
			log_level: deps.log_level,
			platform: create_binary_platform(
				deps.version,
				deps.cli_name,
				deps.command_line,
				deps.node_command,
				deps.vitest_module_cache,
				deps.diffs_policy,
				listed_task,
				fail
			)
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
 * as gro spelled it, each refusal handed to `fail` so the run fails even when the code catches it,
 * a guardrail against code written for Node that would otherwise run less without saying so.
 * @param version - gro's version
 * @param cli_name - the name gro prints
 * @param command_line - the command line as the refusals name it
 * @param node_command - the command that runs it on the project's Node gro, `null` when it has none
 * @param vitest_module_cache - where the run's box gives Vitest its module cache, if anywhere
 * @param diffs_policy - whether gro diffed the policy file before the entry ran
 * @param listed_task - the project task the policy file lists that the command runs, if any
 * @param fail - records the line that fails the run after a refusal its code caught
 */
const create_binary_platform = (
	version: string,
	cli_name: string,
	command_line: string,
	node_command: string | null,
	vitest_module_cache: string | null,
	diffs_policy: boolean,
	listed_task: ListedTask | null,
	fail: (line: string) => void
): GroPlatform => {
	// the next step, which both the refusal and the line that fails the run end with
	const node_run =
		node_command === null
			? ', and this project installs none: npm i -D @fuzdev/gro'
			: `: run \`${node_command}\``;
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
		gro: { version, dir: null },
		cli_name,
		vitest_module_cache,
		diffs_policy,
		listed_task
	};
};
