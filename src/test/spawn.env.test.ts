import { describe, test, assert, beforeEach, afterEach } from 'vitest';
import { mkdirSync, realpathSync, symlinkSync } from 'node:fs';
import { join } from 'node:path';

import { spawn, type SpawnProgram } from '#lib/spawn.ts';
import { create_fs_sandbox, remove_fs_sandbox, type FsSandbox } from './fs_test_helpers.ts';
import { assert_throws_type, env_program, write_script } from './spawn_test_helpers.ts';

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

const read_env = async (program: SpawnProgram): Promise<Map<string, string>> => {
	const output = await program.out([]);
	assert.strictEqual(output.kind, 'exited');
	const vars = new Map<string, string>();
	for (const line of output.stdout.split('\n')) {
		if (!line) continue;
		const i = line.indexOf('=');
		vars.set(line.slice(0, i), line.slice(i + 1));
	}
	return vars;
};

describe('the child environment', () => {
	let keep: Record<string, string | undefined>;

	beforeEach(() => {
		keep = { NO_COLOR: process.env.NO_COLOR, FORCE_COLOR: process.env.FORCE_COLOR };
		delete process.env.NO_COLOR;
		delete process.env.FORCE_COLOR;
		process.env.GRO_SPAWN_TEST_SECRET = 'leak';
		process.env.GRO_SPAWN_TEST_GIT_A = '1';
		process.env.GRO_SPAWN_TEST_GIT_B = '2';
		const env_bin = join(bin, 'env_bin');
		mkdirSync(env_bin);
		symlinkSync(realpathSync('/usr/bin/env'), join(env_bin, 'env'));
		process.env.PATH = env_bin;
	});

	afterEach(() => {
		delete process.env.GRO_SPAWN_TEST_SECRET;
		delete process.env.GRO_SPAWN_TEST_GIT_A;
		delete process.env.GRO_SPAWN_TEST_GIT_B;
		for (const name of ['NO_COLOR', 'FORCE_COLOR']) {
			const value = keep[name];
			if (value === undefined) delete process.env[name];
			else process.env[name] = value;
		}
	});

	test('is cleared to the base set and pins LC_ALL', async () => {
		const vars = await read_env(env_program());
		assert.strictEqual(vars.get('LC_ALL'), 'C');
		assert.strictEqual(vars.get('PATH'), process.env.PATH);
		assert.isFalse(vars.has('GRO_SPAWN_TEST_SECRET'));
		assert.isFalse(vars.has('NO_COLOR'));
		assert.isFalse(vars.has('FORCE_COLOR'));
	});

	test('the host color settings pass when present', async () => {
		process.env.NO_COLOR = '1';
		process.env.FORCE_COLOR = '3';
		const vars = await read_env(env_program());
		assert.strictEqual(vars.get('NO_COLOR'), '1');
		assert.strictEqual(vars.get('FORCE_COLOR'), '3');
	});

	test("`omit_env` leaves exact names out of `pass_env: 'all'`, the rest forwarded", async () => {
		const vars = await read_env(
			env_program(spawn, { pass_env: 'all', omit_env: ['GRO_SPAWN_TEST_SECRET', 'NOT_SET'] })
		);
		assert.isFalse(vars.has('GRO_SPAWN_TEST_SECRET'));
		assert.strictEqual(vars.get('GRO_SPAWN_TEST_GIT_A'), '1');
	});

	test('`omit_env` is case-sensitive', async () => {
		const vars = await read_env(
			env_program(spawn, { pass_env: 'all', omit_env: ['gro_spawn_test_secret'] })
		);
		assert.isTrue(vars.has('GRO_SPAWN_TEST_SECRET'));
	});

	test('`omit_env` changes only what is forwarded, so `env` still sets a name', async () => {
		const vars = await read_env(
			env_program(spawn, {
				pass_env: 'all',
				omit_env: ['GRO_SPAWN_TEST_SECRET'],
				env: { GRO_SPAWN_TEST_SECRET: 'explicit' }
			})
		);
		assert.strictEqual(vars.get('GRO_SPAWN_TEST_SECRET'), 'explicit');
	});

	test('`omit_env` is read once, its elements too, and a later change to it does nothing', async () => {
		let reads = 0;
		let element_reads = 0;
		const omit_env: Array<string> = [];
		Object.defineProperty(omit_env, '0', {
			get() {
				element_reads++;
				return element_reads === 1 ? 'GRO_SPAWN_TEST_SECRET' : 'GRO_SPAWN_TEST_GIT_A';
			},
			enumerable: true
		});
		omit_env.length = 1;
		const options: any = {
			pass_env: 'all',
			get omit_env() {
				reads++;
				return omit_env;
			}
		};
		const vars = await read_env(env_program(spawn, options));
		assert.strictEqual(reads, 1);
		assert.strictEqual(element_reads, 1);
		assert.isFalse(vars.has('GRO_SPAWN_TEST_SECRET'));
		assert.isTrue(vars.has('GRO_SPAWN_TEST_GIT_A'));
	});

	test('`omit_env` names survive a host variable named after a prototype member', async () => {
		process.env.__proto__x = 'kept';
		try {
			const vars = await read_env(
				env_program(spawn, { pass_env: 'all', omit_env: ['__proto__', 'constructor'] })
			);
			assert.isTrue(vars.has('__proto__x'));
			assert.isTrue(vars.has('GRO_SPAWN_TEST_SECRET'));
		} finally {
			delete process.env.__proto__x;
		}
	});

	test('`pass_env` adds names and `PREFIX_*` globs', async () => {
		const vars = await read_env(
			env_program(spawn, { pass_env: ['GRO_SPAWN_TEST_SECRET', 'GRO_SPAWN_TEST_GIT_*', 'NOT_SET'] })
		);
		assert.strictEqual(vars.get('GRO_SPAWN_TEST_SECRET'), 'leak');
		assert.strictEqual(vars.get('GRO_SPAWN_TEST_GIT_A'), '1');
		assert.strictEqual(vars.get('GRO_SPAWN_TEST_GIT_B'), '2');
		assert.isFalse(vars.has('NOT_SET'));
	});

	test('a `PREFIX_*` glob passes only its prefix', async () => {
		const vars = await read_env(env_program(spawn, { pass_env: ['GRO_SPAWN_TEST_GIT_*'] }));
		assert.strictEqual(vars.get('GRO_SPAWN_TEST_GIT_A'), '1');
		assert.isFalse(vars.has('GRO_SPAWN_TEST_SECRET'));
	});

	test('`pass_env` elements are read once', async () => {
		let reads = 0;
		const pass_env: Array<string> = [];
		Object.defineProperty(pass_env, '0', {
			get() {
				reads++;
				return reads === 1 ? 'GRO_SPAWN_TEST_GIT_A' : 'GRO_SPAWN_TEST_SECRET';
			},
			enumerable: true
		});
		pass_env.length = 1;
		const vars = await read_env(env_program(spawn, { pass_env }));
		assert.strictEqual(reads, 1);
		assert.strictEqual(vars.get('GRO_SPAWN_TEST_GIT_A'), '1');
		assert.isFalse(vars.has('GRO_SPAWN_TEST_SECRET'));
	});

	test("a call's env is a copy, so what Node writes into it doesn't stay on the handle", async () => {
		const program = env_program();
		const keep_coverage = process.env.NODE_V8_COVERAGE;
		process.env.NODE_V8_COVERAGE = 'gro_spawn_test_coverage';
		try {
			assert.strictEqual(
				(await read_env(program)).get('NODE_V8_COVERAGE'),
				'gro_spawn_test_coverage'
			);
		} finally {
			if (keep_coverage === undefined) delete process.env.NODE_V8_COVERAGE;
			else process.env.NODE_V8_COVERAGE = keep_coverage;
		}
		if (keep_coverage === undefined) {
			assert.isFalse((await read_env(program)).has('NODE_V8_COVERAGE'));
		}
	});

	test("`pass_env: 'all'` is the host's whole environment, explicit values over it", async () => {
		process.env.GRO_SPAWN_TEST_OVERRIDE = 'host';
		try {
			const vars = await read_env(
				env_program(spawn, { pass_env: 'all', env: { GRO_SPAWN_TEST_OVERRIDE: 'explicit' } })
			);
			assert.strictEqual(vars.get('GRO_SPAWN_TEST_SECRET'), 'leak');
			assert.strictEqual(vars.get('GRO_SPAWN_TEST_OVERRIDE'), 'explicit');
			assert.strictEqual(vars.get('LC_ALL'), process.env.LC_ALL);
		} finally {
			delete process.env.GRO_SPAWN_TEST_OVERRIDE;
		}
	});

	test('explicit values win, and an empty value is a value', async () => {
		const vars = await read_env(env_program(spawn, { env: { LC_ALL: 'POSIX', EMPTY: '' } }));
		assert.strictEqual(vars.get('LC_ALL'), 'POSIX');
		assert.strictEqual(vars.get('EMPTY'), '');
	});

	test('the env is fixed when the handle is made', async () => {
		const program = env_program(spawn, { pass_env: ['GRO_SPAWN_TEST_SECRET'] });
		process.env.GRO_SPAWN_TEST_SECRET = 'changed';
		assert.strictEqual((await read_env(program)).get('GRO_SPAWN_TEST_SECRET'), 'leak');
	});

	test('the child env object is null-prototype, so a polluted name never reaches a child', async () => {
		(Object.prototype as any).GRO_SPAWN_INJ = 'y';
		try {
			const vars = await read_env(env_program());
			assert.isFalse(vars.has('GRO_SPAWN_INJ'));
			const passed = await read_env(env_program(spawn, { pass_env: ['GRO_SPAWN_INJ'] }));
			assert.isFalse(passed.has('GRO_SPAWN_INJ'));
		} finally {
			delete (Object.prototype as any).GRO_SPAWN_INJ;
		}
	});

	test('a polluted spawn option reaches no call', async () => {
		// an option `launch` leaves unset, refused if it reached Node, whose own copy of its
		// options into a null-prototype object is what keeps it out on the Nodes Gro supports
		(Object.prototype as any).uid = 'not_a_uid';
		try {
			const output = await env_program().out([]);
			assert.strictEqual(output.kind, 'exited');
		} finally {
			delete (Object.prototype as any).uid;
		}
	});

	test('options are own properties, so a polluted `Object.prototype` sets none', async () => {
		const polluted = Object.prototype as any;
		polluted.pass_env = 'all';
		let root_program: SpawnProgram;
		try {
			root_program = env_program(spawn, {});
		} finally {
			delete polluted.pass_env;
		}
		assert.isFalse((await read_env(root_program)).has('GRO_SPAWN_TEST_SECRET'));

		polluted.omit_env = ['GRO_SPAWN_TEST_SECRET'];
		let omit_program: SpawnProgram;
		try {
			// no own `pass_env`, so a polluted `omit_env` alone would be a `TypeError`
			env_program(spawn, {});
			omit_program = env_program(spawn, { pass_env: 'all' });
		} finally {
			delete polluted.omit_env;
		}
		assert.isTrue((await read_env(omit_program)).has('GRO_SPAWN_TEST_SECRET'));

		polluted.env = { X: '1' };
		try {
			assert.ok(spawn.narrow(['env']).program('env', {}));
		} finally {
			delete polluted.env;
		}

		// a quiet script rather than `env`, since `run` inherits stdio
		write_script(join(process.env.PATH!, 'quiet'), 'exit 0');
		const program = spawn.program('quiet');
		polluted.cwd = 'not_a_handle';
		polluted.max_bytes = 'not_a_number';
		let calls: Array<Promise<unknown>>;
		try {
			calls = [program.out([], {}), program.run([], {})];
		} finally {
			delete polluted.cwd;
			delete polluted.max_bytes;
		}
		await Promise.all(calls);
	});

	test('`pass_env` reads host variables as own properties only', async () => {
		const vars = await read_env(env_program(spawn, { pass_env: ['toString', 'hasOwnProperty'] }));
		assert.isFalse(vars.has('toString'));
		assert.isFalse(vars.has('hasOwnProperty'));
	});

	test("options read each value once, so a getter or a growing record can't switch", async () => {
		let pass_reads = 0;
		let env_reads = 0;
		const options: any = {
			get pass_env() {
				pass_reads++;
				return ['GRO_SPAWN_TEST_SECRET'];
			},
			env: {
				get VALUE() {
					env_reads++;
					return env_reads === 1 ? 'first' : 'second';
				}
			}
		};
		const vars = await read_env(env_program(spawn, options));
		assert.strictEqual(pass_reads, 1);
		assert.strictEqual(env_reads, 1);
		assert.strictEqual(vars.get('VALUE'), 'first');
	});

	test('malformed env options are a TypeError', () => {
		const bad: Array<any> = [
			1,
			null,
			{ pass_env: 'x' },
			{ pass_env: [1] },
			{ pass_env: ['A=B'] },
			{ pass_env: [''] },
			{ pass_env: ['*'] },
			{ pass_env: ['A*B'] },
			{ omit_env: ['A'] },
			{ omit_env: [] },
			{ pass_env: ['HOME'], omit_env: ['A'] },
			{ pass_env: 'all', omit_env: 'A' },
			{ pass_env: 'all', omit_env: { 0: 'A', length: 1 } },
			{ pass_env: 'all', omit_env: [1] },
			{ pass_env: 'all', omit_env: [''] },
			{ pass_env: 'all', omit_env: ['A=B'] },
			{ pass_env: 'all', omit_env: ['A*'] },
			{ pass_env: 'all', omit_env: ['*'] },
			{ pass_env: 'all', omit_env: ['A\0B'] },
			{ pass_env: 'all', omit_env: ['A\ud800B'] },
			{ env: 1 },
			{ env: [] },
			{ env: { 'A=B': 'x' } },
			{ env: { A: 'a\0b' } },
			{ env: { A: 'a\ud800b' } },
			{ env: { A: 1 } }
		];
		for (const options of bad) assert_throws_type(() => env_program(spawn, options));
	});
});
