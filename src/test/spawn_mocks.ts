import type { FsReadDir } from '#lib/fs.ts';
import type {
	Spawn,
	SpawnCallOptions,
	SpawnChild,
	SpawnOutput,
	SpawnOutputBytes,
	SpawnProgram,
	SpawnProgramOptions,
	SpawnResult
} from '#lib/spawn.ts';
import { SpawnError } from '#lib/spawn_error.ts';

/**
 * A call a mock program received.
 */
export interface MockSpawnCall {
	method: 'run' | 'out' | 'out_bytes' | 'start';
	name: string;
	args: ReadonlyArray<string>;
	options: SpawnCallOptions | undefined;
	program_options: SpawnProgramOptions | undefined;
}

/**
 * A `Spawn` recording what it finds and runs. `available` says which names resolve,
 * by default every name in a project's `node_modules/.bin`, and `result` says how calls end.
 */
export interface MockSpawn extends Spawn {
	available: (name: string) => boolean;
	/**
	 * Which names resolve beneath a handle for `find_in` and `program_in`, by default none.
	 */
	available_in: (dir: FsReadDir, name: string) => boolean;
	result: SpawnResult | ((call: MockSpawnCall) => SpawnResult | Promise<SpawnResult>);
	/**
	 * What `out` resolves to for a call, `null` for a program whose `out` throws,
	 * so code reaching an op the test didn't expect fails loudly.
	 */
	out_result: ((call: MockSpawnCall) => SpawnOutput | Promise<SpawnOutput>) | null;
	/**
	 * What `out_bytes` resolves to for a call, as `out_result` is for `out`.
	 */
	out_bytes_result: ((call: MockSpawnCall) => SpawnOutputBytes | Promise<SpawnOutputBytes>) | null;
	/**
	 * What `find` throws for a name, `undefined` to find it normally.
	 */
	find_error: (name: string) => Error | undefined;
	/**
	 * What `run` rejects with for a call, `undefined` to run normally.
	 */
	run_error: (call: MockSpawnCall) => Error | undefined;
	/**
	 * What `start` rejects with for a call, `undefined` to start normally.
	 */
	start_error: (call: MockSpawnCall) => Error | undefined;
	/**
	 * The child `start` resolves to, when `null` a closed child with no output.
	 */
	create_child: ((call: MockSpawnCall) => SpawnChild) | null;
	readonly finds: Array<string>;
	readonly finds_in: Array<{ dir: FsReadDir; name: string }>;
	readonly calls: Array<MockSpawnCall>;
	/**
	 * Restores the defaults and forgets every find and call.
	 */
	reset: () => void;
}

const LOCAL_BIN = 'node_modules/.bin/';

const OK_RESULT: SpawnResult = { kind: 'exited', code: 0 };

const NO_ERROR = (): undefined => undefined;

const NOT_AVAILABLE = (): boolean => false;

/**
 * Creates a mock `SpawnChild`, closed with exit 0 and with no output unless overridden.
 */
export const create_mock_child = (overrides?: Partial<SpawnChild>): SpawnChild => ({
	pid: 1,
	closed: Promise.resolve(OK_RESULT),
	stdout: null,
	stderr: null,
	stdin: null,
	net: {
		fetch: async () => {
			throw Error('mock SpawnChild.net.fetch not set');
		},
		narrow: () => {
			throw Error('mock SpawnChild.net.narrow not set');
		}
	},
	kill: () => true,
	[Symbol.asyncDispose]: async () => undefined,
	...overrides
});

/**
 * A child's output stream fed by hand, ending when the test says.
 */
export interface MockSpawnStream {
	stream: AsyncIterable<Uint8Array<ArrayBuffer>>;
	push: (chunk: Uint8Array<ArrayBuffer>) => void;
	end: () => void;
}

/**
 * Creates a `MockSpawnStream`.
 */
export const create_mock_stream = (): MockSpawnStream => {
	const queue: Array<Uint8Array<ArrayBuffer>> = [];
	let ended = false;
	let wake: (() => void) | null = null;
	const notify = (): void => {
		wake?.();
		wake = null;
	};
	return {
		stream: (async function* () {
			for (;;) {
				while (queue.length > 0) yield queue.shift()!;
				if (ended) return;
				await new Promise<void>((resolve) => {
					wake = resolve;
				});
			}
		})(),
		push: (chunk) => {
			queue.push(chunk);
			notify();
		},
		end: () => {
			ended = true;
			notify();
		}
	};
};

