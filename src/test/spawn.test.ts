import { describe, test, assert, beforeEach, afterEach } from 'vitest';
import {
	existsSync,
	mkdirSync,
	readFileSync,
	realpathSync,
	rmSync,
	symlinkSync,
	writeFileSync
} from 'node:fs';
import { join } from 'node:path';

import { fs } from '#lib/fs.ts';
import { spawn, type SpawnProgram } from '#lib/spawn.ts';
import { SpawnError, is_spawn_error } from '#lib/spawn_error.ts';
import { OutputFeed } from '#lib/internal/spawn_capture.ts';
import { ChildWatch } from '#lib/internal/spawn_children.ts';
import { to_cwd_error } from '#lib/internal/spawn_resolve.ts';
import {
	create_fs_sandbox,
	create_removed_dir,
	remove_fs_sandbox,
	type FsSandbox
} from './fs_test_helpers.ts';
import { assert_awaits_as_itself, assert_rejects_type } from './test_helpers.ts';
import {
	assert_spawn_error,
	assert_throws_type,
	env_program,
	write_script
} from './spawn_test_helpers.ts';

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
 * Asserts that `call` rejects with `launch_failed`, and returns the explanation, its `cause`.
 */
const to_launch_failure = async (call: Promise<unknown>): Promise<Error> => {
	try {
		await call;
	} catch (error) {
		assert.ok(is_spawn_error(error, 'launch_failed'), String(error));
		assert.instanceOf(error.cause, Error);
		return error.cause;
	}
	throw new Error('expected a launch failure');
};

describe('SpawnError', () => {
	test('is typed and frozen, and matches across copies of the class', () => {
		const error = new SpawnError('not_found', 'git');
		assert.strictEqual(error.kind, 'not_found');
		assert.strictEqual(error.program, 'git');
		assert.strictEqual(error.name, 'SpawnError');
		assert.ok(Object.isFrozen(SpawnError));
		assert.ok(Object.isFrozen(SpawnError.prototype));
		assert.ok(is_spawn_error(error, 'not_found'));
		assert.ok(!is_spawn_error(error, 'not_granted'));

		class Other extends Error {
			kind = 'launch_failed';
		}
		Object.defineProperty(Other, 'name', { value: 'SpawnError' });
		assert.ok(is_spawn_error(new Other(), 'launch_failed'));
		assert.ok(!is_spawn_error(new Error('x')));
		assert.ok(!is_spawn_error('SpawnError'));
	});
});

