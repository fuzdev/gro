// The oracle of the host modules' differential cases: runs each case in `cases.json` under
// this Node on the Node implementation in `src/lib`, and writes what each prints to
// `expected.json` (`node oracle.js --write`) or checks the file against it
// (`node oracle.js --check`, exit 1 naming what differs). `expected.json` is never edited by
// hand: gro's tests hold each builtin module to it, but where a case's `differs` names a
// value that differs by design.
//
// A case is a scenario in `cases/` named for its host module, run in a fresh process started
// in a copy of this directory under the OS temp directory, its symlinks copied as they are, so
// what a case writes never lands in the checkout, with the case's arguments, a `{cwd}` among
// them replaced by that copy, and an environment holding the case's `env` and nothing else,
// never the developer's, each `{cwd}` in a value replaced by that copy too. It prints one line
// of JSON and nothing on stderr. Its `flags` are `gro run`'s, the grants it runs with, and its
// `refused` the lines gro prints for what its rules refuse, neither of which Node has. Its
// `sockets` are paths, relative to the directory it starts in, where a unix socket listens while
// it runs, made by its runner here and by gro's tests alike, since git holds no socket. Its
// `scratch` is a directory, relative to that one, that its runner here and gro's tests alike
// make empty before it runs, but for the symlinks its `links` name, by name with their targets,
// and remove after, so a case that writes starts from the same tree on both. A scratch's
// `to_unnamed`, when it has one, is the name of one more symlink there, to a directory beside it
// whose name is the byte `ff`, which isn't UTF-8, so neither git nor JSON holds it. Its `input`
// is what it reads on stdin, empty without one.
//
// A kernel box that refuses unix sockets, like the one `gro test` runs its tools in, refuses
// making a case's socket with `EPERM`; `--check` skips that case there, naming it, and checks the
// rest, while `--write` never skips one.
//
// The cases need a user whose permissions the modes bind: the fs cases shut directories by mode
// and the seeded walks set modes, and the expectations are such a user's. Before any case runs,
// a fresh directory given mode `0o000` must refuse a listing, a probe rather than a uid check so
// a capability that reads past modes, as root's or a container's `CAP_DAC_OVERRIDE` does, fails
// it too; where it doesn't, `--write` and `--check` both exit 2 naming why: `--write` would
// record that user's answers, and `--check` would fail on them as a diff that names no cause.
//
// Both modes also hold the seeded fs walks to what `cases/fs_walk.js`'s header says they reach
// (`walk_census`), and exit 1 naming each thing no walk reaches, `--write` once the file is
// written.

import { spawnSync } from 'node:child_process';
import {
	chmodSync,
	cpSync,
	lstatSync,
	mkdirSync,
	mkdtempSync,
	readdirSync,
	readFileSync,
	realpathSync,
	rmSync,
	symlinkSync
} from 'node:fs';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { finish_oracle, read_oracle_mode } from '../../../../oracle_runner.js';
import {
	FINDINGS,
	label_tokens,
	ODD_PATHS,
	OUTCOMES,
	PATHS,
	RULES,
	TARGETS,
	VARIANTS,
	variant_of
} from './cases/fs_walk.js';
import { FOUND } from './cases/fs_walks_found.js';

const mode = read_oracle_mode();

/** Whether the modes bind this user: a fresh directory of mode `0o000` refuses a listing. */
const modes_bind = () => {
	const probe = mkdtempSync(join(tmpdir(), 'gro_host_modes_'));
	const shut = join(probe, 'shut');
	try {
		mkdirSync(shut, { mode: 0o755 });
		chmodSync(shut, 0o000);
		try {
			readdirSync(shut);
			return false;
		} catch (error) {
			if (/** @type {any} */ (error)?.code === 'EACCES') return true;
			throw error;
		} finally {
			chmodSync(shut, 0o755);
		}
	} finally {
		rmSync(probe, { recursive: true, force: true });
	}
};

