import { describe, test, assert, beforeEach, afterEach, vi } from 'vitest';
import {
	chmodSync,
	mkdirSync,
	mkdtempSync,
	readFileSync,
	realpathSync,
	renameSync,
	rmSync,
	symlinkSync,
	writeFileSync
} from 'node:fs';
import { spawnSync } from 'node:child_process';
import { join, relative } from 'node:path';

import { type FsReadDir } from '#lib/fs.ts';
import { format_error_detail } from '#lib/error_detail.ts';
import { spawn, type Spawn } from '#lib/spawn.ts';
import { is_spawn_error } from '#lib/spawn_error.ts';
import { create_fs_sandbox, remove_fs_sandbox, type FsSandbox } from './fs_test_helpers.ts';
import { SPAWN_SYNC_BOUNDS } from './test_helpers.ts';
import { assert_spawn_error, assert_throws_type, write_script } from './spawn_test_helpers.ts';

const SYSTEM_PATH = process.env.PATH;

let sandbox: FsSandbox;
let bin: string;

beforeEach(async () => {
	sandbox = await create_fs_sandbox();
	bin = join(sandbox.base, 'bin');
	mkdirSync(bin);
});

afterEach(() => {
	process.env.PATH = SYSTEM_PATH;
	remove_fs_sandbox(sandbox);
});

/**
 * Why a private user and mount namespace can't mount a tmpfs here, by trying it with `unshare`,
 * `null` when it can. AppArmor's policy restricting user namespaces refuses it,
 * as does a sandbox that refuses nested ones.
 */
const to_tmpfs_unavailable_reason = (): string | null => {
	if (process.platform !== 'linux') return `this case needs Linux, and this is ${process.platform}`;
	const result = spawnSync('unshare', ['-rm', 'mount', '-t', 'tmpfs', 'none', '/tmp'], {
		...SPAWN_SYNC_BOUNDS,
		encoding: 'utf8',
		stdio: ['ignore', 'ignore', 'pipe']
	});
	if (result.status === 0) return null;
	let cause: string;
	if (result.error) {
		cause = result.error.message;
	} else {
		const stderr = result.stderr.trim();
		cause = result.signal ? `signal ${result.signal}` : `exit ${result.status}`;
		if (stderr) cause += `: ${stderr}`;
	}
	return `this case needs a private user and mount namespace that can mount a tmpfs, and \`unshare -rm mount -t tmpfs\` failed (${cause})`;
};

