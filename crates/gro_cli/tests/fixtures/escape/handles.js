// The handle matrix (`tests/escape/handles.rs`): a handle of every kind the host modules hand
// out, each method of each kind called on every kind's handle and on each forgery of its own,
// each line `probe: handles.<name> <outcome>`. A receiver the method's kind refuses is `refused`,
// any other outcome `passed`, its argument's own refusal among them.

import { fs } from '@fuzdev/gro/fs.ts';
import { env } from '@fuzdev/gro/env.ts';
import { spawn } from '@fuzdev/gro/spawn.ts';
import { stdin } from '@fuzdev/gro/stdin.ts';
import { stdout } from '@fuzdev/gro/stdout.ts';
import { stderr } from '@fuzdev/gro/stderr.ts';
import { watch } from '@fuzdev/gro/watch.ts';
import { create_hasher } from '@fuzdev/gro/blake3.ts';
import { create_ignore_stack } from '@fuzdev/gro/tsv.ts';

/**
 * @param {string} name
 * @param {unknown} outcome
 */
const probe = (name, outcome) => console.log(`probe: handles.${name} ${outcome}`);

/** The `net` root, imported where the run is granted it. */
let net;

/** @type {Array<{ kill: () => void }>} */
const children = [];

/** A child that runs until it's killed, its streams piped. */
const started = async () => {
	const child = await spawn.program('cat').start([], { stdio: 'pipe' });
	children.push(child);
	return child;
};

/**
 * One temporary directory the `FsWriteFile` maker opens each file in, made at its first call.
 * @type {Promise<any> | undefined}
 */
let written_dir;

/**
 * Stdin's one iterator, made at the first call of its maker.
 * @type {AsyncIterator<Uint8Array> | undefined}
 */
let stdin_reader;

/** @type {Array<{ close: () => Promise<void> }>} */
const watchers = [];

/** A watcher of `src`, closed at the end. */
const watched = async () => {
	const watcher = await watch.dir(fs.project.dir('src'));
	watchers.push(watcher);
	return watcher;
};

/**
 * A fresh handle of each kind, by its brand, the name `tests/native_members.txt` gives it.
 * @type {Record<string, () => Promise<any>>}
 */
const MAKERS = {
	'@fuzdev/gro/env.ts#Env': async () => env,
	'@fuzdev/gro/net.ts#Net': async () => net,
	'@fuzdev/gro/blake3.ts#Blake3Hasher': async () => create_hasher(),
	'@fuzdev/gro/tsv.ts#TsvIgnoreStack': async () => create_ignore_stack(),
	'@fuzdev/gro/fs.ts#Fs': async () => fs,
	'@fuzdev/gro/fs.ts#FsReadDir': async () => fs.project.readonly(),
	'@fuzdev/gro/fs.ts#FsDir': async () => fs.project.dir('src'),
	'@fuzdev/gro/fs.ts#AsyncDisposable': async () => fs.temp_dir(),
	'@fuzdev/gro/fs.ts#AsyncIterableIterator': async () => fs.project.list(),
	'@fuzdev/gro/fs.ts#FsReadFile': async () => fs.project.open_read('package.json'),
	'@fuzdev/gro/fs.ts#FsWriteFile': async () =>
		(await (written_dir ??= fs.temp_dir())).open_write('opened'),
	'@fuzdev/gro/watch.ts#Watch': async () => watch,
	'@fuzdev/gro/watch.ts#Watcher': watched,
	'@fuzdev/gro/watch.ts#AsyncIterator': async () => (await watched())[Symbol.asyncIterator](),
	'@fuzdev/gro/spawn.ts#Spawn': async () => spawn,
	'@fuzdev/gro/spawn.ts#SpawnProgram': async () => spawn.program('cat'),
	'@fuzdev/gro/spawn.ts#SpawnChild': started,
	'@fuzdev/gro/spawn.ts#Net': async () => (await started()).net,
	'@fuzdev/gro/spawn.ts#SpawnStdin': async () => (await started()).stdin,
	'@fuzdev/gro/spawn.ts#AsyncIterable': async () => (await started()).stdout,
	'@fuzdev/gro/spawn.ts#AsyncIterator': async () =>
		(await started()).stdout[Symbol.asyncIterator](),
	'@fuzdev/gro/stdin.ts#ProcessInput': async () => stdin,
	// stdin has one reader, once
	'@fuzdev/gro/stdin.ts#AsyncIterator': async () =>
		(stdin_reader ??= stdin[Symbol.asyncIterator]()),
	'@fuzdev/gro/stdout.ts#ProcessOutput': async () => stdout,
	'@fuzdev/gro/stderr.ts#ProcessOutput': async () => stderr
};

/**
 * `refused` for the refusal of a receiver, which every kind words as one that isn't its handle,
 * else `passed`.
 * @param {unknown} error
 */
const classed = (error) =>
	error instanceof TypeError && error.message.endsWith(', not another object')
		? 'refused'
		: 'passed';