if (!modes_bind()) {
	console.error(
		`a directory of mode 0o000 was listed, so this user's permissions aren't bound by the modes ` +
			`(root, or CAP_DAC_OVERRIDE): the cases that shut a directory or set a mode expect what ` +
			`Node does for a user they bind, so run the oracle as such a user`
	);
	process.exit(2);
}
const dir = realpathSync(import.meta.dirname);
const expected_path = join(dir, 'expected.json');

/** @typedef {{name: string, module: string, args: Array<string>, env?: Record<string, string>, sockets?: Array<string>, scratch?: Scratch, input?: string}} Case */
/** @typedef {{dir: string, links: Record<string, string>, to_unnamed?: string}} Scratch */

/** @type {Array<Case>} */
const cases = JSON.parse(readFileSync(join(dir, 'cases.json'), 'utf8'));

// where every case runs, a copy of this directory made below, removed in the `finally` that runs the cases
const temp = mkdtempSync(join(tmpdir(), 'gro_host_'));
const work = join(realpathSync(temp), 'host');

/** The cases `--check` skipped because their sockets couldn't be made, each with why. */
const skipped = new Map();

/** Removes the socket at `path` an earlier run left, and nothing else. */
const remove_socket = (/** @type {string} */ path) => {
	if (lstatSync(path, { throwIfNoEntry: false })?.isSocket()) rmSync(path);
};

/**
 * Listens on a unix socket at each of `paths`, relative to the copy.
 * @param {Array<string>} paths
 * @returns {Promise<() => Promise<void>>} what closes them and removes their files
 */
const listen = async (paths) => {
	/** @type {Array<[string, import('node:net').Server]>} */
	const servers = [];
	for (const path of paths) {
		const at = join(work, path);
		remove_socket(at);
		const server = createServer();
		await new Promise((resolve, reject) => {
			server.once('error', reject);
			server.listen(at, () => resolve(undefined));
		});
		servers.push([at, server]);
	}
	return async () => {
		for (const [at, server] of servers) {
			await new Promise((resolve) => server.close(() => resolve(undefined)));
			remove_socket(at);
		}
	};
};

/** The name of the directory a scratch's `to_unnamed` leads to, no string's. */
const UNNAMED = Buffer.from([0xff]);

/**
 * Makes `scratch`'s directory empty but for its links, or, without `make`, removes it.
 * @param {Scratch} scratch
 * @param {boolean} make
 */
const reset_scratch = (scratch, make) => {
	const at = join(work, scratch.dir);
	rmSync(at, { recursive: true, force: true });
	if (!make) return;
	mkdirSync(at);
	for (const [name, target] of Object.entries(scratch.links)) symlinkSync(target, join(at, name));
	if (scratch.to_unnamed !== undefined) {
		mkdirSync(Buffer.concat([Buffer.from(`${at}/`), UNNAMED]));
		symlinkSync(UNNAMED, join(at, scratch.to_unnamed));
	}
};

/**
 * Runs `test_case` under Node, returning its exit code and what it printed, parsed.
 * @param {Case} test_case
 */
const run = async (test_case) => {
	let close;
	try {
		close = await listen(test_case.sockets ?? []);
	} catch (error) {
		if (mode !== '--check' || /** @type {any} */ (error)?.code !== 'EPERM') throw error;
		skipped.set(test_case.name, String(error));
		return undefined;
	}
	if (test_case.scratch) reset_scratch(test_case.scratch, true);
	const args = test_case.args.map((arg) => (arg === '{cwd}' ? work : arg));
	const env = Object.fromEntries(
		Object.entries(test_case.env ?? {}).map(([name, value]) => [
			name,
			value.replaceAll('{cwd}', work)
		])
	);
	const result = spawnSync(process.execPath, [join(dir, 'on_node.js'), test_case.module, ...args], {
		cwd: work,
		env,
		input: test_case.input ?? '',
		encoding: 'utf8'
	});
	if (test_case.scratch) reset_scratch(test_case.scratch, false);
	await close();
	if (result.error || result.signal !== null || result.stderr !== '') {
		throw new Error(
			`the case ${test_case.name} didn't run cleanly under Node: ${result.error ?? result.signal ?? result.stderr}`
		);
	}
	return { code: result.status, output: JSON.parse(result.stdout) };
};

