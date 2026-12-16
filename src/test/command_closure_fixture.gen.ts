import { args_parse, type Args } from '@fuzdev/fuz_util/args.ts';
import type { Schema } from '@fuzdev/fuz_schema/schema.ts';

import type { Gen } from '#lib/gen.ts';
import type { BuiltinProgramGrant, BuiltinTaskGrants } from '#lib/builtin_host.ts';
import { fs } from '#lib/fs.ts';
import { create_fs_paths, type FsPaths } from '#lib/fs_paths.ts';
import { cli_grants } from '#lib/gro_builtin_tasks.gen.ts';
import { task_registry_find_builtins } from '#lib/task_registry.ts';
import { import_module_node } from '#lib/internal/node_import_module.ts';
import { posix_dirname, posix_join } from '@fuzdev/fuz_util/path.ts';
import { to_grant_flags, to_raw_rest_args, to_task_args } from '#lib/task_args.ts';
import {
	merge_forwarded_args,
	to_forwarded_args,
	to_forwarded_args_by_command
} from '#lib/forwarded_args.ts';
import { is_task_path, TASK_VERB, to_task_command } from '#lib/task.ts';
import { is_task_error } from '#lib/task_error.ts';

/*

Writes the fixture gro's closure of a command is held to: for each case's CLI args,
the builtins the command runs, the union of their grants and the CLI's own row,
and why the command can't run on gro, if it can't.
The closure is computed here, a reference with no consumer on Node, by the rules each step of
the Node gro follows, and the results are written for the native closure's test to read,
never edited by hand, `gro gen --check` failing when the table or a rule moves.
It reads the table's sources, the builtin task modules and the CLI's row in the table's genfile,
not the generated table, which the same `gro gen` pass rewrites.

The rules, and where each comes from:

- The CLI's own row always, which `gro_main` cuts its host by before it parses the args.
- The command is the builtin `invoke_cli` invokes by name, after `to_grant_flags` and `to_task_args`;
  with none, the listing and `--version` hold only the CLI's row, as does `gro task`'s listing.
  `gro task <path>` runs a project task, whose grants no table holds.
- The command's args are what `run_task` validates: its direct args, the last `-- gro <name>`
  section's merged over them (`invoke_task`), parsed by the builtin's `Args` (`args_parse`),
  so `--no-build` after `--build` unsets it, as on Node.
- Each builtin's `invokes` joins the closure transitively. An invoke marked `when` joins only when
  the invoking builtin's parsed args hold `true` for it, `run_task`'s guard of the invoke;
  the args a builtin passes another are its code, so only the command's are read,
  and a `when` on a builtin another invokes throws here, as no args say whether it's set.
- An invoke marked `check` drops the writes to the project of the invoked builtin's grants,
  and of the builtins it invokes in turn (`BuiltinInvokeGrant`'s `check`); a builtin reached
  both ways is held both ways. The mark holds whatever the CLI forwards: on Node a section like
  `-- gro gen --no-check` reaches the invoked builtin, merged over the args its invoker passes,
  and runs it in write mode, a write the closure doesn't hold: the closure names each such builtin
  in `check_turned_off`, and gro refuses the command line before anything runs.
- The command runs in check mode too, its own writes and its invokes' dropped the same way,
  when its parsed args hold `true` for `check` and the table marks it check-capable,
  some builtin's invoke of it marked `check`: `gen --check` and `format --check` write
  nothing on Node, so the closure holds no write for them.
- A builtin with no grants anywhere in the closure, `null` in the table, means the command runs
  on the Node gro: nothing says what it reaches.
- `install` set in the command's args, with a builtin in the closure granting the `npm_cli`
  role, means the same: the install needs the network. `sync` runs `npm install` only under its
  `install` arg, and `check` passes its own `install` to the `sync` it invokes.
- No closure's programs hold the `npm_cli` role: installing is no grant inside a run, so a
  command that doesn't install starts no npm, and one that does runs on the Node gro.
- A command line Node refuses or answers with help before any builtin runs has no closure:
  `help` for a `--help` in the command's args, which prints its help, and `refused` naming why,
  for args the CLI refuses (`to_task_args`), a forwarded section that's malformed or asks for
  help (`invoke_task`), args the builtin's `Args` refuse (`run_task`), and a command that names
  no builtin (`invoke_cli`).

The command lines are enumerated, not picked: for each builtin, every line of its own conditional args
and the tokens every command reads alike, up to a length (`to_spaces`), and every short line
that names the command oddly (`NAMING`). Each distinct outcome is written once, with the first line
that reaches it, and each line as one character naming its outcome, so a change to a rule shows
as the lines it moves. A case in `CASES` is a line the enumeration is too short to reach,
or has no token for, and one it does reach is refused here.

`fallback` is the closure's verdict alone. Whether a command runs on the Node gro by policy,
like `clean`, or because the project's installed Gro is another version, is gro's table,
not a rule here.

*/