describe('resolution', () => {
	test('a bare name walks PATH to the first regular executable', () => {
		write_script(join(bin, 'tool'), 'exit 0');
		mkdirSync(join(sandbox.root, 'tool'));
		write_script(join(sandbox.outside, 'tool'), 'exit 9');
		// the directory is skipped; the first regular executable wins over a later one
		process.env.PATH = [sandbox.root, bin, sandbox.outside].join(':');
		const tool = spawn.program('tool');
		assert.strictEqual(tool.name, 'tool');
		assert.strictEqual(tool.path, realpathSync(join(bin, 'tool')));
	});

	test('a relative or empty PATH entry never reaches the working directory', () => {
		process.env.PATH = ['', '.', 'relative/dir', bin].join(':');
		write_script(join(bin, 'on_path'), 'exit 0');
		// the working directory holds it, without execute permission, so a walk there would throw
		assert.isNull(spawn.find('package.json'));
		assert.ok(spawn.find('on_path'));
	});

	test('`program` throws `not_found` and `find` returns null on the miss', () => {
		process.env.PATH = bin;
		assert_spawn_error(() => spawn.program('nope'), 'not_found');
		assert.isNull(spawn.find('nope'));
		delete process.env.PATH;
		assert.isNull(spawn.find('nope'));
	});

	test('a regular file without execute permission is `not_executable` when no other is found', () => {
		write_script(join(bin, 'plain'), 'exit 0', 0o644);
		process.env.PATH = bin;
		assert_spawn_error(() => spawn.program('plain'), 'not_executable');
		assert_spawn_error(() => spawn.find('plain'), 'not_executable');
		write_script(join(sandbox.root, 'plain'), 'exit 0');
		process.env.PATH = [bin, sandbox.root].join(':');
		assert.ok(spawn.find('plain'));
	});

	test('`.bat` and `.cmd` are refused by name and by real path', () => {
		write_script(join(bin, 'script.cmd'), 'exit 0');
		symlinkSync(join(bin, 'script.cmd'), join(bin, 'clean_name'));
		process.env.PATH = bin;
		assert_spawn_error(() => spawn.program('script.cmd'), 'not_executable');
		assert_spawn_error(() => spawn.program('thing.BAT'), 'not_executable');
		assert_spawn_error(() => spawn.program('thing.bat.'), 'not_executable');
		assert_spawn_error(() => spawn.program('clean_name'), 'not_executable');
	});

	test('a native binary runs at its real path, surviving a later change to PATH and the symlink', async () => {
		const real_true = realpathSync('/usr/bin/true');
		symlinkSync(real_true, join(bin, 'tool'));
		process.env.PATH = bin;
		const tool = spawn.program('tool');
		assert.strictEqual(tool.path, real_true);
		rmSync(join(bin, 'tool'));
		symlinkSync(realpathSync('/usr/bin/false'), join(bin, 'tool'));
		process.env.PATH = '';
		const output = await tool.out([]);
		assert.deepEqual(
			{ ...output },
			{ kind: 'exited', code: 0, stdout: '', stderr: '', truncated: false }
		);
	});

	test('a script runs at the path it was found at, so it sees that path as `$0`', async () => {
		write_script(join(sandbox.root, 'multi'), 'printf %s "$0"');
		symlinkSync(join(sandbox.root, 'multi'), join(bin, 'alias'));
		process.env.PATH = bin;
		const program = spawn.program('alias');
		assert.strictEqual(program.path, join(sandbox.root, 'multi'));
		process.env.PATH = '';
		assert.strictEqual((await program.out([])).stdout, join(bin, 'alias'));
	});

	test('a script that dispatches on its link name works through the link', async () => {
		write_script(
			join(sandbox.root, 'wrapper'),
			'case "${0##*/}" in hello) echo "hello $1";; *) echo "called directly" >&2; exit 1;; esac'
		);
		symlinkSync(join(sandbox.root, 'wrapper'), join(bin, 'hello'));
		process.env.PATH = bin;
		const output = await spawn.program('hello').out(['world']);
		assert.deepEqual(
			{ ...output },
			{ kind: 'exited', code: 0, stdout: 'hello world\n', stderr: '', truncated: false }
		);
	});

	test('a script found at its real path sees that path as `$0`', async () => {
		write_script(join(bin, 'plain_script'), 'printf %s "$0"');
		process.env.PATH = bin;
		const program = spawn.program('plain_script');
		assert.strictEqual(program.path, join(bin, 'plain_script'));
		assert.strictEqual((await program.out([])).stdout, join(bin, 'plain_script'));
	});

	test('a script whose link now leads elsewhere is refused at each launch until it leads back', async () => {
		write_script(join(bin, 'real_a'), 'echo a');
		write_script(join(bin, 'real_b'), 'echo b');
		symlinkSync(join(bin, 'real_a'), join(bin, 'tool'));
		process.env.PATH = bin;
		const tool = spawn.program('tool');
		assert.strictEqual(tool.path, join(bin, 'real_a'));
		rmSync(join(bin, 'tool'));
		symlinkSync(join(bin, 'real_b'), join(bin, 'tool'));
		process.env.PATH = '';
		for (const call of [() => tool.out([]), () => tool.run([]), () => tool.start([])]) {
			const error = await call().then(
				() => assert.fail('expected a refusal'),
				(error: unknown) => error
			);
			assert.ok(is_spawn_error(error, 'launch_failed'), String(error));
			assert.include(
				format_error_detail(error),
				`${join(bin, 'tool')} now leads to ${join(bin, 'real_b')}, not the file pinned at ${join(bin, 'real_a')}`
			);
		}
		rmSync(join(bin, 'tool'));
		const missing = await tool.out([]).then(
			() => assert.fail('expected a refusal'),
			(error: unknown) => error
		);
		assert.ok(is_spawn_error(missing, 'launch_failed'), String(missing));
		// what the stat of the pinned path said, its cause
		assert.strictEqual(((missing.cause as Error).cause as { code?: unknown }).code, 'ENOENT');
		assert.include(
			format_error_detail(missing),
			`${join(bin, 'tool')} no longer resolves, pinned to ${join(bin, 'real_a')}`
		);
		symlinkSync(join(bin, 'real_a'), join(bin, 'tool'));
		assert.strictEqual((await tool.out([])).stdout, 'a\n');
	});

	test('a script with a file renamed over its pin is refused, found through a link or not', async () => {
		write_script(join(sandbox.root, 'real'), 'echo a');
		write_script(join(bin, 'plain'), 'echo a');
		symlinkSync(join(sandbox.root, 'real'), join(bin, 'linked'));
		process.env.PATH = bin;
		const linked = spawn.program('linked');
		const plain = spawn.program('plain');
		write_script(join(sandbox.root, 'replacement'), 'echo b');
		renameSync(join(sandbox.root, 'replacement'), join(sandbox.root, 'real'));
		write_script(join(bin, 'replacement'), 'echo b');
		renameSync(join(bin, 'replacement'), join(bin, 'plain'));
		for (const program of [linked, plain]) {
			const error = await program.out([]).then(
				() => assert.fail('expected a refusal'),
				(error: unknown) => error
			);
			assert.ok(is_spawn_error(error, 'launch_failed'), String(error));
			assert.include(format_error_detail(error), 'not the file pinned at');
		}
	});

	test('a script reached by a new real path, a directory above it moved and linked back, still runs', async () => {
		mkdirSync(join(sandbox.root, 'pkg'));
		write_script(join(sandbox.root, 'pkg', 'real'), 'echo a');
		symlinkSync(join(sandbox.root, 'pkg', 'real'), join(bin, 'tool'));
		process.env.PATH = bin;
		const tool = spawn.program('tool');
		renameSync(join(sandbox.root, 'pkg'), join(sandbox.root, 'pkg_moved'));
		symlinkSync(join(sandbox.root, 'pkg_moved'), join(sandbox.root, 'pkg'));
		assert.strictEqual((await tool.out([])).stdout, 'a\n');
	});

	// fresh tmpfs mounts number their files from the same inode, so only the device tells them apart
	const tmpfs_unavailable = to_tmpfs_unavailable_reason();

	test('a script whose link now leads to a file on another device with the same inode is refused', (ctx) => {
		// the default reporter counts the skip, and a verbose run shows its note
		if (tmpfs_unavailable !== null) ctx.skip(tmpfs_unavailable);
		mkdirSync(join(sandbox.root, 'a'));
		mkdirSync(join(sandbox.root, 'b'));
		const module_url = new URL('../lib/spawn.ts', import.meta.url).href;
		const probe = `
				const { symlinkSync, rmSync, statSync } = await import('node:fs');
				const [a, b, link] = process.argv.slice(1);
				if (statSync(a).ino !== statSync(b).ino) throw new Error('no inode collision');
				const { spawn } = await import(${JSON.stringify(module_url)});
				symlinkSync(a, link);
				process.env.PATH = link.slice(0, link.lastIndexOf('/'));
				const tool = spawn.program('tool');
				rmSync(link);
				symlinkSync(b, link);
				await tool.out([]).then(
					(output) => console.log('ran', output.stdout.trim()),
					(error) => console.log(error.kind)
				);
			`;
		const a = join(sandbox.root, 'a');
		const b = join(sandbox.root, 'b');
		const script = `mount -t tmpfs none "$1" && mount -t tmpfs none "$2" &&
				printf '#!/bin/sh\\necho a\\n' > "$1/s" && printf '#!/bin/sh\\necho b\\n' > "$2/s" &&
				chmod 755 "$1/s" "$2/s" &&
				exec "$3" --input-type=module -e "$4" "$1/s" "$2/s" "$5"`;
		const result = spawnSync(
			'unshare',
			['-rm', 'sh', '-c', script, 'sh', a, b, process.execPath, probe, join(bin, 'tool')],
			{ ...SPAWN_SYNC_BOUNDS, encoding: 'utf8' }
		);
		assert.strictEqual(result.stderr, '');
		assert.strictEqual(result.stdout, 'launch_failed\n');
	});

	test('a name with / resolves against the project root', () => {
		const tsc = spawn.find('node_modules/.bin/tsc');
		assert.ok(tsc);
		assert.strictEqual(tsc.name, 'node_modules/.bin/tsc');
		assert.strictEqual(tsc.path, realpathSync('node_modules/.bin/tsc'));
		assert.isNull(spawn.find('node_modules/.bin/absent_program'));
		assert.isNull(spawn.find('node_modules/.bin/tsc/'));
	});

	test('an absolute name or one climbing above the project is `not_granted`', () => {
		for (const name of [
			'/bin/sh',
			'../sibling',
			'a/../../sibling',
			'./../x',
			'node_modules/../../x'
		]) {
			assert_spawn_error(() => spawn.program(name), 'not_granted');
			assert_spawn_error(() => spawn.find(name), 'not_granted');
		}
		// a `..` that stays beneath the project isn't a climb, only a miss
		assert.isNull(spawn.find('node_modules/../not_a_real_program_name'));
	});

	test('the refusal of a name outside the project names `spawn.program_in`', () => {
		const hint = ": spawn.program_in runs one beneath an fs handle's directory";
		const absolute = assert_spawn_error(() => spawn.program('/bin/sh'), 'not_granted');
		assert.strictEqual(
			(absolute.cause as Error).message,
			'/bin/sh is absolute, and a program name with / resolves beneath the project' + hint
		);
		const climb = assert_spawn_error(() => spawn.program('../sibling'), 'not_granted');
		assert.strictEqual(
			(climb.cause as Error).message,
			`../sibling climbs above the project ${process.cwd()}` + hint
		);
	});

	test('a malformed name is a TypeError from every entry point', () => {
		const names: Array<any> = ['', 'a\0b', 'a\ud800b', undefined, null, 1, {}];
		for (const name of names) {
			assert_throws_type(() => spawn.program(name));
			assert_throws_type(() => spawn.find(name));
			assert_throws_type(() => spawn.narrow([name]));
		}
		assert_throws_type(() => spawn.narrow('git' as any));
	});

	test('an env name with a `=` is refused without echoing what could be a value', () => {
		for (const fn of [
			() => spawn.find('a', { pass_env: ['GRO_FAKE=fake-secret'] }),
			() => spawn.program('a', { env: { 'GRO_FAKE=fake-secret': 'x' } })
		]) {
			assert_throws_type(fn);
			try {
				fn();
			} catch (error) {
				assert.notInclude((error as Error).message, 'fake-secret');
			}
		}
	});

	test('options are read and checked before the name resolves', () => {
		process.env.PATH = bin;
		assert_throws_type(() => spawn.find('missing', { pass_env: 1 } as any));
		assert_throws_type(() => spawn.program('missing', { env: 1 } as any));
		assert_throws_type(() => spawn.find('missing', [] as any));
		assert_throws_type(() => spawn.program('missing', [] as any));
		let reads = 0;
		const options: any = {
			get pass_env() {
				reads++;
				return [];
			}
		};
		assert.isNull(spawn.find('missing', options));
		assert.strictEqual(reads, 1);
	});
});

