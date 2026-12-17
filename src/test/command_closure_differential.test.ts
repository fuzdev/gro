import { test, assert, vi, beforeAll, afterAll } from 'vitest';
import { configure_log_colors, configure_log_level } from '@fuzdev/fuz_util/log.ts';
import { configure_print_colors } from '@fuzdev/fuz_util/print.ts';
import type { Args } from '@fuzdev/fuz_util/args.ts';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { gro_main, type GroMainDeps } from '#lib/gro_main.ts';
import { GRO_BUILTIN_TASK_GRANTS } from '#lib/gro_builtin_tasks.ts';
import { GRO_BUILTIN_TASK_IMPORTS } from '#lib/gro_builtin_task_imports.ts';
import type { BuiltinTaskGrants } from '#lib/builtin_host.ts';
import { import_module_node } from '#lib/internal/node_import_module.ts';
import { NODE_COMMAND_PLAN } from '#lib/internal/node_platform.ts';
import type { ImportModule } from '#lib/modules.ts';
import { to_grant_flags, to_task_args } from '#lib/task_args.ts';
import type { TaskContext } from '#lib/task.ts';
import { is_reported_error, is_task_error } from '#lib/task_error.ts';
import { create_project_fs_paths } from './fs_test_helpers.ts';
import { create_test_platform, create_throwing_handles, paths } from './test_helpers.ts';

/*

Holds the closure fixture's reference (`command_closure_fixture.gen.ts`) to the Node gro itself:
each line the fixture enumerates and each of its cases runs through the real `gro_main`, with every
builtin's `run` replaced by a recorder, so what refuses a line, prints help, or runs a builtin,
and with what parsed args, is Node's own `invoke_cli`, `invoke_task`, and `run_task`.
A recorder invokes each builtin its grants' `invokes` name, `run_task`'s guard refusing one marked
`when` unless its parsed args hold `true` for it, and one marked `check` with `{check: true}`,
as the bodies pass it, so a forwarded section reaches the invoked builtin as on Node.
What it compares, per line: refused, help or a listing, or a run; for a run, the builtins
it reaches, each in check mode or not, the `fallback`, and `check_turned_off`.
The grants' union is the table's for those builtins, which the Rust test holds, so it isn't read here.
The Rust test holds the native closure to the reference, and this holds the reference to Node,
so a change to the CLI's orchestration that both shared would pass the one and fail here.
It doesn't hold the bodies' own conditions for an invoke, which the guard bounds,
nor the args a body passes, beyond the `check` mark.

Two answers are the filesystem's, not the command line's, and the reference reads no filesystem:
Node refuses to list a path that names no directory, so the project holds a directory for each
the lines list (`LISTED_DIRS`), and a project task's `--help` prints the task's help,
where the reference holds the task's fallback, so a project task line whose args ask for help
is expected to print it.

The builtins' bodies never run: the recorders replace each before any line runs, checked first.
The handles, throwing on use but for `env`'s narrowing and the output streams, and the temp project
bound only a builtin with grants, whose body takes its `host`. A builtin with none, `publish` and
`deploy` among them, keeps its body in `internal/<name>_task_run.ts`, which imports the host modules
and opens the working directory, Gro's checkout, so each such module is mocked to throw as it loads,
and a swap that missed one fails the line rather than running it.

*/

vi.mock('#lib/internal/build_task_run.ts', () => {
	throw Error('the body of `build` loaded');
});
vi.mock('#lib/internal/changeset_task_run.ts', () => {
	throw Error('the body of `changeset` loaded');
});
vi.mock('#lib/internal/commit_task_run.ts', () => {
	throw Error('the body of `commit` loaded');
});
vi.mock('#lib/internal/deploy_task_run.ts', () => {
	throw Error('the body of `deploy` loaded');
});
vi.mock('#lib/internal/dev_task_run.ts', () => {
	throw Error('the body of `dev` loaded');
});
vi.mock('#lib/internal/publish_task_run.ts', () => {
	throw Error('the body of `publish` loaded');
});
vi.mock('#lib/internal/reinstall_task_run.ts', () => {
	throw Error('the body of `reinstall` loaded');
});
vi.mock('#lib/internal/run_task_run.ts', () => {
	throw Error('the body of `run` loaded');
});
vi.mock('#lib/internal/upgrade_task_run.ts', () => {
	throw Error('the body of `upgrade` loaded');
});

vi.setConfig({ testTimeout: 120_000 });

const FIXTURE = join(paths.root, 'crates/gro_cli/tests/fixtures/verb/command_closure.json');

/**
 * The paths `gro task <path>` lines list, each a directory in the project, as the reference holds.
 */
const LISTED_DIRS = ['check', 'task', 'nope'];

/**
 * The project task the lines name.
 */
const PROJECT_TASK = 'src/lib/x.task.ts';

interface ReferenceOutcome {
	outcome: 'runs' | 'help' | 'refused';
	refused?: string;
	builtins?: Array<{ name: string; check: boolean }>;
	fallback?: Array<{ kind: string; builtin?: string }>;
	check_turned_off?: Array<string>;
}