interface ClosureCase {
	name: string;
	argv: Array<string>;
}

/**
 * Lines the enumeration doesn't reach.
 */
const CASES: Array<ClosureCase> = [
	{ name: 'listing', argv: [] },
	{
		name: 'check_forwarded_last_section_no_build',
		argv: ['check', '--', 'gro', 'check', '--build', '--', 'gro', 'check', '--no-build']
	},
	{
		name: 'check_forwarded_last_section_build',
		argv: ['check', '--', 'gro', 'check', '--no-build', '--', 'gro', 'check', '--build']
	},
	{ name: 'check_forwarded_gen_valued', argv: ['check', '--', 'gro', 'gen', '--check=1'] },
	{
		name: 'check_no_gen_forwarded_gen_write',
		argv: ['check', '--no-gen', '--', 'gro', 'gen', '--no-check']
	},
	{
		name: 'check_invalid_forwarded_gen_write',
		argv: ['check', '--no-no-gen=x', '--', 'gro', 'gen', '--no-check']
	},
	{
		name: 'check_forwarded_positional_forwarded_gen_write',
		argv: ['check', '--', 'gro', 'check', 'extra', '--', 'gro', 'gen', '--no-check']
	},
	{ name: 'check_test_false', argv: ['check', '--test=false'] },
	// a dual given beside its base key, the later of the two deciding
	{ name: 'check_test_then_no_no_test', argv: ['check', '--test', '--no-no-test'] },
	{ name: 'check_no_test_then_no_no_test', argv: ['check', '--no-test', '--no-no-test'] },
	{ name: 'check_no_no_test_then_no_test', argv: ['check', '--no-no-test', '--no-test'] },
	{
		name: 'check_no_test_no_no_test_forwarded_no_test',
		argv: ['check', '--no-test', '--no-no-test', '--', 'gro', 'check', '--no-test']
	},
	{
		name: 'check_steps_off',
		argv: ['check', '--no-typecheck', '--no-test', '--no-gen', '--no-format']
	},
	{ name: 'check_forwarded_sync_install', argv: ['check', '--', 'gro', 'sync', '--install'] },
	{ name: 'check_grant_flags', argv: ['check', '--allow-read=.', '-A', '--build'] },
	{ name: 'check_workspace', argv: ['check', '--workspace'] },
	{ name: 'run', argv: ['run', 'x.ts'] },
	// a flag keyed `_` reaches the positionals that name the command
	{ name: 'underscore_spaced_command', argv: ['--_', 'check', '--install'] },
	{ name: 'underscore_forwarded_command', argv: ['check', '--', 'gro', '--_=check', '--build'] },
	{
		name: 'underscore_replaced_section',
		argv: ['check', '--', 'gro', '--no-_', 'check', '--build']
	}
];

/**
 * The command lines made of `prefix` and up to `length` of `tokens`, in every order, repeats included.
 * A token is one or more args, space-separated, so a forwarded section's start is one.
 */
interface ClosureSpace {
	prefix: string;
	tokens: Array<string>;
	length: number;
}

/**
 * The tokens every command reads alike: a positional, which is also the value of a flag before it,
 * an arg no builtin holds, help, a lone `--`, and a section forwarded to a tool and with none named.
 * Beside them go `--no-check` and a section forwarded to each check-capable builtin (`to_spaces`).
 */
const COMMON_TOKENS: Array<string> = [
	'x',
	'--nope',
	'--help',
	'-h',
	'--_',
	'--',
	'-- gro',
	'-- vitest'
];

/**
 * Lines that name the command other than by their first arg alone:
 * a flag before the name, which takes it as its value, and a flag keyed `_`, which reaches
 * the positionals, in a short group at either end.
 */