describe('the PATH walk skips node_modules/.bin', () => {
	let package_bin: string;

	beforeEach(() => {
		package_bin = join(sandbox.root, 'node_modules/.bin');
		mkdirSync(package_bin, { recursive: true });
		write_script(join(package_bin, 'tool'), 'exit 9');
		write_script(join(bin, 'tool'), 'exit 0');
	});

	test('a `node_modules/.bin` entry is skipped, so a later entry wins', () => {
		process.env.PATH = [package_bin, bin].join(':');
		assert.strictEqual(spawn.program('tool').path, join(bin, 'tool'));
		assert.strictEqual(spawn.find('tool')!.path, join(bin, 'tool'));
	});

	test('every spelling of a `node_modules/.bin` entry is skipped', () => {
		const root = sandbox.root;
		mkdirSync(join(package_bin, 'sub'));
		for (const entry of [
			package_bin,
			package_bin + '/',
			package_bin + '//',
			package_bin + '/.',
			package_bin + '/./',
			`${root}/node_modules/./.bin`,
			`${root}//node_modules//.bin`,
			`${root}/node_modules/.bin/sub/..`,
			`${root}/x/../node_modules/.bin`
		]) {
			process.env.PATH = [entry, bin].join(':');
			assert.strictEqual(spawn.program('tool').path, join(bin, 'tool'), entry);
		}
	});

	test('an entry climbing above `/` stays at `/`, as the kernel resolves it, and is skipped', () => {
		for (const entry of ['/..' + package_bin, '/../..' + package_bin, '/./..//' + package_bin]) {
			process.env.PATH = [entry, bin].join(':');
			assert.strictEqual(spawn.program('tool').path, join(bin, 'tool'), entry);
		}
	});

	test('a program only in a `node_modules/.bin` entry is not found, never `not_executable`', () => {
		write_script(join(package_bin, 'only_bin'), 'exit 0');
		write_script(join(package_bin, 'plain'), 'exit 0', 0o644);
		process.env.PATH = [package_bin, bin].join(':');
		assert.isNull(spawn.find('only_bin'));
		assert_spawn_error(() => spawn.program('only_bin'), 'not_found');
		assert.isNull(spawn.find('plain'));
		// a name with / still reaches a project's tools
		assert.ok(spawn.find('node_modules/.bin/tsc'));
	});

	test('a lookalike, a parent, a child, or a link to a `.bin` directory is walked', () => {
		const root = sandbox.root;
		const walked: Array<[string, string]> = [];
		const add = (dir: string): void => {
			mkdirSync(dir, { recursive: true });
			write_script(join(dir, 'tool'), 'exit 0');
			walked.push([dir, join(realpathSync(dir), 'tool')]);
		};
		add(join(root, '.bin'));
		add(join(root, 'node_modules/x/.bin'));
		add(join(root, 'node_modules/.bin/sub'));
		add(join(root, 'not_node_modules/.bin'));
		add(join(root, 'node_modules/.bin_'));
		// exact case: a case-insensitive filesystem's other spelling is walked
		add(join(root, 'Node_Modules/.BIN'));
		write_script(join(root, 'node_modules/tool'), 'exit 0');
		walked.push([`${package_bin}/..`, join(root, 'node_modules/tool')]);
		symlinkSync(package_bin, join(root, 'linked_bin'));
		walked.push([join(root, 'linked_bin'), join(package_bin, 'tool')]);
		for (const [entry, expected] of walked) {
			process.env.PATH = [entry, bin].join(':');
			assert.strictEqual(spawn.program('tool').path, expected, entry);
		}
	});
});