interface Fixture {
	outcomes: Array<ReferenceOutcome & { key: string }>;
	enumerated: Array<{ tokens: Array<string>; after: Record<string, string> }>;
	cases: Array<ReferenceOutcome & { name: string; argv: Array<string> }>;
}

/**
 * Each line the fixture holds, its args space-separated, with the reference's outcome.
 */
const to_lines = (fixture: Fixture): Map<string, ReferenceOutcome> => {
	const by_key = new Map(fixture.outcomes.map((outcome) => [outcome.key, outcome]));
	const lines: Map<string, ReferenceOutcome> = new Map();
	for (const { tokens, after } of fixture.enumerated) {
		for (const [stem, keys] of Object.entries(after)) {
			// each key is one code unit, the fixture's keys all in the Basic Multilingual Plane
			assert.strictEqual(keys.length, tokens.length, stem);
			tokens.forEach((token, i) => {
				const key = keys[i]!;
				const outcome = by_key.get(key);
				assert.ok(outcome, key);
				lines.set(stem ? `${stem} ${token}` : token, outcome);
			});
		}
	}
	for (const { argv, ...outcome } of fixture.cases) lines.set(argv.join(' '), outcome);
	return lines;
};

const CHECK_CAPABLE: Set<string> = new Set(
	Object.values(GRO_BUILTIN_TASK_GRANTS).flatMap((grants: BuiltinTaskGrants | null) =>
		Object.entries(grants?.invokes ?? {})
			.filter(([, invoke]) => invoke.check === true)
			.map(([name]) => name)
	)
);

const is_on = (args: Args, name: string): boolean =>
	Object.hasOwn(args, name) && args[name] === true;

/**
 * What one line's run reached.
 */
interface Walk {
	/**
	 * Each builtin run, the first the command, with its parsed args.
	 */
	ran: Array<{ name: string; args: Args }>;
	/**
	 * Each builtin the command reaches, by name and check mode, run or refused.
	 */
	reached: Set<string>;
	check_turned_off: Set<string>;
	project_task_ran: boolean;
}

let walk: Walk;

/**
 * The check mode and mark of the invoke a recorder makes next, `null` for the command.
 */
let next_invoke: { check: boolean; marked: boolean } | null = null;

const to_reached_key = (name: string, check: boolean): string => `${name}:${check}`;

const create_recorder =
	(name: string) =>
	async (ctx: TaskContext<Args>): Promise<void> => {
		const invoke = next_invoke;
		next_invoke = null;
		const args = ctx.task_args;
		walk.ran.push({ name, args });
		const check = invoke ? invoke.check : CHECK_CAPABLE.has(name) && is_on(args, 'check');
		if (!invoke) walk.reached.add(to_reached_key(name, check));
		if (invoke?.marked && args.check !== true) walk.check_turned_off.add(name);
		const grants = GRO_BUILTIN_TASK_GRANTS[name as keyof typeof GRO_BUILTIN_TASK_GRANTS];
		for (const [invoked, { check: marked }] of Object.entries(grants?.invokes ?? {})) {
			const invoked_check = check || marked === true;
			const key = to_reached_key(invoked, invoked_check);
			if (walk.reached.has(key)) continue;
			walk.reached.add(key);
			next_invoke = { check: invoked_check, marked: marked === true };
			try {
				await ctx.invoke_task(invoked as never, marked ? { check: true } : {});
			} catch (error) {
				// `run_task`'s guard refused an invoke marked `when` with its arg off, so it's not reached
				if (is_task_error(error)) walk.reached.delete(key);
				// or Node refused the invoked builtin, its forwarded section or its args, once reached
				else if (!is_reported_error(error)) throw error;
			} finally {
				next_invoke = null;
			}
		}
	};

let project_dir: string;
let deps: Omit<GroMainDeps, 'args'>;

beforeAll(async () => {
	for (const [name, import_task] of Object.entries(GRO_BUILTIN_TASK_IMPORTS)) {
		const { task } = await import_task();
		vi.spyOn(task, 'run').mockImplementation(create_recorder(name));
	}
	// the module `load_builtin_task` imports is the one replaced, so no body runs
	for (const [name, import_task] of Object.entries(GRO_BUILTIN_TASK_IMPORTS)) {
		const { task } = await import_task();
		assert.ok(vi.isMockFunction(task.run), name);
	}
	project_dir = mkdtempSync(join(tmpdir(), 'command_closure_differential_'));
	writeFileSync(join(project_dir, 'package.json'), '{"name": "x", "type": "module"}');
	mkdirSync(join(project_dir, 'src/lib'), { recursive: true });
	writeFileSync(join(project_dir, PROJECT_TASK), 'export const task = {run: () => {}};\n');
	for (const dir of LISTED_DIRS) mkdirSync(join(project_dir, dir));
	const project_task_id = join(project_dir, PROJECT_TASK);
	const import_module: ImportModule = (id) =>
		id === project_task_id
			? Promise.resolve({
					task: {
						run: () => {
							walk.project_task_ran = true;
						}
					}
				})
			: import_module_node(id);
	const { env, spawn } = create_throwing_handles();
	const output = { colors: false, write: () => Promise.resolve(true) } as never;
	deps = {
		grant_flags: null,
		fs_paths: await create_project_fs_paths(project_dir),
		import_module,
		// a builtin's host narrows the env by its grants as it starts, and nothing reads it
		env: { narrow: () => env } as never,
		spawn,
		stdout: output,
		stderr: output,
		platform: create_test_platform(),
		plan: NODE_COMMAND_PLAN,
		log_level: 'off'
	};
});

