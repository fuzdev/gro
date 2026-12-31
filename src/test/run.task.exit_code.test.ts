import { test, assert, onTestFinished } from 'vitest';
import { spawn, spawnSync } from 'node:child_process';
import { once } from 'node:events';
import { mkdir, mkdtemp, rm, symlink, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

import { spawn_with_loader_args } from '#lib/gro_helpers.ts';
import { run_run_task } from '#lib/internal/run_task_run.ts';
import { is_task_error } from '#lib/task_error.ts';

import {
	create_mock_task_context,
	LOADER_SOURCE_PATH,
	SPAWN_SYNC_BOUNDS,
	TEST_TIMEOUT_MD
} from './test_helpers.ts';

const INVOKE_SOURCE_PATH = resolve('src/lib/invoke.ts');
const GRO_SOURCE_PATH = resolve('src/lib/gro.ts');

/**
 * Creates a temp project holding `file` with `contents`,
 * whose local Gro (`node_modules/.bin/gro`) has `loader.js` and `invoke.js` siblings
 * importing the source's, which `gro run` resolves and spawns the script with.
 */
const create_project = async (file: string, contents: string): Promise<string> => {
	const dir = await mkdtemp(join(tmpdir(), 'gro_run_exit_code_'));
	onTestFinished(() => rm(dir, { recursive: true, force: true }));
	await mkdir(join(dir, 'node_modules/.bin'), { recursive: true });
	await mkdir(join(dir, 'local_gro'));
	await writeFile(join(dir, 'local_gro/gro'), '');
	await writeFile(
		join(dir, 'local_gro/loader.js'),
		`export * from ${JSON.stringify(LOADER_SOURCE_PATH)};\n`
	);
	await writeFile(
		join(dir, 'local_gro/invoke.js'),
		`import ${JSON.stringify(INVOKE_SOURCE_PATH)};\n`
	);
	await symlink(join(dir, 'local_gro/gro'), join(dir, 'node_modules/.bin/gro'));
	await writeFile(join(dir, 'package.json'), '{"type": "module"}\n');
	await writeFile(join(dir, file), contents);
	return dir;
};

/**
 * Runs the CLI from source with `argv` in a temp project holding `file` with `contents`.
 */
const run_cli = async (
	argv: Array<string>,
	file: string,
	contents: string
): Promise<{ status: number | null; signal: string | null; output: string }> => {
	const dir = await create_project(file, contents);
	const result = spawnSync(
		process.execPath,
		spawn_with_loader_args(LOADER_SOURCE_PATH, INVOKE_SOURCE_PATH, argv, undefined),
		{ ...SPAWN_SYNC_BOUNDS, cwd: dir, encoding: 'utf8', env: { ...process.env, NO_COLOR: '1' } }
	);
	return {
		status: result.status,
		signal: result.signal,
		output: result.stdout + result.stderr
	};
};

const gro_run = (script: string) => run_cli(['run', 'script.ts'], 'script.ts', script);

test(
	'`gro run` ends as its script does, and prints nothing of its own',
	async () => {
		const failed = await gro_run("console.log('ran');\nprocess.exit(3);\n");
		assert.deepEqual(failed, { status: 3, signal: null, output: 'ran\n' });

		const signaled = await gro_run("process.kill(process.pid, 'SIGTERM');\n");
		assert.deepEqual(signaled, { status: null, signal: 'SIGTERM', output: '' });

		const succeeded = await gro_run("console.log('ran');\n");
		assert.deepEqual(succeeded, { status: 0, signal: null, output: 'ran\n' });
	},
	TEST_TIMEOUT_MD
);

test(
	'`gro run` warns that its grant flags confine nothing, then runs the script',
	async () => {
		const { status, output } = await run_cli(
			['run', '--allow-read=.', '--allow-net=https://u:pw@x/', 'script.ts', '--allow-read=x'],
			'script.ts',
			'console.log(process.argv.slice(2).join());\n'
		);
		assert.equal(status, 0);
		assert.match(output, /^--allow-read=x$/m);
		assert.include(
			output,
			'grant flags have no effect on the Node gro, which confines nothing: `--allow-read`, `--allow-net`\n'
		);
		assert.notInclude(output, 'pw');
	},
	TEST_TIMEOUT_MD
);

test(
	'`gro run` runs a path starting with `-` after `--`, with the rest verbatim',
	async () => {
		const { status, output } = await run_cli(
			['run', '--', '-a.ts', '--', '--help'],
			'-a.ts',
			'console.log(process.argv.slice(2).join());\n'
		);
		assert.deepEqual([status, output], [0, '--,--help\n']);
	},
	TEST_TIMEOUT_MD
);

interface SigtermOptions {
	argv?: ReadonlyArray<string>;
	files?: Record<string, string>;
	/**
	 * Whether the whole process group gets the signal, as `timeout` sends it, not only `gro`.
	 */
	group?: boolean;
}

/**
 * Runs `argv` on `script` from the `gro` entry down, and sends it a `SIGTERM`
 * once the script has printed `ready`.
 * Resolves once every process holding its stdout has ended.
 */
const gro_run_and_sigterm = async (
	script: string,
	{ argv = ['run', 'script.ts'], files = {}, group = false }: SigtermOptions = {}
): Promise<{ code: number | null; signal: string | null; output: string }> => {
	const dir = await create_project('script.ts', script);
	for (const [name, contents] of Object.entries(files)) await writeFile(join(dir, name), contents);
	const child = spawn(
		process.execPath,
		['--experimental-import-meta-resolve', GRO_SOURCE_PATH, ...argv],
		{
			cwd: dir,
			// leading a group of its own, so a group signal never reaches the tests
			detached: true,
			stdio: ['ignore', 'pipe', 'inherit'],
			timeout: SPAWN_SYNC_BOUNDS.timeout
		}
	);
	let output = '';
	let sent = false;
	child.stdout.setEncoding('utf8').on('data', (data: string) => {
		output += data;
		if (sent || !output.includes('ready')) return;
		sent = true;
		process.kill(group ? -child.pid! : child.pid!, 'SIGTERM');
	});
	const [code, signal] = (await once(child, 'close')) as [number | null, string | null];
	return { code, signal, output };
};

const KEEP_ALIVE = "setInterval(() => {}, 1000);\nconsole.log('ready');\n";

// `once`, so a second `SIGTERM` would kill the script before it closes
const to_shut_down = (code: number): string =>
	`process.once('SIGTERM', () => setTimeout(() => { console.log('closed'); process.exit(${code}); }, 100));\n`;

test(
	'a `SIGTERM` of `gro run`, alone or with its process group, reaches the script once',
	async () => {
		for (const group of [false, true]) {
			for (const code of [0, 4]) {
				const closed = await gro_run_and_sigterm(to_shut_down(code) + KEEP_ALIVE, { group });
				assert.deepEqual(closed, { code, signal: null, output: 'ready\nclosed\n' });
			}
			const killed = await gro_run_and_sigterm(KEEP_ALIVE, { group });
			assert.deepEqual(killed, { code: null, signal: 'SIGTERM', output: 'ready\n' });
		}
	},
	TEST_TIMEOUT_MD
);

// a pipe left non-blocking by the CLI stays so for everything else that holds it
test.skipIf(process.platform !== 'linux')(
	'the script is the process `gro` started, its stdio pipes still blocking',
	async () => {
		const dir = await create_project(
			'script.ts',
			`import {readFileSync, writeSync} from 'node:fs';
const flags = [0, 1, 2].map((fd) => /flags:\\s*(\\d+)/.exec(readFileSync('/proc/self/fdinfo/' + fd, 'utf8'))[1]);
writeSync(1, JSON.stringify({pid: process.pid, nonblocking: flags.map((f) => (parseInt(f, 8) & 0o4000) !== 0)}));
`
		);
		const { pid, stdout } = spawnSync(
			process.execPath,
			// a grant flag too, whose warning is written before the script
			['--experimental-import-meta-resolve', GRO_SOURCE_PATH, 'run', '--allow-read=.', 'script.ts'],
			{ ...SPAWN_SYNC_BOUNDS, cwd: dir, encoding: 'utf8' }
		);
		assert.deepEqual(JSON.parse(stdout), { pid, nonblocking: [false, false, false] });
	},
	TEST_TIMEOUT_MD
);

test(
	'a `SIGTERM` ends a task that invokes `run`, which never goes on past the script',
	async () => {
		const { output, ...ended } = await gro_run_and_sigterm(to_shut_down(0) + KEEP_ALIVE, {
			argv: ['task', 'x.task.ts'],
			files: {
				'x.task.ts':
					"export const task = {run: async ({invoke_task}) => { await invoke_task('run', {_: ['script.ts']}); console.log('went on'); }};\n"
			}
		});
		assert.deepEqual(ended, { code: null, signal: 'SIGTERM' });
		assert.include(output, 'closed');
		assert.notInclude(output, 'went on');
	},
	TEST_TIMEOUT_MD
);

test(
	'`gro run` with no file, or only `--`, is a usage error exiting 2, and `gro run help` runs a file named `help`',
	async () => {
		// vitest turns the CLI's logger off, so the message is checked on the task below
		for (const argv of [['run'], ['run', '--']]) {
			assert.equal((await run_cli(argv, 'unused.ts', '')).status, 2, argv.join(' '));
		}
		assert.equal((await run_cli(['run', 'help'], 'unused.ts', '')).status, 1);
	},
	TEST_TIMEOUT_MD
);

test("`gro run`'s task refuses no file with a usage error naming the form", async () => {
	let thrown: unknown;
	try {
		await run_run_task(create_mock_task_context({ _: [] }));
	} catch (error) {
		thrown = error;
	}
	assert.ok(is_task_error(thrown));
	assert.strictEqual(thrown.message, 'a file to run is required: gro run <file> [<args...>]');
	assert.strictEqual(thrown.exit_code, 2);
});

test(
	"the CLI exits with a failed task's `exit_code` only when it's 1-255",
	async () => {
		const run_task_exiting = (exit_code: number) =>
			run_cli(
				['task', 'x.task.ts'],
				'x.task.ts',
				`export const task = {run: () => { throw Object.assign(new Error('failed'), {exit_code: ${exit_code}}); }};\n`
			);
		assert.equal((await run_task_exiting(7)).status, 7);
		assert.equal((await run_task_exiting(255)).status, 255);
		// a process exit code is a byte, so `256` would exit `0`
		assert.equal((await run_task_exiting(256)).status, 1);
		assert.equal((await run_task_exiting(0)).status, 1);
	},
	TEST_TIMEOUT_MD
);