describe('narrow', () => {
	test('restricts program and find to the named names, and can only shrink', () => {
		process.env.PATH = bin;
		write_script(join(bin, 'a'), 'exit 0');
		write_script(join(bin, 'b'), 'exit 0');
		const a_only = spawn.narrow(['a']);
		assert.ok(a_only.program('a'));
		assert.ok(a_only.find('a'));
		assert_spawn_error(() => a_only.program('b'), 'not_granted');
		assert_spawn_error(() => a_only.find('b'), 'not_granted');
		// a narrower root names only what it allows
		assert.ok(a_only.narrow(['a']).program('a'));
		assert_spawn_error(() => a_only.narrow(['b']), 'not_granted');
		assert_spawn_error(() => spawn.narrow(['a', 'b']).narrow(['c']), 'not_granted');
		const empty = spawn.narrow([]);
		assert_spawn_error(() => empty.program('a'), 'not_granted');
	});

	test('a name not on the set is refused before any resolution, spelled exactly', () => {
		process.env.PATH = bin;
		write_script(join(bin, 'a'), 'exit 0');
		const only_a = spawn.narrow(['a']);
		assert_spawn_error(() => only_a.program('./a'), 'not_granted');
		assert_spawn_error(() => only_a.program('../escape'), 'not_granted');
		assert_spawn_error(() => only_a.program('ghost'), 'not_granted');
	});

	test('a narrowed root refuses `env`, `pass_env: all`, and globs, down any chain', () => {
		process.env.PATH = bin;
		write_script(join(bin, 'a'), 'exit 0');
		const once = spawn.narrow(['a']);
		const twice = once.narrow(['a']).narrow(['a']);
		const refused: Array<any> = [
			{ env: { LD_PRELOAD: '/tmp/evil.so' } },
			{ env: {} },
			{ pass_env: 'all' },
			{ pass_env: ['HOME'], env: { X: '1' } },
			{ pass_env: ['GIT_*'] },
			{ pass_env: ['HOME', 'A*'] },
			{ pass_env: 'all', omit_env: ['A'] }
		];
		for (const narrowed of [once, twice]) {
			for (const options of refused) {
				assert_spawn_error(() => narrowed.program('a', options), 'not_granted');
				assert_spawn_error(() => narrowed.find('a', options), 'not_granted');
			}
		}
		// a lone `*` is malformed anywhere, before any grant is checked
		assert_throws_type(() => twice.program('a', { pass_env: ['*'] }));
		// `omit_env` without `'all'` is malformed anywhere too
		assert_throws_type(() => twice.program('a', { omit_env: ['A'] }));
		// the root keeps all three, and a narrowed root keeps named `pass_env`
		assert.ok(spawn.program('a', { env: { X: '1' }, pass_env: 'all' }));
		assert.ok(spawn.program('a', { pass_env: ['GIT_*'] }));
		assert.ok(twice.program('a', { pass_env: ['HOME', 'GIT_DIR'] }));
		assert.ok(twice.program('a'));
	});

	test('a narrowed root takes `env: undefined` and reads `pass_env` once', () => {
		process.env.PATH = bin;
		write_script(join(bin, 'a'), 'exit 0');
		const narrowed = spawn.narrow(['a']);
		assert.ok(narrowed.program('a', { env: undefined }));
		let reads = 0;
		const options: any = {
			get pass_env() {
				reads++;
				return reads === 1 ? ['HOME'] : 'all';
			}
		};
		assert.ok(narrowed.program('a', options));
		assert.strictEqual(reads, 1);
	});

	test('a program built at the root keeps its env, the way to hand a library one', async () => {
		process.env.PATH = bin;
		write_script(join(bin, 'a'), 'printf %s "$X"');
		const program = spawn.program('a', { env: { X: 'set' } });
		const output = await program.out([]);
		assert.strictEqual(output.stdout, 'set');
	});

	test('the names array is read once and copied', () => {
		process.env.PATH = bin;
		write_script(join(bin, 'a'), 'exit 0');
		write_script(join(bin, 'b'), 'exit 0');
		let reads = 0;
		const names: Array<string> = [];
		Object.defineProperty(names, '0', {
			get() {
				reads++;
				return reads === 1 ? 'a' : 'b';
			},
			enumerable: true
		});
		names.length = 1;
		const narrowed = spawn.narrow(names);
		assert.strictEqual(reads, 1);
		assert.ok(narrowed.find('a'));
		assert_spawn_error(() => narrowed.find('b'), 'not_granted');
	});
});