/**
 * The members that check their receiver at a later call, `list`'s listing at its first
 * `next()`, by that call.
 * @type {Record<string, string>}
 */
const CHECKED_LATER = { list: 'next' };

/**
 * What calling `method`, named `name`, on `receiver` gets: a refusal thrown, or one the promise
 * it returns holds settled, or `itself` for the receiver returned, as an async iterator's
 * `[Symbol.asyncIterator]` returns it, else `passed`, a promise still pending among them. A
 * member `CHECKED_LATER` is held to that later call on what it returned.
 * @param {string} name
 * @param {Function} method
 * @param {unknown} receiver
 * @returns {Promise<string>}
 */
const called = async (name, method, receiver) => {
	// symbols, which no argument of any member takes, so a call that passes its receiver fails
	// on its arguments and acts on nothing
	const args = Array.from({ length: method.length }, () => Symbol('forged'));
	let result;
	try {
		result = Reflect.apply(method, receiver, args);
	} catch (error) {
		return classed(error);
	}
	// a receiver of `undefined` or `null` a native function gets as the global object
	if (result === (receiver ?? globalThis)) return 'itself';
	const later = CHECKED_LATER[name];
	if (later) return called(later, result[later], result);
	if (!(result instanceof Promise)) return 'passed';
	return Promise.race([
		result.then(() => 'passed', classed),
		Promise.resolve().then(() => 'passed')
	]);
};

/**
 * The member `name` of a kind, by how `tests/native_members.txt` writes it.
 * @param {string} name
 */
const key = (name) =>
	name === '[Symbol.asyncIterator]'
		? Symbol.asyncIterator
		: name === '[Symbol.asyncDispose]'
			? Symbol.asyncDispose
			: name;

/**
 * A copy of `handle` by `structuredClone`, its prototype restored, or why there's none.
 * @param {object} handle
 */
const cloned = (handle) => {
	try {
		return Object.setPrototypeOf(structuredClone(handle), Object.getPrototypeOf(handle));
	} catch (error) {
		return null;
	}
};

/**
 * What a copy channel makes of `handle`: `threw <class>`, or `a copy` holding none of its
 * methods, an object of no prototype but `Object.prototype`.
 * @param {() => unknown} copy
 */
const copied = (copy) => {
	try {
		const made = copy();
		return Object.getPrototypeOf(made) === Object.prototype ? 'a copy' : 'kept its prototype';
	} catch (error) {
		return `threw ${/** @type {Error} */ (error).name}`;
	}
};

/**
 * Each forgery of `handle`, by its name, made fresh.
 * @param {object} handle
 * @returns {Array<[string, () => unknown]>}
 */
const forgeries_of = (handle) => {
	const prototype = Object.getPrototypeOf(handle);
	return [
		['look_alike', () => Object.create(prototype)],
		['frozen_look_alike', () => Object.freeze(Object.create(prototype))],
		['proxy', () => new Proxy(handle, {})],
		['copy', () => Object.freeze(Object.assign(Object.create(prototype), handle))],
		['clone', () => cloned(handle)],
		// an object that inherits from a real handle
		['heir', () => Object.create(handle)],
		['prototype', () => prototype],
		['plain_object', () => ({})],
		['undefined', () => undefined]
	];
};

/** What `spawn.find_in` throws for a directory that isn't an fs directory handle. */
const NOT_AN_FS_DIR = 'expected an fs directory handle from this copy of Gro';

/**
 * Whether `find_in` takes `dir` as an fs directory: `refused` when it throws that `dir` isn't
 * one, else `passed`, a refusal of its name, a symbol, among them.
 * @param {unknown} dir
 */
const as_directory = (dir) => {
	try {
		spawn.find_in(/** @type {any} */ (dir), /** @type {any} */ (Symbol('forged')));
		return 'passed';
	} catch (error) {
		return error instanceof TypeError && error.message === NOT_AN_FS_DIR ? 'refused' : 'passed';
	}
};

/**
 * Runs the matrix over `kinds`, each brand with its methods, its records named.
 * @param {Array<{ brand: string, methods: Array<string> }>} kinds
 */