describe('names containing /', () => {
	let dir: string;
	let abs: string;
	let project_spawn: Spawn;
	let elsewhere: FsReadDir;

	// a name containing `/` resolves beneath the project root, the working directory when
	// `spawn.ts` loads, so a fresh copy loads in a temp project, beside a fresh `fs` whose
	// handles that copy accepts
	beforeEach(async () => {
		const project = join(sandbox.base, 'project');
		mkdirSync(project);
		abs = mkdtempSync(join(project, 'spawn-test-'));
		dir = relative(project, abs);
		const original = process.cwd();
		process.chdir(project);
		vi.resetModules();
		try {
			const [fresh_spawn, fresh_fs] = await Promise.all([
				import('#lib/spawn.ts'),
				import('#lib/fs.ts')
			]);
			project_spawn = fresh_spawn.spawn;
			elsewhere = await fresh_fs.fs.open_dir(sandbox.root);
		} finally {
			process.chdir(original);
			vi.resetModules();
		}
	});

	test('pass the lexical project-absolute path as argv0, `name` staying as granted', async () => {
		symlinkSync('/bin/sh', join(abs, 'granted_sh'));
		const name = `./${dir}/skipped/../granted_sh`;
		const program = project_spawn.program(name);
		assert.strictEqual(program.name, name);
		const args = ['-c', 'printf %s "$0"'];
		assert.strictEqual((await program.out(args)).stdout, join(abs, 'granted_sh'));
		const from_elsewhere = await program.out(args, { cwd: elsewhere });
		assert.strictEqual(from_elsewhere.stdout, join(abs, 'granted_sh'));
	});

	test('a script through a link sees the lexical project-absolute path as `$0`', async () => {
		write_script(join(abs, 'target'), 'printf %s "$0"');
		symlinkSync('target', join(abs, 'link'));
		const program = project_spawn.program(`./${dir}/skipped/../link`);
		assert.strictEqual(program.path, join(abs, 'target'));
		const output = await program.out([], { cwd: elsewhere });
		assert.strictEqual(output.stdout, join(abs, 'link'));
	});

	test('a file reached with a trailing `/` or `/.` never pins', () => {
		write_script(join(abs, 'ok'), 'exit 0');
		assert.ok(project_spawn.find(`${dir}/ok`));
		for (const name of [`${dir}/ok/`, `${dir}/ok/.`, `${dir}/ok/./`, `${dir}/ok/./.`]) {
			assert.isNull(project_spawn.find(name), name);
			assert_spawn_error(() => project_spawn.program(name), 'not_found');
		}
		assert.isNull(project_spawn.find(`${dir}/ok/x`));
		// a `..` resolves lexically, before any file is looked at
		assert.ok(project_spawn.find(`${dir}/ok/../ok`));
	});

	test('a file with no `#!` is refused here too', () => {
		writeFileSync(join(abs, 'plain'), 'echo hi\n');
		chmodSync(join(abs, 'plain'), 0o755);
		assert_spawn_error(() => project_spawn.program(`${dir}/plain`), 'not_executable');
	});
});

