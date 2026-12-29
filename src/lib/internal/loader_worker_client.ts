/**
 * The loader's side of its worker, which does everything the loader does with the Svelte config.
 *
 * The loader's hooks are sync, registered with `registerHooks` in the thread that loads,
 * and the config is read through Vite and Svelte's preprocessors, which are async.
 * So a hook that needs the config posts a request to a worker thread, started on the first
 * such request, and blocks on `Atomics.wait` until the worker answers, reading the answer with
 * `receiveMessageOnPort`. Only data crosses: the request names the module, with its source for
 * a component or a runes module, and the answer is the module's source or the error that loading it
 * threw.
 *
 * The worker is `unref`'d, so it never keeps a process alive. It answers a failure like a success,
 * but it can't answer when what it runs never settles, such as a preprocessor, or when it dies
 * before it can, such as out of memory, so the wait is bounded (`LOADER_WORKER_TIMEOUT_MS`).
 *
 * Node runs a process's `--import` preloads in its file workers too, so when the loader is
 * registered by `--import` the worker loads through the same hooks as the thread that started it,
 * and a preload of the process's own runs there again, its side effects included. One that ends
 * the worker fails the load, unless this module hasn't run there yet, as when the preload comes
 * before the loader's or a program registered the hooks itself: then the load waits out the timeout.
 * Hooks a program registers itself with `registerHooks` cover only that thread. A hook in the
 * worker that needs the config can't ask a worker of its own: it calls the handler the worker sets
 * here, which answers only what needs no async work, once the config has loaded, and refuses
 * the rest.
 *
 * @module
 */

import {
	isMainThread,
	MessageChannel,
	receiveMessageOnPort,
	Worker,
	workerData,
	type MessagePort
} from 'node:worker_threads';

/** A module the loader needs the Svelte config to load. */
export type LoaderWorkerRequest =
	| { kind: 'svelte'; filename: string; source: string }
	| { kind: 'svelte_module'; filename: string; source: string }
	| { kind: 'app_paths' }
	| { kind: 'app_env' }
	| { kind: 'app_env_vars'; specifier: string; visibility: 'public' | 'private' };

/**
 * An error as data, which crosses the thread boundary where an `Error`'s custom properties, like
 * Svelte's `code`, `frame`, and `position`, wouldn't.
 */
export interface LoaderWorkerError {
	/**
	 * The nearest builtin error class on the error's prototype chain, which its `name` may not be.
	 */
	error_class: LoaderWorkerErrorClass;
	name: string;
	message: string;
	stack: string | undefined;
	/** The error's other own enumerable properties that clone. */
	properties: Record<string, unknown>;
	cause: LoaderWorkerThrown | undefined;
	/** An `AggregateError`'s `errors`. */
	errors: Array<LoaderWorkerThrown> | undefined;
}

/** What a load threw: an error as data, or a value that clones. */
export type LoaderWorkerThrown = { error: LoaderWorkerError } | { value: unknown };

export type LoaderWorkerAnswer =
	{ id: number; ok: true; source: string } | { id: number; ok: false; thrown: LoaderWorkerThrown };

export interface LoaderWorkerMessage {
	id: number;
	request: LoaderWorkerRequest;
}

/** What the worker gets from the thread that starts it, under `LOADER_WORKER_DATA_KEY`. */
export interface LoaderWorkerData {
	port: MessagePort;
	/**
	 * The worker's signals: `STATE_ANSWERED` set to `1` after it posts an answer or exits,
	 * and `STATE_EXITED` set to `1` with its code at `STATE_EXIT_CODE` when it exits.
	 */
	state: Int32Array;
}

const LOADER_WORKER_DATA_KEY = '@fuzdev/gro/loader_worker';

export const STATE_ANSWERED = 0;
const STATE_EXITED = 1;
const STATE_EXIT_CODE = 2;
const STATE_LENGTH = 3;

/**
 * How long a request waits for the worker's answer. The first request's wait covers starting the
 * worker and resolving the Vite config.
 */
export const LOADER_WORKER_TIMEOUT_MS = 60_000;

/** The worker's data when this thread is the loader's worker, otherwise `null`. */
export const loader_worker_data: LoaderWorkerData | null =
	!isMainThread &&
	typeof workerData === 'object' &&
	workerData !== null &&
	LOADER_WORKER_DATA_KEY in workerData
		? (workerData as Record<typeof LOADER_WORKER_DATA_KEY, LoaderWorkerData>)[
				LOADER_WORKER_DATA_KEY
			]
		: null;