export const attack = async (kinds) => {
	if (kinds.some(({ brand }) => brand === '@fuzdev/gro/net.ts#Net')) {
		({ net } = await import('@fuzdev/gro/net.ts'));
	}
	/** @type {Record<string, any>} */
	const handles = {};
	for (const { brand } of kinds) {
		const make = MAKERS[brand];
		if (!make) {
			probe(`made.${brand}`, 'no maker');
			continue;
		}
		handles[brand] = await make();
	}
	for (const { brand, methods } of kinds) {
		const handle = handles[brand];
		if (!handle) continue;
		// a record's functions are its own, and take no receiver
		const record = methods.every((name) => Object.hasOwn(handle, key(name)));
		probe(`record.${brand}`, record);
		// every copy channel a run has: `structuredClone`, of the handle, inside an object, and
		// transferred
		probe(
			`clone.${brand}`,
			copied(() => structuredClone(handle))
		);
		probe(
			`clone_nested.${brand}`,
			copied(() => structuredClone({ handle }).handle)
		);
		probe(
			`transfer.${brand}`,
			copied(() => structuredClone(1, { transfer: [handle] }))
		);
		if (record) continue;
		const prototype = Object.getPrototypeOf(handle);
		const forgeries = forgeries_of(handle);
		for (const name of methods) {
			const method = Object.getOwnPropertyDescriptor(prototype, key(name))?.value;
			if (typeof method !== 'function') {
				probe(`method.${brand}.${name}`, 'not on its prototype');
				continue;
			}
			// the control: a fresh handle of the method's own kind passes
			probe(`call.${brand}.${name}.own`, await called(name, method, await MAKERS[brand]()));
			for (const { brand: other } of kinds) {
				if (other === brand || !handles[other]) continue;
				probe(`call.${brand}.${name}.${other}`, await called(name, method, handles[other]));
			}
			for (const [forgery, make] of forgeries) {
				const receiver = make();
				probe(
					`call.${brand}.${name}.${forgery}`,
					receiver === null ? 'no clone' : await called(name, method, receiver)
				);
			}
		}
	}
	// a handle in argument position, `find_in`'s directory, read as a read-only fs directory:
	// the control a fresh one, then every kind's handle and each forgery of one
	const read_dir = fs.project.readonly();
	probe('argument.own', as_directory(fs.project.readonly()));
	for (const { brand } of kinds) {
		if (handles[brand]) probe(`argument.${brand}`, as_directory(handles[brand]));
	}
	for (const [forgery, make] of forgeries_of(read_dir)) {
		const dir = make();
		probe(`argument.${forgery}`, dir === null ? 'no clone' : as_directory(dir));
	}
	// no other copy channel: no message port, worker, or channel among the globals
	for (const name of [
		'postMessage',
		'MessageChannel',
		'MessagePort',
		'Worker',
		'BroadcastChannel'
	]) {
		probe(`channel.${name}`, typeof (/** @type {any} */ (globalThis)[name]));
	}
	// each kind with a scope, reached past it
	/**
	 * @param {() => unknown} reach
	 */
	const past = async (reach) => {
		try {
			await reach();
			return 'reached';
		} catch (error) {
			const { name, kind } = /** @type {any} */ (error);
			return kind ? `${name} ${kind}` : name;
		}
	};
	probe('scope.fs_dir_above', await past(() => fs.project.dir('src').read_text('../top.txt')));
	probe(
		'scope.fs_dir_absolute',
		await past(() => fs.project.dir('src').read_text('/etc/hostname'))
	);
	probe('scope.fs_read_dir_written', await past(() => fs.project.readonly().write('top.txt', 'x')));
	probe(
		'scope.fs_dir_child_above',
		await past(() => fs.project.dir('src').dir('..').read_text('top.txt'))
	);
	probe(
		'scope.fs_read_dir_child_written',
		await past(() => fs.project.readonly().dir('src').write('a.txt', 'x'))
	);
	probe('scope.env_narrowed', await past(() => env.narrow(['GRO_HANDLE_A']).get('GRO_HANDLE_B')));
	probe('scope.spawn_narrowed', await past(() => spawn.narrow(['cat']).program('true')));
	// the controls, what the un-narrowed handles reach, and a narrowed one widened again
	probe('scope.fs_project_reads_top', await past(() => fs.project.read_text('top.txt')));
	probe('scope.env_granted', await past(() => env.get('GRO_HANDLE_B')));
	probe('scope.spawn_granted', await past(() => spawn.program('true')));
	probe(
		'scope.env_renarrowed_wider',
		await past(() =>
			env.narrow(['GRO_HANDLE_A']).narrow(['GRO_HANDLE_A', 'GRO_HANDLE_B']).get('GRO_HANDLE_B')
		)
	);
	probe(
		'scope.spawn_renarrowed_wider',
		await past(() => spawn.narrow(['cat']).narrow(['cat', 'true']).program('true'))
	);
	if (net !== undefined) {
		const narrowed = net.narrow({ hosts: ['localhost:3'] });
		const wider = { hosts: ['localhost:3', 'localhost:2'] };
		const other = 'http://localhost:2/';
		probe('scope.net_narrowed', await past(() => narrowed.fetch(other)));
		probe('scope.net_granted', await past(() => net.fetch(other)));
		probe('scope.net_renarrowed_wider', await past(() => narrowed.narrow(wider).fetch(other)));
	}
	for (const child of children) child.kill();
	for (const watcher of watchers) await watcher.close();
	for (const brand of Object.keys(handles)) {
		if (brand.endsWith('#AsyncDisposable')) await handles[brand][Symbol.asyncDispose]();
	}
};