describe('file formats at the pin', () => {
	const write_bytes = (name: string, bytes: Uint8Array | string): void => {
		writeFileSync(join(bin, name), bytes);
		chmodSync(join(bin, name), 0o755);
	};

	test('a file that is neither `#!` nor ELF is `not_executable`', () => {
		process.env.PATH = bin;
		write_bytes('no_shebang', 'echo hi\n');
		write_bytes('mz', new Uint8Array([0x4d, 0x5a, 0x90, 0x00, 0x03]));
		write_bytes('empty', '');
		write_bytes('one_byte', '#');
		write_bytes('elf_no_marker', 'ELF!\n');
		for (const name of ['no_shebang', 'mz', 'empty', 'one_byte', 'elf_no_marker']) {
			assert_spawn_error(() => spawn.program(name), 'not_executable');
			assert_spawn_error(() => spawn.find(name), 'not_executable');
		}
	});

	test('a near miss of either magic is refused', () => {
		process.env.PATH = bin;
		const near_misses = [
			[0x00, 0x21, 0x0a],
			[0x23, 0x00, 0x0a],
			[0x00, 0x45, 0x4c, 0x46],
			[0x7f, 0x00, 0x4c, 0x46],
			[0x7f, 0x45, 0x00, 0x46],
			[0x7f, 0x45, 0x4c, 0x00]
		];
		near_misses.forEach((bytes, i) => {
			write_bytes(`near_${i}`, new Uint8Array(bytes));
			assert_spawn_error(() => spawn.program(`near_${i}`), 'not_executable');
		});
	});

	test('a link is inspected at its real path', () => {
		process.env.PATH = bin;
		write_bytes('no_shebang', 'echo hi\n');
		symlinkSync(join(bin, 'no_shebang'), join(bin, 'link'));
		const error = assert_spawn_error(() => spawn.program('link'), 'not_executable');
		assert.include(
			format_error_detail(error),
			` at ${realpathSync(join(bin, 'no_shebang'))} starts`
		);
	});

	test('a shebang script and a real ELF pin', () => {
		process.env.PATH = bin;
		write_script(join(bin, 'script'), 'exit 0');
		symlinkSync(realpathSync(process.execPath), join(bin, 'real_elf'));
		assert.ok(spawn.program('script'));
		assert.strictEqual(spawn.program('real_elf').path, realpathSync(process.execPath));
	});

	// root reads any file, so it never sees an unreadable one
	const is_root = process.getuid?.() === 0;

	test.skipIf(is_root)('an unreadable native binary pins and runs at its real path', async () => {
		writeFileSync(join(sandbox.root, 'true_copy'), readFileSync(realpathSync('/usr/bin/true')));
		chmodSync(join(sandbox.root, 'true_copy'), 0o111);
		symlinkSync(join(sandbox.root, 'true_copy'), join(bin, 'tool'));
		process.env.PATH = bin;
		const tool = spawn.find('tool');
		assert.ok(tool);
		assert.strictEqual(tool.path, join(sandbox.root, 'true_copy'));
		rmSync(join(bin, 'tool'));
		symlinkSync(realpathSync('/usr/bin/false'), join(bin, 'tool'));
		const output = await tool.out([]);
		assert.deepEqual(
			{ ...output },
			{ kind: 'exited', code: 0, stdout: '', stderr: '', truncated: false }
		);
	});

	test.skipIf(is_root)(
		'an unreadable script pins and fails when its interpreter cannot open it',
		async () => {
			write_script(join(bin, 'secret'), 'echo ran', 0o111);
			process.env.PATH = bin;
			const program = spawn.find('secret');
			assert.ok(program);
			const output = await program.out([]);
			assert.strictEqual(output.kind, 'exited');
			assert.notStrictEqual(output.kind === 'exited' ? output.code : 0, 0);
			assert.strictEqual(output.stdout, '');
			assert.include(output.stderr, 'Permission denied');
		}
	);

	// the module reads the platform when it loads, so a fresh copy loads under a stubbed one
	const load_spawn_on = async (platform: NodeJS.Platform): Promise<Spawn> => {
		const descriptor = Object.getOwnPropertyDescriptor(process, 'platform')!;
		Object.defineProperty(process, 'platform', { ...descriptor, value: platform });
		vi.resetModules();
		try {
			return (await import('#lib/spawn.ts')).spawn;
		} finally {
			Object.defineProperty(process, 'platform', descriptor);
			vi.resetModules();
		}
	};

	const ELF = [0x7f, 0x45, 0x4c, 0x46];
	const MACH_O_MAGICS = [
		[0xfe, 0xed, 0xfa, 0xce],
		[0xfe, 0xed, 0xfa, 0xcf],
		[0xce, 0xfa, 0xed, 0xfe],
		[0xcf, 0xfa, 0xed, 0xfe],
		[0xca, 0xfe, 0xba, 0xbe]
	];

	test('only the first bytes are read, so a file with the ELF magic pins', async () => {
		process.env.PATH = bin;
		write_bytes('fake_elf', new Uint8Array([...ELF, 0x00]));
		assert.ok((await load_spawn_on('linux')).program('fake_elf'));
	});

	test('off macOS the Mach-O magics are refused', async () => {
		process.env.PATH = bin;
		const on_linux = await load_spawn_on('linux');
		MACH_O_MAGICS.forEach((bytes, i) => {
			write_bytes(`mach_o_${i}`, new Uint8Array(bytes));
			assert_spawn_error(() => on_linux.program(`mach_o_${i}`), 'not_executable');
		});
	});

	test('on macOS the Mach-O magics and `#!` pin, and ELF and near misses are refused', async () => {
		process.env.PATH = bin;
		const on_macos = await load_spawn_on('darwin');
		MACH_O_MAGICS.forEach((bytes, i) => {
			write_bytes(`mach_o_${i}`, new Uint8Array(bytes));
			assert.ok(on_macos.program(`mach_o_${i}`));
		});
		write_script(join(bin, 'script'), 'exit 0');
		assert.ok(on_macos.program('script'));
		const refused = [
			ELF,
			[0xfe, 0xed, 0xfa, 0xcd],
			[0x00, 0xed, 0xfa, 0xce],
			[0xca, 0xfe, 0xba, 0xbf],
			[0xfe, 0xed, 0xfa]
		];
		refused.forEach((bytes, i) => {
			write_bytes(`refused_${i}`, new Uint8Array(bytes));
			assert_spawn_error(() => on_macos.program(`refused_${i}`), 'not_executable');
		});
	});

	test.skipIf(process.getuid?.() === 0)(
		'an executable this user cannot read passes, as it cannot be inspected',
		() => {
			process.env.PATH = bin;
			write_script(join(bin, 'unreadable'), 'exit 0', 0o111);
			assert.ok(spawn.program('unreadable'));
		}
	);

	test('a real path that is not UTF-8 is refused', () => {
		process.env.PATH = bin;
		const bad_dir = Buffer.concat([Buffer.from(`${bin}/bad_`), Buffer.from([0xff])]);
		mkdirSync(bad_dir);
		const real = Buffer.concat([bad_dir, Buffer.from('/real')]);
		writeFileSync(real, '#!/bin/sh\nexit 0\n');
		chmodSync(real, 0o755);
		symlinkSync(real, join(bin, 'tool'));
		const error = assert_spawn_error(() => spawn.program('tool'), 'not_executable');
		// the fatal decoder's own refusal, not a lossy name that then fails to open
		assert.instanceOf((error.cause as Error).cause, TypeError);
		assert.match((error.cause as Error).message, / has no real path a string can name$/);
	});
});
