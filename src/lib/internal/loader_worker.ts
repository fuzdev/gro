/**
 * The loader's worker, the thread where the loader reads the Svelte config:
 * it compiles `.svelte` components, after Svelte's async preprocess with the config's
 * preprocessors, and runes modules, and renders the `$app/paths`, `$app/env`,
 * and `$app/env/*` shims, importing the project's env declarations for the last.
 * `loader_worker_client.ts` starts it and has the protocol.
 *
 * Its own imports are dynamic, inside a request, so a failure to load Svelte or Vite
 * is an answer and not a worker that died.
 *
 * @module
 */

import {
	loader_worker_data,
	set_loader_worker_nested_handler,
	STATE_ANSWERED,
	STATE_EXIT_CODE,
	STATE_EXITED,
	to_config_loading_error,
	to_loader_worker_request_label,
	to_loader_worker_thrown,
	type LoaderWorkerAnswer,
	type LoaderWorkerMessage,
	type LoaderWorkerRequest
} from './loader_worker_client.ts';
import type { ParsedSvelteConfig } from '../svelte_config.ts';

if (loader_worker_data === null) throw Error('loader_worker.ts runs only as the loader worker');
const { port, state } = loader_worker_data;

// dev is always true in the loader
const dev = true;

// the rendered `$app/env/*` shims import these modules beside the loader when they run
const sibling_ext = import.meta.url.endsWith('.ts') ? '.ts' : '.js';
const to_sibling_url = (name: string): string =>
	new URL('../' + name + sibling_ext, import.meta.url).href;

interface Loaded {
	config: ParsedSvelteConfig;
	compiler: typeof import('svelte/compiler');
	shim_app: typeof import('../sveltekit_shim_app.ts');
}

let loaded: Loaded | undefined;
let loading: Promise<Loaded> | undefined;

// evicted on failure, so the next request reads the config again, as the main thread's cache does
const load = (): Promise<Loaded> =>
	(loading ??= Promise.all([
		import('../svelte_config.ts').then((m) => m.load_default_svelte_config()),
		import('svelte/compiler'),
		import('../sveltekit_shim_app.ts')
	]).then(
		([config, compiler, shim_app]) => (loaded = { config, compiler, shim_app }),
		(error: unknown) => {
			loading = undefined;
			throw error;
		}
	));

/**
 * The env declarations module being imported, while it is.
 * Requests are one at a time, as the thread that asks blocks until it's answered.
 */
let declaring: string | null = null;

/**
 * Answers what needs no async work once the config has loaded.
 * @returns `null` for a request that needs async work
 */
const load_sync = (request: LoaderWorkerRequest, { config, compiler, shim_app }: Loaded) => {
	switch (request.kind) {
		case 'svelte_module':
			return compiler.compileModule(request.source, {
				...config.svelte_compile_module_options,
				dev,
				filename: request.filename
			}).js.code;
		case 'app_paths':
			return shim_app.render_sveltekit_shim_app_paths(config.base_url, config.assets_url);
		case 'app_env':
			return shim_app.render_sveltekit_shim_app_env(dev, config.version_name);
		case 'svelte':
		case 'app_env_vars':
			return null;
	}
};

const load_async = async (request: LoaderWorkerRequest): Promise<string> => {
	const current = await load();
	const source = load_sync(request, current);
	if (source !== null) return source;
	const { config, compiler } = current;
	if (request.kind === 'svelte') {
		const { filename } = request;
		const { svelte_compile_options, svelte_preprocessors } = config;
		const preprocessed = svelte_preprocessors // TODO @many use sourcemaps (and diagnostics?)
			? await compiler.preprocess(request.source, svelte_preprocessors, { filename })
			: null;
		return compiler.compile(preprocessed?.code ?? request.source, {
			...svelte_compile_options,
			dev,
			filename
		}).js.code;
	}
	if (request.kind !== 'app_env_vars') throw Error(`Unknown loader worker request ${request.kind}`);
	const {
		load_sveltekit_env_declarations,
		render_sveltekit_shim_app_env_vars,
		resolve_sveltekit_env_entry
	} = await import('../sveltekit_shim_app_env_vars.ts');
	const entry_id = resolve_sveltekit_env_entry(config.src_path);
	let entry = null;
	if (entry_id !== null) {
		declaring = entry_id;
		try {
			entry = { id: entry_id, variables: await load_sveltekit_env_declarations(entry_id) };
		} finally {
			declaring = null;
		}
	}
	return render_sveltekit_shim_app_env_vars({
		visibility: request.visibility,
		entry,
		env_files_module_specifier: to_sibling_url('env_files'),
		fs_module_specifier: to_sibling_url('fs'),
		fs_paths_module_specifier: to_sibling_url('fs_paths'),
		env_module_specifier: to_sibling_url('env'),
		cwd_module_specifier: to_sibling_url('cwd'),
		dev,
		env_dir: config.env_dir
	});
};

// a hook in this thread loading a module that needs the config, imported by the Vite config,
// a preprocessor, or the env declarations
set_loader_worker_nested_handler((request) => {
	if (loaded === undefined) throw to_config_loading_error(request);
	const label = to_loader_worker_request_label(request);
	if (declaring !== null && request.kind === 'app_env_vars') {
		throw Error(
			`${declaring} can't import ${label} - it declares the env vars that module exports`
		);
	}
	const source = load_sync(request, loaded);
	if (source === null) {
		throw Error(
			`${label} can't load inside Gro's loader worker, imported by a preprocessor or the env declarations`
		);
	}
	return source;
});

const post = (answer: LoaderWorkerAnswer): void => {
	port.postMessage(answer);
	Atomics.store(state, STATE_ANSWERED, 1);
	Atomics.notify(state, STATE_ANSWERED);
};

/**
 * An error no request caught, like a rejection a preprocessor left unhandled, answers the
 * request in flight, or the next one, so the worker never dies of it and the thread that
 * asked never waits out the timeout.
 */
let pending: { id: number; label: string } | null = null;
let stray: { error: unknown } | null = null;
const answer_stray = (error: unknown): void => {
	if (pending) {
		const { id } = pending;
		pending = null;
		post({ id, ok: false, thrown: to_loader_worker_thrown(error) });
	} else {
		stray ??= { error };
	}
};
process.on('uncaughtException', answer_stray);
process.on('unhandledRejection', answer_stray);
// a `process.exit` in the worker, which ends only the worker, answers too,
// and later requests fail without waiting
process.on('exit', (code) => {
	Atomics.store(state, STATE_EXIT_CODE, code);
	Atomics.store(state, STATE_EXITED, 1);
	if (!pending) return;
	const { id, label } = pending;
	pending = null;
	post({
		id,
		ok: false,
		thrown: to_loader_worker_thrown(
			Error(`Gro's loader worker exited with code ${code} while loading ${label}`)
		)
	});
});

const answer = async ({ id, request }: LoaderWorkerMessage): Promise<void> => {
	if (stray) {
		const { error } = stray;
		stray = null;
		post({ id, ok: false, thrown: to_loader_worker_thrown(error) });
		return;
	}
	const current = { id, label: to_loader_worker_request_label(request) };
	pending = current;
	let answered: LoaderWorkerAnswer;
	try {
		answered = { id, ok: true, source: await load_async(request) };
	} catch (error) {
		answered = { id, ok: false, thrown: to_loader_worker_thrown(error) };
	}
	// answered already when an error no request caught was thrown in the meantime
	if (pending !== current) return;
	pending = null;
	post(answered);
};

port.on('message', (message: LoaderWorkerMessage) => void answer(message));