const NAMING: ClosureSpace = {
	prefix: '',
	tokens: [
		'check',
		'task',
		'nope',
		'src/lib/x.task.ts',
		'--build',
		'--no-build',
		'--version',
		'--help',
		'--_',
		'--no-_',
		'--_=check',
		'-_',
		'-_=check',
		'-x_',
		'-_x',
		'-',
		'--',
		'-- gro check'
	],
	length: 3
};

/**
 * The args of the builtin `name` that change its closure: each a `when` of its invokes reads,
 * `check` where it's check-capable, and `install`. Each is given with its kind:
 * `check` and `install` are each their own, and the rest are told apart by their default,
 * and by whether what they invoke is marked `check` and has grants.
 */
const to_conditional_args = (
	name: string,
	grants: BuiltinTaskGrants,
	table: ClosureTable
): Map<string, string> => {
	const Args = table.builtins.get(name)?.Args;
	// the parse gives each arg that has a default its default
	const parsed = Args && args_parse({}, Args);
	const defaults = parsed?.ok ? parsed.value : {};
	const kinds: Map<string, string> = new Map();
	if (is_check_capable(name, table)) kinds.set('check', 'check');
	if (Object.hasOwn(defaults, 'install')) kinds.set('install', 'install');
	for (const [invoked, { when, check }] of Object.entries(grants.invokes ?? {})) {
		if (when === undefined || kinds.has(when)) continue;
		const granted = table.builtins.get(invoked)?.grants !== null;
		kinds.set(when, `${defaults[when] === true}:${check === true}:${granted}`);
	}
	return new Map([...kinds].sort(([a], [b]) => compare(a, b)));
};

/**
 * The enumerated lines of the builtin `name`: every pair of tokens, over all its conditional args,
 * and where it has any, every three over the first of each kind, since args of one kind
 * change the closure by the same code. One with no grants runs on the Node gro whatever its args.
 */
const to_spaces = (name: string, table: ClosureTable): Array<ClosureSpace> => {
	const grants = table.builtins.get(name)?.grants;
	const kinds = grants ? to_conditional_args(name, grants, table) : new Map<string, string>();
	const check_capable = [...table.builtins.keys()].filter((n) => is_check_capable(n, table));
	const to_tokens = (args: Array<string>): Array<string> => [
		...new Set([
			...args.flatMap((arg) => [`--${arg}`, `--no-${arg}`]),
			// a dual's own negation and a boolean given a value, which read alike for every arg
			...args.slice(0, 1).flatMap((arg) => [`--no-no-${arg}`, `--${arg}=x`]),
			...COMMON_TOKENS,
			'--no-check',
			...check_capable.map((capable) => `-- gro ${capable}`),
			`-- gro ${name}`
		])
	];
	const all = [...kinds.keys()];
	const spaces = [{ prefix: name, tokens: to_tokens(all), length: grants ? 2 : 1 }];
	if (all.length > 0) {
		const firsts = all.filter((arg) => all.find((a) => kinds.get(a) === kinds.get(arg)) === arg);
		spaces.push({ prefix: name, tokens: to_tokens(firsts), length: 3 });
	}
	return spaces;
};

/**
 * Each line of `space` shorter than its full length, by its args, space-separated:
 * with each token after each, they're every line but the prefix alone.
 */
const to_stems = ({ prefix, tokens, length }: ClosureSpace): Array<string> => {
	const stems = [prefix];
	let last = stems.slice();
	for (let i = 1; i < length; i++) {
		last = last.flatMap((stem) => tokens.map((token) => to_line(stem, token)));
		stems.push(...last);
	}
	return stems;
};

const to_line = (stem: string, token: string): string => (stem ? `${stem} ${token}` : token);

const to_argv = (line: string): Array<string> => (line ? line.split(' ') : []);

/**
 * The characters that name the first outcomes: printable ASCII that JSON doesn't escape.
 */
const OUTCOME_KEYS =
	'abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789!#$%&()*+,-./:;<=>?@[]^_{|}~';

/**
 * The character that names the outcome at `index`, in the order lines reach them:
 * one from U+00C0 to U+024F, mostly accented letters, once `OUTCOME_KEYS` runs out.
 * An outcome gained or lost renames those after it, so a diff is read from `outcomes`.
 */
const to_outcome_key = (index: number): string => {
	const code = 0xc0 + index - OUTCOME_KEYS.length;
	if (code > 0x24f) throw Error('more distinct closures than characters to name them');
	return OUTCOME_KEYS[index] ?? String.fromCharCode(code);
};

/**
 * Why Node runs no builtin for a command line, refusing it before any runs.
 */