/** The module a request loads, for messages. */
export const to_loader_worker_request_label = (request: LoaderWorkerRequest): string => {
	switch (request.kind) {
		case 'svelte':
		case 'svelte_module':
			return request.filename;
		case 'app_paths':
			return '$app/paths';
		case 'app_env':
			return '$app/env';
		case 'app_env_vars':
			return request.specifier;
	}
};

/**
 * The refusal of a module that needs the Svelte config before the worker has loaded it, such as one
 * the Vite config imports.
 */
export const to_config_loading_error = (request: LoaderWorkerRequest): Error =>
	Error(
		`${to_loader_worker_request_label(request)} needs the Svelte config, which is still loading: the Vite config's imports reach it`
	);

const to_loader_worker_exited_error = (
	code: number | undefined,
	request: LoaderWorkerRequest,
	cause: unknown
): Error =>
	Error(
		`Gro's loader worker exited with code ${code} before loading ${to_loader_worker_request_label(request)}`,
		cause === undefined ? undefined : { cause }
	);

/**
 * Tells the thread that started the worker that it's exiting, waking a request in flight.
 * Any answer must be posted first, as a request that sees the exit and no answer fails.
 */
export const signal_loader_worker_exit = (state: Int32Array, code: number): void => {
	Atomics.store(state, STATE_EXIT_CODE, code);
	Atomics.store(state, STATE_EXITED, 1);
	Atomics.store(state, STATE_ANSWERED, 1);
	Atomics.notify(state, STATE_ANSWERED);
};

/** The classes an error is rebuilt as, so a `TypeError` is one, as `instanceof` sees it and as it prints. */
const ERROR_CLASSES = {
	Error,
	EvalError,
	RangeError,
	ReferenceError,
	SyntaxError,
	TypeError,
	URIError,
	AggregateError
} as const;

export type LoaderWorkerErrorClass = keyof typeof ERROR_CLASSES;

const ERROR_CLASS_NAMES = Object.keys(ERROR_CLASSES) as Array<LoaderWorkerErrorClass>;

/**
 * A bound on the prototype chain's walk, which a Proxy's `getPrototypeOf` can make endless,
 * past which a class crosses as `Error`.
 */
const PROTOTYPE_DEPTH_MAX = 64;

/** By the prototype chain, not the `name`, which a subclass or a caller may set to anything. */
const to_error_class = (error: Error): LoaderWorkerErrorClass => {
	let proto = Object.getPrototypeOf(error);
	for (let depth = 0; proto !== null && depth < PROTOTYPE_DEPTH_MAX; depth++) {
		const found = ERROR_CLASS_NAMES.find((name) => ERROR_CLASSES[name].prototype === proto);
		if (found) return found;
		proto = Object.getPrototypeOf(proto);
	}
	return 'Error';
};

/**
 * A clone of `value`, or `null` when it doesn't clone. The clone is what crosses, since a value whose
 * getters or traps answer once can fail to clone again as the answer is posted.
 */
const to_clone = (value: unknown): { value: unknown } | null => {
	try {
		return { value: structuredClone(value) };
	} catch {
		return null;
	}
};

/** How deep the causes and `errors` nest, as a cause chain or an `AggregateError`'s `errors` can loop. */
const THROWN_DEPTH_MAX = 8;
/** How many thrown values one answer carries, as an `errors` can hold itself many times over. */
const THROWN_VALUES_MAX = 1000;

/** What a getter that throws hides is `undefined`, so the rest of the error still crosses. */
const read = (error: Error, key: 'name' | 'message' | 'stack' | 'cause' | 'errors'): unknown => {
	try {
		return (error as unknown as Record<string, unknown>)[key];
	} catch {
		return undefined;
	}
};

/** `name`, `message`, and `stack` can be set to anything, so they cross as text, which always clones. */
const to_text = (value: unknown): string => {
	if (value === undefined) return '';
	try {
		return String(value); // eslint-disable-line @typescript-eslint/no-base-to-string
	} catch {
		return ''; // like an object with no `toString`
	}
};

/**
 * What a load threw, as data that crosses to the thread that asked. Whatever the value, it doesn't
 * throw and its result clones, since otherwise that thread can wait out the timeout.
 * Causes and `errors` past `THROWN_DEPTH_MAX` or `THROWN_VALUES_MAX` are dropped.
 */