afterAll(() => {
	vi.restoreAllMocks();
	// `gro_main` configures fuz_util's defaults for the whole worker
	configure_log_colors(null);
	configure_print_colors(null);
	configure_log_level('off');
	if (project_dir) rmSync(project_dir, { recursive: true });
});

/**
 * What Node does with `argv`: `refused` when it throws having run nothing, `quiet` when it
 * runs nothing and prints help or a listing, or the walk of what it ran.
 */
const run_node = async (argv: Array<string>): Promise<'refused' | 'quiet' | Walk> => {
	walk = { ran: [], reached: new Set(), check_turned_off: new Set(), project_task_ran: false };
	next_invoke = null;
	let thrown = false;
	try {
		await gro_main({ ...deps, args: argv });
	} catch (error) {
		if (!is_reported_error(error)) throw error;
		thrown = true;
	}
	if (walk.ran.length === 0 && !walk.project_task_ran) return thrown ? 'refused' : 'quiet';
	assert.ok(!thrown, `${argv.join(' ')}: it ran, then threw`);
	return walk;
};

/**
 * The closure Node's walk reaches, in the reference's order.
 */
const to_node_closure = ({
	ran,
	reached,
	check_turned_off
}: Walk): Required<Pick<ReferenceOutcome, 'builtins' | 'fallback' | 'check_turned_off'>> => {
	const builtins = [...reached]
		.map((key) => {
			const [name, check] = key.split(':');
			return { name: name!, check: check === 'true' };
		})
		.sort((a, b) => compare(a.name, b.name) || Number(a.check) - Number(b.check));
	const names = [...new Set(builtins.map(({ name }) => name))];
	const grants_of = (name: string): BuiltinTaskGrants | null =>
		GRO_BUILTIN_TASK_GRANTS[name as keyof typeof GRO_BUILTIN_TASK_GRANTS];
	const fallback: Array<{ kind: string; builtin?: string }> = names
		.filter((name) => grants_of(name) === null)
		.map((builtin) => ({ kind: 'ungranted', builtin }));
	if (
		is_on(ran[0]!.args, 'install') &&
		names.some((name) => Object.hasOwn(grants_of(name)?.programs ?? {}, 'npm_cli'))
	) {
		fallback.push({ kind: 'install' });
	}
	return {
		builtins,
		fallback: fallback.sort((a, b) => compare(JSON.stringify(a), JSON.stringify(b))),
		check_turned_off: [...check_turned_off].sort()
	};
};

// by code unit, as the reference orders
const compare = (a: string, b: string): number => (a < b ? -1 : a > b ? 1 : 0);

/**
 * Whether a project task line asks the task for its help, which the reference doesn't read.
 */
const asks_project_task_help = (argv: Array<string>): boolean =>
	to_task_args(to_grant_flags(argv).cli_args).args.help === true;

test("each line the closure fixture holds is the Node gro's", async () => {
	const lines = to_lines(JSON.parse(readFileSync(FIXTURE, 'utf8')));
	const differing: Array<string> = [];
	for (const [line, reference] of lines) {
		const argv = line ? line.split(' ') : [];
		const node = await run_node(argv);
		const differ = (detail: string): void => {
			differing.push(`${line || '(none)'}: ${detail}`);
		};
		if (reference.outcome === 'refused') {
			if (node !== 'refused') differ(`refused (${reference.refused}) by the reference`);
			continue;
		}
		if (reference.outcome === 'help') {
			if (node !== 'quiet') differ('help by the reference');
			continue;
		}
		const { builtins = [], fallback = [], check_turned_off = [] } = reference;
		if (builtins.length === 0) {
			if (!fallback.some(({ kind }) => kind === 'project_task')) {
				if (node !== 'quiet') differ('a listing by the reference');
			} else if (asks_project_task_help(argv)) {
				if (node !== 'quiet') differ("the project task's help");
			} else if (typeof node !== 'object' || !node.project_task_ran) {
				differ('a project task by the reference');
			}
			continue;
		}
		if (typeof node !== 'object' || node.ran.length === 0) {
			differ(
				`runs by the reference, ${typeof node === 'object' ? 'a project task' : node} on Node`
			);
			continue;
		}
		const actual = to_node_closure(node);
		const expected = { builtins, fallback, check_turned_off };
		if (JSON.stringify(actual) !== JSON.stringify(expected)) {
			differ(`the reference's ${JSON.stringify(expected)}, Node's ${JSON.stringify(actual)}`);
		}
	}
	assert.deepEqual(differing.slice(0, 20), [], `${differing.length} of ${lines.size} lines`);
});