type Refused = 'task_args' | 'forwarded_args' | 'forwarded_help' | 'invalid_args' | 'not_a_builtin';

/**
 * Why a command can't run on gro.
 */
type Fallback =
	{ kind: 'ungranted'; builtin: string } | { kind: 'install' } | { kind: 'project_task' };

interface ClosureBuiltin {
	name: string;
	/**
	 * Whether the closure holds it in check mode, without its writes to the project.
	 */
	check: boolean;
}

interface ClosureProgram extends BuiltinProgramGrant {
	role: string;
}

interface Closure {
	outcome: 'runs';
	builtins: Array<ClosureBuiltin>;
	grants: {
		fs: { read: Array<string>; write: Array<string> };
		env: Array<string>;
		programs: Array<ClosureProgram>;
		project_modules: boolean;
		stdout: boolean;
		stderr: boolean;
	};
	fallback: Array<Fallback>;
	/**
	 * The builtins an invoke marked `check` runs that Node runs writing,
	 * a forwarded section's `check: false` merged over the invoke's `check: true`.
	 */
	check_turned_off: Array<string>;
}

/**
 * What Node does with a command line: runs the closure's builtins, prints a builtin's help,
 * or refuses it before any builtin runs.
 */
type Outcome = Closure | { outcome: 'help' } | { outcome: 'refused'; refused: Refused };

/**
 * The command's args as `invoke_task` and `run_task` read them, or why they run nothing.
 */
type CommandArgs =
	{ outcome: 'runs'; args: Args } | { outcome: 'help' } | { outcome: 'refused'; refused: Refused };

/**
 * A builtin as the closure reads it: its grants and the schema its args are parsed by.
 */
interface ClosureTableEntry {
	grants: BuiltinTaskGrants | null;
	Args: Schema<Args, Args> | undefined;
}

/**
 * The table's sources: the CLI's row and each builtin by name.
 */
interface ClosureTable {
	cli: BuiltinTaskGrants;
	builtins: Map<string, ClosureTableEntry>;
}

const sorted = (values: Iterable<string>): Array<string> => [...new Set(values)].sort();

// by code unit, as `sort` does with no compare, so no locale decides the order
const compare = (a: string, b: string): number => (a < b ? -1 : a > b ? 1 : 0);

/**
 * The parsed args of the builtin `name` run as the command, in the order `invoke_task`
 * and `run_task` read them: the forwarded section, refused when malformed or asking for help,
 * then the merged args' `--help`, then the builtin's `Args`.
 */
const to_command_args = async (
	name: string,
	{ Args }: ClosureTableEntry,
	args: Args,
	raw_rest_args: Array<string>,
	fs_paths: FsPaths
): Promise<CommandArgs> => {
	let forwarded: Args;
	try {
		forwarded = await to_forwarded_args(to_task_command(name), raw_rest_args, fs_paths);
	} catch (error) {
		if (!is_task_error(error)) throw error;
		return { outcome: 'refused', refused: 'forwarded_args' };
	}
	if (forwarded.help) return { outcome: 'refused', refused: 'forwarded_help' };
	const merged = merge_forwarded_args(args, forwarded);
	if (merged.help) return { outcome: 'help' };
	if (!Args) return { outcome: 'runs', args: merged };
	const parsed = args_parse(merged, Args);
	if (!parsed.ok) return { outcome: 'refused', refused: 'invalid_args' };
	return { outcome: 'runs', args: parsed.value };
};

/**
 * Whether the builtin `name` is check-capable: some builtin's invoke of it is marked `check`.
 */
const is_check_capable = (name: string, table: ClosureTable): boolean =>
	[...table.builtins.values()].some(
		({ grants }) => grants?.invokes?.[name as keyof typeof grants.invokes]?.check === true
	);

// the program's fields in one order, so two builtins granting it alike with their keys
// in different orders are held once
const to_program_key = ({
	role,
	name,
	local,
	pass_env,
	omit_env,
	env: values
}: ClosureProgram): string => JSON.stringify([role, name, local, pass_env, omit_env, values]);

/**
 * The closure of the command `argv`, the args after the CLI's own path.
 */