export const to_loader_worker_thrown = (thrown: unknown): LoaderWorkerThrown => {
	let count = 0;
	const to_thrown = (value: unknown, depth: number): LoaderWorkerThrown => {
		count++;
		if (!(value instanceof Error)) {
			return to_clone(value) ?? { value: to_text(value) };
		}
		const properties: Record<string, unknown> = {};
		for (const key of Object.keys(value)) {
			if (key === 'name' || key === 'message' || key === 'stack' || key === 'cause') continue;
			try {
				const property = (value as unknown as Record<string, unknown>)[key];
				const cloned = to_clone(property); // a function doesn't clone
				if (cloned !== null) properties[key] = cloned.value;
			} catch {
				// a getter that throws, left out as in `read`
			}
		}
		const nests = depth < THROWN_DEPTH_MAX;
		const raw_cause = read(value, 'cause');
		const cause =
			raw_cause === undefined || !nests || count >= THROWN_VALUES_MAX
				? undefined
				: to_thrown(raw_cause, depth + 1);
		const raw_errors = value instanceof AggregateError && nests ? read(value, 'errors') : undefined;
		let errors: Array<LoaderWorkerThrown> | undefined;
		if (Array.isArray(raw_errors)) {
			errors = [];
			for (const e of raw_errors as Array<unknown>) {
				if (count >= THROWN_VALUES_MAX) break;
				errors.push(to_thrown(e, depth + 1));
			}
		}
		const stack = read(value, 'stack');
		return {
			error: {
				error_class: to_error_class(value),
				name: to_text(read(value, 'name')),
				message: to_text(read(value, 'message')),
				stack: stack === undefined ? undefined : to_text(stack),
				properties,
				cause,
				errors
			}
		};
	};
	try {
		return to_thrown(thrown, 0);
	} catch (error) {
		// a Proxy's trap threw
		return to_thrown(Error(to_text(error)), 0);
	}
};

/**
 * Rebuilds what a load threw, an `Error` of the nearest builtin class on the original's
 * prototype chain, with what `LoaderWorkerError` holds of it.
 */
export const from_loader_worker_thrown = (thrown: LoaderWorkerThrown): unknown => {
	if (!('error' in thrown)) return thrown.value;
	const { error_class, name, message, stack, properties, cause, errors } = thrown.error;
	const options = cause === undefined ? undefined : { cause: from_loader_worker_thrown(cause) };
	const error =
		error_class === 'AggregateError'
			? new AggregateError((errors ?? []).map(from_loader_worker_thrown), message, options)
			: new ERROR_CLASSES[error_class](message, options);
	Object.assign(error, properties);
	// own properties, as Svelte's errors set them, so they print as the original did
	if (name !== ERROR_CLASSES[error_class].prototype.name) {
		Object.defineProperty(error, 'name', {
			value: name,
			writable: true,
			enumerable: false,
			configurable: true
		});
	}
	error.stack = stack;
	return error;
};

type NestedHandler = (request: LoaderWorkerRequest) => string;

let nested_handler: NestedHandler | null = null;

/**
 * Sets how the worker answers a request made inside it, by a hook loading a module the
 * Vite config, a preprocessor, or the env declarations import.
 */
export const set_loader_worker_nested_handler = (handler: NestedHandler): void => {
	nested_handler = handler;
};

/*

A preload can end the worker before `loader_worker.ts` runs, by throwing or by `process.exit`.
The loader's hooks import this module first when a preload registers them, so it answers the
request that started the worker. Once `loader_worker.ts` has run, its own handlers answer.

*/
if (loader_worker_data !== null) {
	const { port, state } = loader_worker_data;
	let uncaught: { error: unknown } | null = null;
	process.on('uncaughtExceptionMonitor', (error) => {
		uncaught = { error };
	});
	process.on('exit', (code) => {
		if (nested_handler !== null) return;
		const received = receiveMessageOnPort(port);
		if (received) {
			const { id, request } = received.message as LoaderWorkerMessage;
			const answer: LoaderWorkerAnswer = {
				id,
				ok: false,
				thrown: to_loader_worker_thrown(
					to_loader_worker_exited_error(code, request, uncaught?.error)
				)
			};
			port.postMessage(answer);
		}
		signal_loader_worker_exit(state, code);
	});
}

interface LoaderWorkerConnection {
	worker: Worker;
	port: MessagePort;
	state: Int32Array;
	/**
	 * How the worker exited, which this thread sees only between requests. It's the only sign of
	 * a worker that died without running an exit handler, as when it runs out of memory.
	 */
	exit: { code: number; error: unknown } | null;
}