describe('calls', () => {
	test('`run` resolves a non-zero exit as a result', async () => {
		process.env.PATH = bin;
		write_script(join(bin, 'fails'), 'exit 3');
		write_script(join(bin, 'ok'), 'exit 0');
		assert.deepEqual({ ...(await spawn.program('ok').run([])) }, { kind: 'exited', code: 0 });
		assert.deepEqual({ ...(await spawn.program('fails').run([])) }, { kind: 'exited', code: 3 });
	});

	test('a signal is a `signaled` result', async () => {
		process.env.PATH = bin;
		write_script(join(bin, 'selfkill'), 'kill -TERM $$');
		const result = await spawn.program('selfkill').run([]);
		assert.deepEqual({ ...result }, { kind: 'signaled', signal: 'SIGTERM', signal_number: 15 });
	});

	test('`out` captures stdout and stderr with no shell', async () => {
		process.env.PATH = bin;
		write_script(join(bin, 'both'), 'printf "out %s" "$1"; printf "err" >&2; exit 2');
		const output = await spawn.program('both').out(['a b;c $(x)']);
		assert.strictEqual(output.kind, 'exited');
		assert.strictEqual(output.kind === 'exited' ? output.code : -1, 2);
		assert.strictEqual(output.stdout, 'out a b;c $(x)');
		assert.strictEqual(output.stderr, 'err');
		assert.strictEqual(output.truncated, false);
	});

	test('a launch failure throws `launch_failed`, and a bad arg throws TypeError', async () => {
		process.env.PATH = bin;
		write_script(join(bin, 'vanishing'), 'exit 0');
		const program = spawn.program('vanishing');
		rmSync(join(bin, 'vanishing'));
		for (const call of [() => program.run([]), () => program.out([])]) {
			try {
				await call();
				assert.fail('expected a launch failure');
			} catch (error) {
				assert.ok(is_spawn_error(error, 'launch_failed'), String(error));
				assert.ok(error.cause);
				assert.include(error.message, 'vanishing');
			}
		}
	});

	test('args allow an empty string', async () => {
		process.env.PATH = bin;
		write_script(join(bin, 'count'), 'printf "%s[%s]" "$#" "$1"');
		const output = await spawn.program('count').out(['']);
		assert.strictEqual(output.stdout, '1[]');
	});

	test('args are read once, element by element', async () => {
		process.env.PATH = bin;
		write_script(join(bin, 'first'), 'printf %s "$1"');
		let reads = 0;
		const args: Array<string> = [];
		Object.defineProperty(args, '0', {
			get() {
				reads++;
				return reads === 1 ? 'first_read' : 'second_read';
			},
			enumerable: true
		});
		args.length = 1;
		const output = await spawn.program('first').out(args);
		assert.strictEqual(reads, 1);
		assert.strictEqual(output.stdout, 'first_read');
	});

	test('args refuse non-strings, NUL, and lone surrogates', async () => {
		process.env.PATH = bin;
		write_script(join(bin, 'ok'), 'exit 0');
		const program = spawn.program('ok');
		const bad_args: Array<any> = ['a\0b', 'a\ud800b', 1, null, undefined];
		for (const bad of bad_args) {
			await assert_rejects_type(() => program.run([bad]));
			await assert_rejects_type(() => program.out(['x', bad]));
		}
		await assert_rejects_type(() => program.run('git' as any));
		await assert_rejects_type(() => program.run([], [] as any));
		await assert_rejects_type(() => program.out([], [] as any));
	});

	test('exec passes the granted name as argv0, not the real path', async () => {
		symlinkSync('/bin/sh', join(bin, 'granted_sh'));
		process.env.PATH = bin;
		const program = spawn.program('granted_sh');
		assert.strictEqual(program.path, realpathSync('/bin/sh'));
		const output = await program.out(['-c', 'printf %s "$0"']);
		assert.strictEqual(output.kind, 'exited');
		assert.strictEqual(output.stdout, 'granted_sh');
	});

	test('`out` gives the child `/dev/null` for stdin', async () => {
		const output = await spawn.program('readlink').out(['/proc/self/fd/0']);
		assert.strictEqual(output.stdout, '/dev/null\n');
	});

	test('the cap destroys the streams, so a grandchild holding them open cannot hold the call', async () => {
		process.env.PATH = [bin, SYSTEM_PATH].join(':');
		const pid_path = join(bin, 'grandchild_pid');
		// the backgrounded `sleep` inherits stdout and outlives the killed script
		write_script(join(bin, 'hold'), `sleep 10 &\necho $! > '${pid_path}'\nprintf 123456\nwait`);
		try {
			const output = await spawn.program('hold').out([], { max_bytes: 5 });
			assert.strictEqual(output.truncated, true);
			assert.strictEqual(output.stdout, '12345');
		} finally {
			try {
				const pid = Number(readFileSync(pid_path, 'utf8').trim());
				// a kill would take 0 as this process's own group
				if (pid > 1) process.kill(pid, 'SIGKILL');
			} catch {
				// the grandchild already ended
			}
		}
	});

	test('`out` is capped per stream: over the cap the child is killed and the result is `truncated`', async () => {
		process.env.PATH = bin;
		// loops forever until killed, so only the cap ends this test
		write_script(join(bin, 'spew'), 'while :; do printf abcdefghij; done');
		const output = await spawn.program('spew').out([], { max_bytes: 2048 });
		assert.strictEqual(output.truncated, true);
		assert.strictEqual(output.stdout.length, 2048);
		assert.strictEqual(output.kind, 'signaled');
		assert.strictEqual(output.kind === 'signaled' ? output.signal : '', 'SIGKILL');
	});

	test('a stream exactly at the cap is not truncated', async () => {
		process.env.PATH = bin;
		write_script(join(bin, 'five'), 'printf 12345');
		const output = await spawn.program('five').out([], { max_bytes: 5 });
		assert.strictEqual(output.stdout, '12345');
		assert.strictEqual(output.truncated, false);
		const none = await spawn.program('five').out([], { max_bytes: 0 });
		assert.strictEqual(none.stdout, '');
		assert.strictEqual(none.truncated, true);
	});

	test('a bad `max_bytes` is a TypeError', async () => {
		process.env.PATH = bin;
		write_script(join(bin, 'ok'), 'exit 0');
		const program = spawn.program('ok');
		for (const max_bytes of [-1, 1.5, NaN, Number.MAX_SAFE_INTEGER + 1, '1' as any, null as any]) {
			await assert_rejects_type(() => program.out([], { max_bytes }));
		}
	});

	test('`cwd` is a handle: default project root, real handle honored, string refused', async () => {
		process.env.PATH = bin;
		write_script(join(bin, 'pwd_it'), 'pwd');
		const program = spawn.program('pwd_it');
		assert.strictEqual((await program.out([])).stdout.trim(), process.cwd());
		const handled = await program.out([], { cwd: sandbox.dir });
		assert.strictEqual(handled.stdout.trim(), sandbox.root);
		const bad_cwds: Array<any> = ['/tmp', 1, null, { path: 1 }, { path: 'relative/dir' }];
		for (const cwd of bad_cwds) {
			await assert_rejects_type(() => program.run([], { cwd }));
			await assert_rejects_type(() => program.out([], { cwd }));
		}
	});

	test('a forged `cwd` is a TypeError, before anything starts', async () => {
		process.env.PATH = bin;
		const marker = join(sandbox.base, 'started');
		write_script(join(bin, 'mark'), `: > '${marker}'`);
		const programs = [spawn.program('mark'), spawn.program_in(await fs.open_dir(bin), 'mark')];
		const forged: Array<any> = [
			{ path: '/' },
			{ path: sandbox.outside },
			// a real handle's prototype and frozen, as another copy of Gro's handle would be
			Object.freeze(Object.create(Object.getPrototypeOf(sandbox.dir), { path: { value: '/' } })),
			Object.freeze({ ...sandbox.dir })
		];
		for (const program of programs) {
			for (const cwd of forged) {
				await assert_rejects_type(() => program.run([], { cwd }));
				await assert_rejects_type(() => program.out([], { cwd }));
				await assert_rejects_type(() => program.out_bytes([], { cwd }));
				await assert_rejects_type(() => program.start([], { cwd }));
			}
		}
		assert.isFalse(existsSync(marker));
		// the same program runs with a real handle
		await programs[0]!.run([], { cwd: sandbox.dir });
		assert.isTrue(existsSync(marker));
	});

	test('a `cwd` whose directory was removed is `launch_failed`', async () => {
		process.env.PATH = bin;
		write_script(join(bin, 'ok'), 'exit 0');
		const program = spawn.program('ok');
		const gone = create_removed_dir(sandbox);
		try {
			await program.out([], { cwd: gone });
			assert.fail('expected a launch failure');
		} catch (error) {
			assert.ok(is_spawn_error(error, 'launch_failed'), String(error));
		}
	});

	test("a `cwd` that isn't a directory now is named as why the program didn't start", async () => {
		process.env.PATH = bin;
		write_script(join(bin, 'ok'), 'exit 0');
		const program = spawn.program('ok');
		const removed = create_removed_dir(sandbox);
		mkdirSync(join(sandbox.root, 'replaced'));
		const replaced = sandbox.dir.dir('replaced');
		rmSync(join(sandbox.root, 'replaced'), { recursive: true });
		writeFileSync(join(sandbox.root, 'replaced'), '');
		for (const [cwd, code] of [
			[removed, 'ENOENT'],
			[replaced, 'ENOTDIR']
		] as const) {
			for (const call of [
				() => program.run([], { cwd }),
				() => program.out([], { cwd }),
				() => program.out_bytes([], { cwd }),
				() => program.start([], { cwd, stdio: 'ignore' })
			]) {
				const error = await to_launch_failure(call());
				assert.strictEqual(error.message, `ok at ${join(bin, 'ok')} didn't start`);
				assert.instanceOf(error.cause, Error);
				assert.strictEqual(
					error.cause.message,
					`its working directory ${cwd.path} can't be opened`
				);
				assert.strictEqual((error.cause.cause as { code?: unknown }).code, code);
			}
		}
	});

	test('`to_cwd_error` blames the `cwd` only for a launch that failed as the `cwd` does', () => {
		const { path } = create_removed_dir(sandbox);
		assert.instanceOf(to_cwd_error(path, { code: 'ENOENT' }), Error);
		assert.strictEqual(to_cwd_error(path, { code: 'EMFILE' }), null);
		assert.strictEqual(to_cwd_error(sandbox.dir.path, { code: 'ENOENT' }), null);
	});

	test('a script whose interpreter is missing is named by the path it was run at, its `cwd` not blamed', async () => {
		process.env.PATH = bin;
		const target = join(sandbox.base, 'target');
		writeFileSync(target, `#!${sandbox.base}/no_interpreter\n`, { mode: 0o755 });
		symlinkSync(target, join(bin, 'linked'));
		const error = await to_launch_failure(spawn.program('linked').out([], { cwd: sandbox.dir }));
		assert.strictEqual(error.message, `linked at ${join(bin, 'linked')} didn't start`);
		assert.strictEqual((error.cause as { code?: unknown }).code, 'ENOENT');
	});

	test("`out` options read each option once, so a getter can't switch", async () => {
		process.env.PATH = bin;
		write_script(join(bin, 'pwd_it'), 'pwd');
		const program = spawn.program('pwd_it');
		const outside = await fs.open_dir(sandbox.outside);
		let reads = 0;
		const options: any = {
			get cwd() {
				reads++;
				return reads === 1 ? sandbox.dir : outside;
			}
		};
		const output = await program.out([], options);
		assert.strictEqual(reads, 1);
		assert.strictEqual(output.stdout.trim(), sandbox.root);
	});

	test('`run` options read cwd once too', async () => {
		process.env.PATH = bin;
		write_script(join(bin, 'ok'), 'exit 0');
		let reads = 0;
		const options: any = {
			get cwd() {
				reads++;
				return sandbox.dir;
			}
		};
		await spawn.program('ok').run([], options);
		assert.strictEqual(reads, 1);
	});

	test('a per-call env option has no effect', async () => {
		process.env.PATH = bin;
		const dir = join(bin, 'env_bin');
		mkdirSync(dir);
		symlinkSync(realpathSync('/usr/bin/env'), join(dir, 'env'));
		process.env.PATH = dir;
		const output = await env_program().out([], { env: { PER_CALL: '1' } } as any);
		assert.notInclude(output.stdout, 'PER_CALL');
	});
});