/** @type {Record<string, unknown>} */
const results = {};
try {
	cpSync(dir, work, { recursive: true, verbatimSymlinks: true });
	for (const test_case of cases) {
		const result = await run(test_case);
		if (result !== undefined) results[test_case.name] = result;
	}
} finally {
	rmSync(temp, { recursive: true, force: true });
}

/** The ops of a walk's step that write, for the census of what each kind of handle did. */
const WALK_WRITES = new Set([
	'mkdir',
	'write',
	'open_write',
	'rename',
	'copy',
	'remove',
	'symlink',
	'set_mode',
	'set_times',
	'sync',
	'kept_write'
]);

/** A walk's step as it prints: its index, its handle's name, its label, and how it ended. */
const WALK_STEP =
	/^(\d+) (\S+) (.*?): (skipped, (?:by design|a finding): (\S+)|(ok|rejected|threw)\b ?(\S*).*)$/;

/**
 * The ops the committed walks must try through a link out of the root (`fs_walk.js`'s `up` and
 * `abs`), each refused `outside_root`, by its variant: a read, a `write` that follows, and an
 * `open_write` that creates and follows, which the walk's invariants on `scratch/side.txt` then hold.
 */
const ESCAPES = ['read_text', 'write follow', 'open_write {"follow":true}'];

/**
 * The root's links out of it, as the walk makes them. A refusal through one counts as an escape
 * only until a step that writes names it, which may have made it again leading elsewhere.
 */
const LINKS_OUT = ['up', 'abs'];

/**
 * What the seeded walks reach that their header says they do, each a line naming what's missing:
 * the committed walks of `fs_walks` reach every variant of every op, every path a step names and
 * every link target, every way a step ends, and a reading and a writing op through each kind of
 * handle, and a read, a write that follows, and an `open_write` that creates and follows through a link out of the root
 * (`ESCAPES`), each refused; no walk ends a way `OUTCOMES` doesn't list; every rule and finding
 * is reached by some walk; and each walk the explorer found (`fs_walks_found.js`) keeps its ops
 * through the last step it was found for, which its replay holds to what each step prints.
 * @param {Record<string, any>} results
 * @returns {Array<string>}
 */