const to_closure = async (
	argv: Array<string>,
	table: ClosureTable,
	fs_paths: FsPaths
): Promise<Outcome> => {
	const builtins: Array<ClosureBuiltin> = [];
	const fallback: Array<Fallback> = [];
	const read: Array<string> = [];
	const write: Array<string> = [];
	const env_names: Array<string> = [];
	const programs: Map<string, ClosureProgram> = new Map();
	let project_modules = false;
	let stdout = false;
	let stderr = false;
	const add = (grants: BuiltinTaskGrants, check: boolean): void => {
		read.push(...(grants.fs?.read ?? []));
		if (!check) write.push(...(grants.fs?.write ?? []));
		env_names.push(...(grants.env ?? []));
		for (const [role, grant] of Object.entries(grants.programs ?? {})) {
			// the install role is no grant inside a run
			if (role === 'npm_cli') continue;
			const program = { role, ...grant };
			// a role two builtins grant differently is held each way
			programs.set(to_program_key(program), program);
		}
		project_modules ||= grants.project_modules === true;
		stdout ||= grants.stdout === true;
		stderr ||= grants.stderr === true;
	};
	const check_turned_off: Array<string> = [];
	// the forwarded sections by command, read once the command's args parsed, so none is malformed
	let forwarded_by_command: Record<string, Args | undefined> = {};
	const visited: Set<string> = new Set();
	// `args` is the builtin's parsed args when it's the command, `null` when another invokes it
	const visit = (name: string, args: Args | null, check: boolean): void => {
		const key = `${name}:${check}`;
		if (visited.has(key)) return;
		visited.add(key);
		const entry = table.builtins.get(name);
		if (!entry) throw Error(`\`${name}\` is no builtin`);
		builtins.push({ name, check });
		const { grants } = entry;
		if (grants === null) {
			// reached in both modes, it's one fallback
			if (!builtins.some((b) => b.name === name && b.check !== check)) {
				fallback.push({ kind: 'ungranted', builtin: name });
			}
			return;
		}
		add(grants, check);
		for (const [invoked, invoke] of Object.entries(grants.invokes ?? {})) {
			const { when } = invoke;
			if (when !== undefined) {
				if (args === null) {
					throw Error(
						`\`${name}\` invokes \`${invoked}\` when its \`${when}\` arg is set, ` +
							`and the closure reads only the command's args`
					);
				}
				if (!(Object.hasOwn(args, when) && args[when] === true)) continue;
			}
			const forwarded = forwarded_by_command[to_task_command(invoked)];
			if (invoke.check === true && forwarded) {
				// what `invoke_task` runs it with, parsed as `run_task` parses it: invalid args run nothing
				const invoked_args = merge_forwarded_args({ check: true }, forwarded);
				const Args = table.builtins.get(invoked)?.Args;
				const parsed = Args ? args_parse(invoked_args, Args) : { ok: true, value: invoked_args };
				if (parsed.ok && parsed.value.check !== true) check_turned_off.push(invoked);
			}
			visit(invoked, null, check || invoke.check === true);
		}
	};

	add(table.cli, false);
	const { cli_args } = to_grant_flags(argv);
	let task_args;
	try {
		task_args = to_task_args(cli_args);
	} catch (error) {
		if (!is_task_error(error)) throw error;
		return { outcome: 'refused', refused: 'task_args' };
	}
	const { task_name, task_path, args } = task_args;
	if (task_name === TASK_VERB) {
		if (task_path !== null && is_task_path(task_path)) fallback.push({ kind: 'project_task' });
	} else if (task_name) {
		const entry = table.builtins.get(task_name);
		if (!entry) return { outcome: 'refused', refused: 'not_a_builtin' };
		const command = await to_command_args(
			task_name,
			entry,
			args,
			to_raw_rest_args(cli_args),
			fs_paths
		);
		if (command.outcome !== 'runs') return command;
		const command_args = command.args;
		forwarded_by_command = await to_forwarded_args_by_command(to_raw_rest_args(cli_args), fs_paths);
		const check_mode =
			is_check_capable(task_name, table) &&
			Object.hasOwn(command_args, 'check') &&
			command_args.check === true;
		visit(task_name, command_args, check_mode);
		if (
			Object.hasOwn(command_args, 'install') &&
			command_args.install === true &&
			builtins.some(({ name }) =>
				Object.hasOwn(table.builtins.get(name)?.grants?.programs ?? {}, 'npm_cli')
			)
		) {
			fallback.push({ kind: 'install' });
		}
	}

	return {
		outcome: 'runs',
		builtins: builtins.sort((a, b) => compare(a.name, b.name) || Number(a.check) - Number(b.check)),
		grants: {
			fs: { read: sorted(read), write: sorted(write) },
			env: sorted(env_names),
			programs: [...programs.values()].sort(
				(a, b) => compare(a.role, b.role) || compare(JSON.stringify(a), JSON.stringify(b))
			),
			project_modules,
			stdout,
			stderr
		},
		// by kind, then builtin, an order no walk decides
		fallback: fallback.sort((a, b) => compare(JSON.stringify(a), JSON.stringify(b))),
		check_turned_off: sorted(check_turned_off)
	};
};