describe('handles', () => {
	const fake_receivers = (): Array<object> => [
		{ path: '/bin/sh', name: 'sh' },
		Object.create(Object.getPrototypeOf(spawn), { path: { value: '/bin/sh' } })
	];

	test('the Object functions it calls are copied at load', () => {
		process.env.PATH = bin;
		write_script(join(bin, 'ok'), 'exit 0');
		const original_assign = Object.assign;
		const original_create = Object.create;
		const forbidden = (): never => {
			throw new Error('patched after load');
		};
		let program: SpawnProgram;
		Object.assign = forbidden;
		Object.create = forbidden;
		try {
			program = spawn.program('ok');
		} finally {
			Object.assign = original_assign;
			Object.create = original_create;
		}
		assert.strictEqual(program.name, 'ok');
	});

	test('the root and handles await as themselves, even with a polluted `then`', async () => {
		process.env.PATH = bin;
		write_script(join(bin, 'ok'), 'exit 0');
		const handles = [spawn, spawn.narrow(['ok']), spawn.program('ok'), spawn.find('ok')!];
		for (const handle of handles) await assert_awaits_as_itself(handle);
	});

	test('the root, handles, results, and their prototypes are frozen', async () => {
		process.env.PATH = bin;
		write_script(join(bin, 'ok'), 'exit 0');
		const program = spawn.program('ok');
		const narrowed = spawn.narrow(['ok']);
		for (const handle of [spawn, narrowed, program]) {
			assert.ok(Object.isFrozen(handle));
			const proto = Object.getPrototypeOf(handle);
			assert.ok(Object.isFrozen(proto));
			assert.ok(Object.isFrozen(proto.constructor));
			assert.throws(() => {
				proto.patched = true;
			}, TypeError);
		}
		assert.throws(() => {
			(program as any).path = '/bin/sh';
		}, TypeError);
		const result = await program.run([]);
		assert.ok(Object.isFrozen(result));
		const output = await program.out([]);
		assert.ok(Object.isFrozen(output));
		assert.throws(() => {
			(output as any).stdout = 'patched';
		}, TypeError);
		const bytes_output = await program.out_bytes([]);
		assert.ok(Object.isFrozen(bytes_output));
		assert.throws(() => {
			(bytes_output as any).stdout = new Uint8Array();
		}, TypeError);
	});

	test('the internal classes a handle calls are frozen, so an import by path patches nothing', () => {
		for (const internal_class of [ChildWatch, OutputFeed] as Array<any>) {
			const proto = internal_class.prototype;
			assert.ok(Object.isFrozen(internal_class), internal_class.name);
			assert.ok(Object.isFrozen(proto), internal_class.name);
			for (const key of Reflect.ownKeys(proto)) {
				const { value } = Object.getOwnPropertyDescriptor(proto, key)!;
				if (typeof value === 'function') assert.ok(Object.isFrozen(value), String(key));
			}
			const original = proto.constructor;
			assert.throws(() => {
				proto.constructor = function patched() {};
			}, TypeError);
			assert.throws(() => {
				internal_class.patched = true;
			}, TypeError);
			assert.strictEqual(proto.constructor, original);
		}
		const original_arm = ChildWatch.prototype.arm;
		assert.throws(() => {
			(ChildWatch.prototype as any).arm = () => {};
		}, TypeError);
		assert.strictEqual(ChildWatch.prototype.arm, original_arm);
	});

	test('results have no prototype, so no thenable or species trick reaches them', async () => {
		process.env.PATH = bin;
		write_script(join(bin, 'ok'), 'exit 0');
		const program = spawn.program('ok');
		const run_result = await program.run([]);
		const out_result = await program.out([]);
		const out_bytes_result = await program.out_bytes([]);
		for (const result of [run_result, out_result, out_bytes_result] as Array<any>) {
			assert.isNull(Object.getPrototypeOf(result));
			assert.isUndefined(result.then);
			assert.isUndefined(result.constructor);
		}
		assert.strictEqual(typeof out_result.stdout, 'string');
		assert.instanceOf(out_bytes_result.stdout, Uint8Array);
		// `resolve` reads `then` synchronously, so nothing awaits while it's polluted
		(Object.prototype as any).then = function (resolve: (value: string) => void) {
			resolve('forged');
		};
		let resolved: Array<Promise<unknown>>;
		try {
			resolved = [
				Promise.resolve(run_result),
				Promise.resolve(out_result),
				Promise.resolve(out_bytes_result)
			];
		} finally {
			delete (Object.prototype as any).then;
		}
		assert.strictEqual(await resolved[0], run_result);
		assert.strictEqual(await resolved[1], out_result);
		assert.strictEqual(await resolved[2], out_bytes_result);
	});

	test("a handle's constructor makes no handle", () => {
		process.env.PATH = bin;
		write_script(join(bin, 'ok'), 'exit 0');
		const program = spawn.program('ok');
		const narrowed = spawn.narrow(['ok']);
		for (const handle of [spawn, narrowed, program] as Array<any>) {
			const Ctor = handle.constructor;
			const argses: Array<Array<unknown>> = [
				[],
				[Symbol('spawn handle'), null],
				[Symbol('spawn handle'), 'ok', '/bin/sh', {}]
			];
			for (const args of argses) {
				assert.throws(() => Reflect.construct(Ctor, args), TypeError);
			}
		}
	});

	test('no method acts on a borrowed receiver', async () => {
		process.env.PATH = bin;
		write_script(join(bin, 'ok'), 'exit 0');
		const handles: Record<string, object> = {
			spawn,
			narrowed: spawn.narrow(['ok']),
			program: spawn.program('ok')
		};
		const seen = new Set<string>();
		for (const [kind, handle] of Object.entries(handles)) {
			const proto = Object.getPrototypeOf(handle);
			assert.deepEqual(Object.getOwnPropertyNames(proto.constructor).sort(), [
				'length',
				'name',
				'prototype'
			]);
			for (const key of Object.getOwnPropertyNames(proto)) {
				if (key === 'constructor') continue;
				seen.add(key);
				const fn = Object.getOwnPropertyDescriptor(proto, key)!.value as (
					...a: Array<unknown>
				) => unknown;
				// the args that pass every check of the method body, so only the receiver can throw
				const argses: Array<Array<unknown>> = [
					[['ok']],
					[[]],
					['ok'],
					['ok', { pass_env: 'all', omit_env: ['A'] }]
				];
				for (const fake of fake_receivers()) {
					for (const args of argses) {
						const label = `${kind} ${key} ${JSON.stringify(args)}`;
						try {
							await fn.apply(fake, args);
							assert.fail(`expected a TypeError from ${label}`);
						} catch (error) {
							assert.instanceOf(error, TypeError, label);
						}
					}
				}
			}
		}
		for (const key of ['program', 'find', 'narrow', 'run', 'out', 'out_bytes']) {
			assert.ok(seen.has(key), `enumerated ${key}`);
		}
	});
});