const walk_census = (results) => {
	/** @type {Array<string>} */
	const missing = [];
	/** @param {string} name */
	const walks_of = (name) => {
		const result = results[name];
		if (result === undefined || result.code !== 0) {
			missing.push(`${name} didn't run, or failed: ${JSON.stringify(result)}`);
			return [];
		}
		return /** @type {Array<{steps: Array<string>}>} */ (result.output);
	};
	const committed = walks_of('fs_walks');
	const found = walks_of('fs_walks_found');
	const reached = {
		variants: new Set(),
		paths: new Set(),
		targets: new Set(),
		outcomes: new Set(),
		handles: new Set(),
		skips: new Set(),
		escapes: new Set()
	};
	/**
	 * @param {Array<{seed?: number, name?: string, steps: Array<string>}>} walks
	 * @param {boolean} counted
	 */
	const scan = (walks, counted) => {
		for (const { seed, name, steps } of walks) {
			const id = name ?? `seed ${seed}`;
			/** @type {Map<string, string>} */
			const kinds = new Map([['h0', 'the root']]);
			// the links out still as the walk made them, so a refusal through one is an escape
			const links_as_made = new Set(LINKS_OUT);
			for (const line of steps) {
				const match = WALK_STEP.exec(line);
				if (match === null) {
					missing.push(`${id} prints a step the census can't read: ${line}`);
					continue;
				}
				const [, , handle, label, , skip, how, kind] = match;
				if (skip !== undefined) {
					reached.skips.add(skip);
					continue;
				}
				const outcome = how === 'ok' ? 'ok' : `${how} ${kind}`;
				if (!OUTCOMES.includes(outcome)) {
					missing.push(`${id} ends a step a way OUTCOMES doesn't list: ${line}`);
				}
				if (!counted) continue;
				const variant = variant_of(label);
				const verb = variant.split(' ')[0];
				const strings = label_tokens(label)
					.filter((token) => token.startsWith('"'))
					.map((token) => JSON.parse(token));
				reached.variants.add(variant);
				reached.outcomes.add(outcome);
				if (verb === 'rename' || verb === 'copy')
					strings.forEach((path) => reached.paths.add(path));
				else if (strings.length > 0 && !verb.startsWith('kept')) reached.paths.add(strings[0]);
				if (verb === 'symlink') reached.targets.add(strings[1]);
				if (outcome === 'rejected outside_root' && links_as_made.has(strings[0])) {
					reached.escapes.add(variant);
				}
				if (outcome === 'ok' && WALK_WRITES.has(verb)) {
					// the path a write makes or changes, and a rename's or copy's other one
					const made =
						verb === 'rename' || verb === 'copy' ? strings.slice(0, 2) : strings.slice(0, 1);
					made.forEach((path) => links_as_made.delete(path));
				}
				const kept = verb === 'kept_read' || verb === 'kept_write' || verb === 'close';
				const through = kept ? 'a kept file' : kinds.get(handle);
				reached.handles.add(`${WALK_WRITES.has(verb) ? 'a write' : 'a read'} through ${through}`);
				const tokens = label_tokens(label);
				if (how === 'ok' && tokens.at(-2) === 'as' && (verb === 'dir' || verb === 'readonly')) {
					const parent = kinds.get(handle) ?? '';
					const narrowed = verb === 'dir' || parent.includes('narrowed');
					const readonly = verb === 'readonly' || parent.includes('read-only');
					kinds.set(
						/** @type {string} */ (tokens.at(-1)),
						`a ${[narrowed && 'narrowed', readonly && 'read-only'].filter(Boolean).join(' ')} handle`
					);
				}
			}
		}
	};
	scan(committed, true);
	scan(found, false);
	const handles = [
		'the root',
		'a narrowed handle',
		'a read-only handle',
		'a narrowed read-only handle'
	];
	/** @type {Array<[string, Array<string>, Set<string>]>} */
	const wanted = [
		['op variant', VARIANTS, reached.variants],
		['path', [...PATHS, ...ODD_PATHS], reached.paths],
		['link target', TARGETS, reached.targets],
		['outcome', OUTCOMES, reached.outcomes],
		['op through a link out', ESCAPES, reached.escapes],
		[
			'kind of handle',
			[...handles, 'a kept file'].flatMap((h) => [`a read through ${h}`, `a write through ${h}`]),
			reached.handles
		]
	];
	for (const [what, all, got] of wanted) {
		for (const item of all) {
			if (!got.has(item)) missing.push(`fs_walks reaches no ${what} ${JSON.stringify(item)}`);
		}
	}
	for (const name of [...Object.keys(RULES), ...Object.keys(FINDINGS)]) {
		if (!reached.skips.has(name)) missing.push(`no walk reaches the rule or finding ${name}`);
	}
	for (const { name, steps, ops } of FOUND) {
		for (const { at } of steps) {
			if (at >= ops.length) missing.push(`${name} keeps no op for its step ${at}`);
		}
		if (ops.length !== Math.max(...steps.map(({ at }) => at)) + 1) {
			missing.push(`${name} keeps ops past the last step it was found for`);
		}
	}
	return missing;
};

const census = walk_census(results);
if (census.length > 0) {
	console.error(
		`the seeded walks don't reach what fs_walk.js's header says they do:\n${census.join('\n')}`
	);
	process.exitCode = 1;
}

finish_oracle(mode, dir, results, {
	subject: 'the Node implementation',
	verb: 'prints',
	expected: (text) => {
		if (skipped.size === 0) return text;
		const parsed = JSON.parse(text);
		for (const [name, why] of skipped) {
			if (!(name in parsed)) throw new Error(`the skipped case ${name} isn't in ${expected_path}`);
			delete parsed[name];
			console.error(`skipped the case ${name}, whose socket couldn't be made here: ${why}`);
		}
		return `${JSON.stringify(parsed, null, '\t')}\n`;
	}
});