/**
 * Reads the table's sources: the CLI's row, and each builtin task module in `src/lib`.
 */
const load_table = async (fs_paths: FsPaths, src_lib_path: string): Promise<ClosureTable> => {
	const opened = await fs_paths.open_dir_path(src_lib_path);
	if (!opened) throw Error(`no directory at ${src_lib_path}`);
	const src_lib = opened.readonly();
	const builtins: Map<string, ClosureTableEntry> = new Map();
	const entries = await task_registry_find_builtins(
		src_lib,
		import_module_node,
		fs_paths.project.path
	);
	for (const { name, id, grants } of entries) {
		const { task } = await import_module_node(id);
		builtins.set(name, { grants, Args: task.Args });
	}
	return { cli: cli_grants, builtins };
};

export const gen: Gen = async ({ origin_id, origin_path }) => {
	// it removes nothing, so it has no `HOME` to protect
	const fs_paths = create_fs_paths(fs);
	// Gro's `src/lib/`, beside this genfile's `src/test/`
	const table = await load_table(fs_paths, posix_join(posix_dirname(origin_id), '../lib'));
	const outcomes: Map<string, { key: string; line: string; outcome: Outcome }> = new Map();
	const lines: Map<string, string> = new Map();
	// the character naming what Node does with `line`
	const to_key = async (line: string): Promise<string> => {
		const outcome = await to_closure(to_argv(line), table, fs_paths);
		const json = JSON.stringify(outcome);
		let found = outcomes.get(json);
		if (!found) {
			const key = to_outcome_key(outcomes.size);
			outcomes.set(json, (found = { key, line, outcome }));
		}
		lines.set(line, found.key);
		return found.key;
	};
	const builtin_names = [...table.builtins.keys()];
	const spaces: Array<ClosureSpace> = [
		{ prefix: '', tokens: builtin_names, length: 1 },
		NAMING,
		...builtin_names.flatMap((name) => to_spaces(name, table))
	];
	const enumerated = [];
	for (const space of spaces) {
		const after: Record<string, string> = {};
		for (const stem of to_stems(space)) {
			let keys = '';
			for (const token of space.tokens) {
				const line = to_line(stem, token);
				keys += lines.get(line) ?? (await to_key(line));
			}
			after[stem] = keys;
		}
		enumerated.push({ tokens: space.tokens, after });
	}

	const names: Set<string> = new Set();
	const cases = [];
	for (const { name, argv } of CASES) {
		if (names.has(name)) throw Error(`two closure cases are named ${name}`);
		names.add(name);
		if (lines.has(argv.join(' '))) throw Error(`the closure case ${name} is enumerated`);
		cases.push({ name, argv, ...(await to_closure(argv, table, fs_paths)) });
	}
	const fixture = {
		description:
			"Each case's CLI args, the args after the CLI's own path, and what Node does with them: " +
			"`runs` with the command's closure, the builtins it runs, each in check mode or not, " +
			"the union of their grants and the CLI's own row, and the closure's own verdict on running " +
			"on the Node gro, its `fallback`, apart from any policy of gro's; " +
			'`help` for a builtin printing its help; or `refused`, naming why Node refuses the command line ' +
			'before any builtin runs. ' +
			'Each of `outcomes` is one an enumerated line reaches, with the first that does. ' +
			'Each of `enumerated` holds, by the start of a line, what Node does with it followed by each of `tokens`, ' +
			"a character each, an outcome's `key`. " +
			`Generated by ${origin_path}, never edited by hand.`,
		outcomes: [...outcomes.values()].map(({ key, line, outcome }) => ({
			key,
			argv: to_argv(line),
			...outcome
		})),
		enumerated,
		cases
	};
	return {
		filename: '../../crates/gro_cli/tests/fixtures/verb/command_closure.json',
		content: JSON.stringify(fixture, null, '\t') + '\n'
	};
};