let connection: LoaderWorkerConnection | null = null;
let next_id = 1;

const WORKER_URL = new URL(
	'./loader_worker' + (import.meta.url.endsWith('.ts') ? '.ts' : '.js'),
	import.meta.url
);

/**
 * The worker's Node options: the thread's without `--input-type`, with which Node refuses to start
 * a file worker (`ERR_INPUT_TYPE_NOT_ALLOWED`).
 *
 * It's `undefined`, inheriting the thread's, when they don't hold `--input-type`, since Node refuses
 * a list holding an option a worker can't take, like `--max-old-space-size`
 * (`ERR_WORKER_INVALID_EXEC_ARGV`), but not an inherited one. So the two together still fail,
 * as does an `--input-type` from `NODE_OPTIONS`, which `execArgv` doesn't show.
 */
const to_worker_exec_argv = (exec_argv: ReadonlyArray<string>): Array<string> | undefined => {
	const kept: Array<string> = [];
	for (let i = 0; i < exec_argv.length; i++) {
		const arg = exec_argv[i]!;
		if (arg === '--input-type') {
			i++;
		} else if (!arg.startsWith('--input-type=')) {
			kept.push(arg);
		}
	}
	return kept.length === exec_argv.length ? undefined : kept;
};

const start_loader_worker = (): LoaderWorkerConnection => {
	const { port1, port2 } = new MessageChannel();
	const state = new Int32Array(new SharedArrayBuffer(STATE_LENGTH * Int32Array.BYTES_PER_ELEMENT));
	const data: LoaderWorkerData = { port: port2, state };
	const worker = new Worker(WORKER_URL, {
		workerData: { [LOADER_WORKER_DATA_KEY]: data },
		transferList: [port2],
		execArgv: to_worker_exec_argv(process.execArgv)
	});
	worker.unref();
	port1.unref();
	const started: LoaderWorkerConnection = { worker, port: port1, state, exit: null };
	let error: unknown;
	worker.on('error', (e) => {
		error = e;
	});
	worker.on('exit', (code) => {
		started.exit = { code, error };
	});
	return started;
};

/**
 * Loads a module that needs the Svelte config, blocking until the worker answers.
 * What loading the module threw is thrown here, rebuilt from data.
 * @returns the module's source
 * @throws `Error` - when the worker exited or gave no answer in `LOADER_WORKER_TIMEOUT_MS`
 */
export const request_loader_worker = (request: LoaderWorkerRequest): string => {
	if (loader_worker_data !== null) {
		if (nested_handler === null) throw to_config_loading_error(request);
		return nested_handler(request);
	}
	if (connection) {
		const { exit, state } = connection;
		const code =
			Atomics.load(state, STATE_EXITED) === 1 ? Atomics.load(state, STATE_EXIT_CODE) : null;
		if (code !== null || exit) {
			throw to_loader_worker_exited_error(code ?? exit?.code, request, exit?.error);
		}
	}
	connection ??= start_loader_worker();
	const { port, state } = connection;
	const id = next_id++;
	const message: LoaderWorkerMessage = { id, request };
	Atomics.store(state, STATE_ANSWERED, 0);
	port.postMessage(message);
	const deadline = performance.now() + LOADER_WORKER_TIMEOUT_MS;
	for (;;) {
		// read before the port, since the worker posts its last answer before it signals its exit
		const exited = Atomics.load(state, STATE_EXITED) === 1;
		const received = receiveMessageOnPort(port);
		if (received) {
			const answer = received.message as LoaderWorkerAnswer;
			// an answer to an earlier request that timed out
			if (answer.id !== id) continue;
			if (!answer.ok) throw from_loader_worker_thrown(answer.thrown);
			return answer.source;
		}
		if (exited) {
			throw to_loader_worker_exited_error(
				Atomics.load(state, STATE_EXIT_CODE),
				request,
				connection.exit?.error
			);
		}
		const remaining = deadline - performance.now();
		if (remaining <= 0 || Atomics.wait(state, STATE_ANSWERED, 0, remaining) === 'timed-out') {
			throw Error(
				`Gro's loader worker gave no answer in ${LOADER_WORKER_TIMEOUT_MS / 1000}s while loading ${to_loader_worker_request_label(request)}: a preprocessor may never have settled, or the worker ran out of memory`
			);
		}
		Atomics.store(state, STATE_ANSWERED, 0);
	}
};