/**
 * Creates a mock `Spawn`, whose `narrow` throws, whose `find_in` finds nothing until
 * `available_in` says so, and whose programs' `out` throws
 * until `out_result` is set, so code reaching an op the test didn't expect fails loudly.
 */
export const create_mock_spawn = (): MockSpawn => {
	const to_result = async (call: MockSpawnCall, error: Error | undefined): Promise<SpawnResult> => {
		mock.calls.push(call);
		if (error !== undefined) throw error;
		return typeof mock.result === 'function' ? mock.result(call) : mock.result;
	};
	const create_program = (
		name: string,
		program_options: SpawnProgramOptions | undefined,
		path = '/mock/' + name
	): SpawnProgram => ({
		name,
		path,
		run: async (args, options) => {
			const call: MockSpawnCall = { method: 'run', name, args, options, program_options };
			return to_result(call, mock.run_error(call));
		},
		out: async (args, options) => {
			if (mock.out_result === null) throw Error(`mock SpawnProgram.out not set: ${name}`);
			const call: MockSpawnCall = { method: 'out', name, args, options, program_options };
			mock.calls.push(call);
			return mock.out_result(call);
		},
		out_bytes: async (args, options) => {
			if (mock.out_bytes_result === null) {
				throw Error(`mock SpawnProgram.out_bytes not set: ${name}`);
			}
			const call: MockSpawnCall = { method: 'out_bytes', name, args, options, program_options };
			mock.calls.push(call);
			return mock.out_bytes_result(call);
		},
		start: async (args, options) => {
			const call: MockSpawnCall = { method: 'start', name, args, options, program_options };
			const result = await to_result(call, mock.start_error(call));
			return mock.create_child?.(call) ?? create_mock_child({ closed: Promise.resolve(result) });
		}
	});
	const find = (name: string, options?: SpawnProgramOptions): SpawnProgram | null => {
		mock.finds.push(name);
		const error = mock.find_error(name);
		if (error !== undefined) throw error;
		return mock.available(name) ? create_program(name, options) : null;
	};
	const find_in = (
		dir: FsReadDir,
		name: string,
		options?: SpawnProgramOptions
	): SpawnProgram | null => {
		mock.finds_in.push({ dir, name });
		const error = mock.find_error(name);
		if (error !== undefined) throw error;
		return mock.available_in(dir, name)
			? create_program(name, options, `${dir.path}/${name}`)
			: null;
	};
	const mock: MockSpawn = {
		available: (name) => name.startsWith(LOCAL_BIN),
		available_in: NOT_AVAILABLE,
		result: OK_RESULT,
		out_result: null,
		out_bytes_result: null,
		find_error: NO_ERROR,
		run_error: NO_ERROR,
		start_error: NO_ERROR,
		create_child: null,
		finds: [],
		finds_in: [],
		calls: [],
		find,
		program: (name, options) => {
			const program = find(name, options);
			if (!program) {
				throw new SpawnError('not_found', name, { cause: new Error(`no program ${name}`) });
			}
			return program;
		},
		find_in,
		program_in: (dir, name, options) => {
			const program = find_in(dir, name, options);
			if (!program) {
				throw new SpawnError('not_found', name, {
					cause: new Error(`no program ${name} beneath ${dir.path}`)
				});
			}
			return program;
		},
		narrow: () => {
			throw Error('mock Spawn.narrow not set');
		},
		reset: () => {
			mock.available = (name) => name.startsWith(LOCAL_BIN);
			mock.available_in = NOT_AVAILABLE;
			mock.result = OK_RESULT;
			mock.out_result = null;
			mock.out_bytes_result = null;
			mock.find_error = NO_ERROR;
			mock.run_error = NO_ERROR;
			mock.start_error = NO_ERROR;
			mock.create_child = null;
			mock.finds.length = 0;
			mock.finds_in.length = 0;
			mock.calls.length = 0;
		}
	};
	return mock;
};

/**
 * The spawn host module with `spawn` a mock, for a test of a task, the composition root that imports it:
 * `vi.mock('#lib/spawn.ts', async () => (await import('./spawn_mocks.ts')).create_mock_spawn_module())`.
 */
export const create_mock_spawn_module = (): typeof import('#lib/spawn.ts') => ({
	spawn: create_mock_spawn()
});

/**
 * The mocked `spawn`, in a test that mocks `#lib/spawn.ts` with `create_mock_spawn_module`.
 */
export const get_mock_spawn = async (): Promise<MockSpawn> =>
	(await import('#lib/spawn.ts')).spawn as unknown as MockSpawn;
