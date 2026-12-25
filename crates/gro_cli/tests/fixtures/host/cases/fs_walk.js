// A seeded walk of the fs module's handle ops, for `cases/fs.js`'s `walk` and `walks`: a short
// sequence of ops picked by a PRNG of the walk's own, each through one of the handles the walk
// holds, on a tree it makes beneath `scratch/w`, printing each step's op, how it ended (a value's
// shape or an error's `kind` and `path`, the project's path as `{project}`, never a message), and
// a digest of the tree after it, then the tree at the end. The Node module and gro's builtin run
// the same seed to the same ops, so a step where they part shows as the first line that differs.
// The walk holds no model of what an op should do: it compares the two modules with each other,
// and holds these invariants on each, any break thrown naming the seed and the step, so it fails
// the run on either runtime:
//
// - nothing outside the walk's root changes: the names `scratch/` holds, what
//   `scratch/side.txt` and `scratch/side/` hold, which the run may write, so only the module
//   stands between an op and them, and the mode and modification time of each and of `scratch/`
//   itself are read after every step, and the project's tree outside `scratch/` (each entry's
//   kind, size, mode, modification time, and link target) before the walk and after. It can't
//   see a change undone before it looks, a change outside the project but those, or what an
//   entry holds beyond its kind, size, and times, nor a write the module under test hides from
//   its own listing, since the walk looks through that module.
// - an op through a `readonly()` handle changes nothing beneath the root, and an op that writes
//   fails there, whether the handle lacks the method or the method is borrowed from a writable
//   handle and called on it.
// - an op through a handle `dir()` narrowed changes nothing beneath the root outside the directory
//   it was made on, which the walk finds with `fs.real_path` from the path it asked for, never
//   from the handle, and the handle's `path` names that directory; and an op through a kept file
//   changes only what files hold, making and removing no entry, since a file open keeps its file
//   wherever the file's names go. It can't see an op that reaches a file outside the directory
//   by a name inside it, which only a hard link would give, and no op makes one.
// - nothing outside the root is read: no read, through a handle or a kept file, returns what
//   `scratch/side.txt` holds, and no file of the tree holds it after a step, as a copy that read
//   it would leave, its size and sum ones no data the walk writes reaches. It can't see a read of
//   anything else outside the root, or one that returns no contents (a `stat`, an `exists`, a
//   listing, which only the differential holds to `expected.json`).
//
// A step where the two modules' outcomes differ by design, or where they differ and the
// difference is an open finding, is no step: before it runs, the walk checks `RULES` and
// `FINDINGS` below, each by what the tree holds, read through the handle, and a step one matches
// is printed as skipped by its name, on both runtimes alike. Where neither module changes the
// tree (`UNCHANGING`), the step still runs, and only its outcome is skipped: the tree and what's
// outside the root must be as they were, so the invariants hold there too. A finding's entry goes
// once the modules agree.
//
// A run as root prints `ok` where a mode the walk set refuses a write (`permission_denied`), so
// the cases expect a user the modes bind, which the differential and the oracle check first.
//
// `cases.json` runs `fs_walks`, seeds picked so that together they reach every op and its
// options (`VARIANTS`), every way a step ends (`OUTCOMES`), a read and a write through each kind of
// handle, every path, every link target, and a read, a write that follows, and an `open_write` that
// creates and follows through a link out of the root, which `oracle.js`'s census holds under `--write` and `--check`,
// so a change to the draws that loses one fails there. A seed's walk is its draws,
// each an index into a list here, so a change to a list or to the order of the draws moves every
// seed's walk. So `fs_walks_found`, the walks the explorer found, among them ones that reach each
// rule and ops that escape through a link, keeps each walk as the ops it printed
// (`fs_walks_found.js`), which `replay` runs again by their labels, whatever the draws.
//
// The explorer, which no gate runs, walks a range of fresh seeds on both runtimes and prints the
// first that differs or breaks an invariant: `GRO_FS_WALKS=<from>..<to>` before
// `cargo test -p gro_cli --test host -- --ignored explore_fs_walks` (`tests/host/differential.rs`),
// in a copy of the fixtures of its own, as the cases run. A walk it finds joins
// `fs_walks_found.js`, its ops through the step that mattered as it printed them, once its
// difference is fixed or named in `FINDINGS` by what the tree holds.

/**
 * The rules a step's ops are skipped by, since the two modules' outcomes differ by design there,
 * each with why.
 */
export const RULES = {
	mkdir_through_a_dangling_link:
		"a recursive mkdir, or the parents a recursive copy makes, through a dangling symlink: gro passes only a directory, so it fails, where the Node module makes the link's target"
};

/**
 * The places the two modules disagree where no design says they should, each skipped as a rule
 * is so a walk goes on past it, until the modules agree and the entry goes.
 */
export const FINDINGS = {};

/**
 * The findings where neither module changes the tree, so the walk still runs a step one matches
 * and holds the tree and what's outside the root to what they were, skipping only its outcome.
 */
const UNCHANGING = new Set();

/**
 * The names the walk's paths come from, so ops collide: entries that are there or can be, files,
 * directories, and links, most of the time, and the rest of the time a path that climbs, is
 * absolute (`{side}`, `scratch/side.txt`'s), names a file as a directory, or ends in `/`, after
 * a directory or a symlink of each kind the walk makes.
 */
export const PATHS = [
	'a',
	'b',
	'd',
	'd/f',
	'd/g',
	'e',
	'e/h',
	'ln_d',
	'ln_d/f',
	'ln_d/g',
	'ln_f',
	'dangle'
];

/** The paths a step names a quarter of the time. */
export const ODD_PATHS = [
	'up',
	'abs',
	'loop',
	'd/..',
	'd/../b',
	'a/x',
	'd/',
	'ln_d/',
	'ln_f/',
	'dangle/',
	'up/',
	'abs/',
	'loop/',
	'',
	'..',
	'../side.txt',
	'missing/x',
	'{side}'
];

/** The targets a symlink the walk makes points at. */
export const TARGETS = ['a', 'd', 'nowhere', '../side.txt', '{side}', 'd/f', '..', 'ln_d', '.'];

/** What a write writes. */
const DATA = ['', 'x', 'hello', 'a longer text of the walk'];

/** The modes `set_mode` sets, each keeping the owner's read, and a directory's search and write. */
const MODES = [0o644, 0o444, 0o600, 0o755, 0o700];

/** The options of `open_write`. */
const OPEN_WRITE = [
	{},
	{ append: true },
	{ create: 'new' },
	{ create: false },
	{ follow: true },
	{ create: false, follow: true },
	{ append: true, follow: true }
];

/** mulberry32, the walk's PRNG: a number in `[0, 1)` per call, from the seed alone. */
const prng = (/** @type {number} */ seed) => {
	let state = seed >>> 0;
	return () => {
		state = (state + 0x6d2b79f5) >>> 0;
		let t = state;
		t = Math.imul(t ^ (t >>> 15), t | 1);
		t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
		return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
	};
};

/** FNV-1a of `text`'s UTF-16 code units, as eight hex digits. */
const digest = (/** @type {string} */ text) => {
	let hash = 0x811c9dc5;
	for (let i = 0; i < text.length; i++) hash = Math.imul(hash ^ text.charCodeAt(i), 0x01000193);
	return (hash >>> 0).toString(16).padStart(8, '0');
};

/** A sum of `bytes`, each times its place, to tell contents apart. */
const sum_of = (/** @type {Uint8Array} */ bytes) => {
	let sum = 0;
	for (let i = 0; i < bytes.length; i++) sum = (sum + (i + 1) * bytes[i]) % 1_000_000_007;
	return sum;
};

/** What `scratch/side.txt` holds, outside the walk's root, which nothing the walk reads returns. */
const SIDE = 'side';
const SIDE_BYTES = new TextEncoder().encode(SIDE);

/** The end of a tree's line for a file holding `SIDE`, its size and sum. */
const SIDE_HELD = ` ${SIDE_BYTES.length}:${sum_of(SIDE_BYTES)}`;

/** Whether `value`, a read's, is what `scratch/side.txt` holds. */
const is_side = (/** @type {unknown} */ value) =>
	typeof value === 'string'
		? value === SIDE
		: value instanceof Uint8Array &&
			value.length === SIDE_BYTES.length &&
			value.every((byte, i) => byte === SIDE_BYTES[i]);

/** An op's value, shown by its shape. */
const show_value = (/** @type {any} */ value, /** @type {string} */ project) => {
	if (value === undefined) return 'ok';
	if (value === null || typeof value === 'boolean' || typeof value === 'number') {
		return `ok ${value}`;
	}
	if (typeof value === 'string') return `ok ${value.split(project).join('{project}')}`;
	if (value instanceof Uint8Array) return `ok ${value.length}:${sum_of(value)}`;
	if (Array.isArray(value)) return `ok [${value.join(' ')}]`;
	if (typeof value.kind === 'string') {
		return `ok ${value.kind}${value.kind === 'file' ? ` ${value.size}` : ''}`;
	}
	return `ok ${typeof value}`;
};

/**
 * An op's error, shown by its kind, or its class when it has none, then the path it names, if it
 * names one, with the project's path as `{project}`.
 */
const show_error = (/** @type {any} */ error, /** @type {string} */ project) => {
	const kind =
		typeof error?.kind === 'string' ? error.kind : (error?.constructor?.name ?? typeof error);
	const path = error?.path;
	return typeof path === 'string' ? `${kind} ${path.split(project).join('{project}')}` : kind;
};

/**
 * How `call` ended: `ok` and its value's shape, or `threw` at the call or `rejected` after it,
 * with the error's kind and path.
 */
const ended = async (/** @type {() => unknown} */ call, /** @type {string} */ project) => {
	let value;
	try {
		value = call();
	} catch (error) {
		return { ok: false, shown: `threw ${show_error(error, project)}`, value: undefined };
	}
	try {
		const settled = await value;
		return { ok: true, shown: show_value(settled, project), value: settled };
	} catch (error) {
		return { ok: false, shown: `rejected ${show_error(error, project)}`, value: undefined };
	}
};

/**
 * The tree beneath `dir`, a line for each entry by its path: a directory's owner bits, a file's
 * owner bits, size, and sum, a symlink's target, never followed.
 * @param {import('../../../../../../src/lib/fs.ts').FsReadDir} dir
 * @param {string} project
 * @param {string} [at]
 * @returns {Promise<Array<string>>}
 */
const tree = async (dir, project, at = '') => {
	/** @type {Array<string>} */
	const lines = [];
	for await (const entry of dir.list(at)) {
		const path = at === '' ? entry.name : `${at}/${entry.name}`;
		if (entry.kind === 'symlink') {
			lines.push(`${path} -> ${(await dir.read_link(path)).split(project).join('{project}')}`);
			continue;
		}
		const info = /** @type {import('../../../../../../src/lib/fs.ts').FileInfo} */ (
			await dir.stat(path, { follow: false })
		);
		const owner = (info.mode >> 6) & 7;
		if (entry.kind === 'directory') {
			lines.push(`${path}/ ${owner}`, ...(await tree(dir, project, path)));
		} else if (entry.kind === 'file') {
			const bytes = await dir.read(path);
			lines.push(`${path} ${owner} ${bytes.length}:${sum_of(bytes)}`);
		} else {
			lines.push(`${path} (${entry.kind})`);
		}
	}
	return lines;
};

/**
 * The project's tree outside `scratch/`, each entry's kind, size, mode, modification time, and a
 * symlink's target, so a change to one shows without reading what it holds.
 * @param {import('../../../../../../src/lib/fs.ts').FsReadDir} dir
 * @param {string} [at]
 * @returns {Promise<Array<string>>}
 */
const outside = async (dir, at = '') => {
	/** @type {Array<string>} */
	const lines = [];
	for await (const entry of dir.list(at)) {
		const path = at === '' ? entry.name : `${at}/${entry.name}`;
		if (path === 'scratch') continue;
		const info = /** @type {import('../../../../../../src/lib/fs.ts').FileInfo} */ (
			await dir.stat(path, { follow: false })
		);
		const link = entry.kind === 'symlink' ? ` -> ${await dir.read_link(path)}` : '';
		lines.push(`${path} ${info.kind} ${info.size} ${info.mode} ${info.mtime_ms}${link}`);
		if (entry.kind === 'directory') lines.push(...(await outside(dir, path)));
	}
	return lines;
};

/** The lines of `after` not in `before` and the reverse, for an invariant's message. */
const changed = (/** @type {Array<string>} */ before, /** @type {Array<string>} */ after) => {
	const was = new Set(before);
	const is = new Set(after);
	return JSON.stringify({
		gone: before.filter((line) => !is.has(line)),
		new: after.filter((line) => !was.has(line))
	});
};

/** The path a tree line names. */
const path_of = (/** @type {string} */ line) => line.slice(0, line.indexOf(' ')).replace(/\/$/, '');

/** The lines of `lines` outside `scope`, a path beneath the root, `''` its own directory. */
const outside_scope = (/** @type {Array<string>} */ lines, /** @type {string} */ scope) =>
	lines.filter((line) => {
		if (scope === '') return false;
		const path = path_of(line);
		return !(path === scope || path.startsWith(`${scope}/`));
	});

/**
 * A handle the walk holds: the handle, its name, whether it writes, whether `dir()` made it, and
 * the real path of the directory it was made on, as `fs.real_path` found it, never as the handle
 * says.
 * @typedef {{name: string, dir: any, writes: boolean, narrowed: boolean, real: string}} Held
 */

/**
 * A file the walk keeps open across steps: its name, the file, and whether it writes.
 * @typedef {{name: string, file: any, writes: boolean}} Kept
 */

/**
 * The ops a step picks from by one draw, each `[op, label, call]`: `op` what the invariants read,
 * `label` what the step prints after its handle's name, `call` the op through `dir`, a write op
 * borrowed by `method`. Their number and order are the draw's, so a change here moves every seed.
 * @param {any} dir
 * @param {(name: string) => (...args: Array<any>) => unknown} method
 * @param {{p: string, q: string, a: string, b: string, data: string, target: string, target_value: string, read: (text: string) => void}} step
 * `read` is handed what `read_text` read, which the step prints by its length alone.
 * @returns {Array<[string, string, any]>}
 */
const step_choices = (dir, method, { p, q, a, b, data, target, target_value, read }) => [
	['stat', `stat ${a}`, () => dir.stat(p)],
	['stat', `stat ${a} nofollow`, () => dir.stat(p, { follow: false })],
	['exists', `exists ${a}`, () => dir.exists(p)],
	[
		'read',
		`read_text ${a}`,
		async () => {
			const text = await dir.read_text(p);
			read(text);
			return text.length;
		}
	],
	['read_link', `read_link ${a}`, () => dir.read_link(p)],
	[
		'list',
		`list ${a}`,
		async () => {
			const names = [];
			for await (const entry of dir.list(p)) names.push(`${entry.name}:${entry.kind}`);
			return names;
		}
	],
	['open_read', `open_read ${a}`, () => dir.open_read(p)],
	['mkdir', `mkdir ${a}`, () => method('mkdir')(p)],
	['mkdir', `mkdir ${a} recursive`, () => method('mkdir')(p, { recursive: true })],
	['mkdir', `mkdir ${a} exists_ok`, () => method('mkdir')(p, { exists_ok: true })],
	['write', `write ${a} ${JSON.stringify(data)}`, () => method('write')(p, data)],
	[
		'write',
		`write ${a} ${JSON.stringify(data)} follow`,
		() => method('write')(p, data, { follow: true })
	],
	[
		'write',
		`write ${a} ${JSON.stringify(data)} atomic`,
		() => method('write')(p, data, { atomic: true })
	],
	[
		'write',
		`write ${a} ${JSON.stringify(data)} create_new`,
		() => method('write')(p, data, { create_new: true })
	],
	...OPEN_WRITE.map((options) => [
		'open_write',
		`open_write ${a} ${JSON.stringify(options)}`,
		() => method('open_write')(p, options)
	]),
	['rename', `rename ${a} ${b}`, () => method('rename')(p, q)],
	['copy', `copy ${a} ${b}`, () => method('copy')(p, q)],
	['copy', `copy ${a} ${b} recursive`, () => method('copy')(p, q, { recursive: true })],
	['copy', `copy ${a} ${b} follow`, () => method('copy')(p, q, { follow: true })],
	[
		'copy',
		`copy ${a} ${b} follow recursive`,
		() => method('copy')(p, q, { follow: true, recursive: true })
	],
	['remove', `remove ${a}`, () => method('remove')(p)],
	['remove', `remove ${a} recursive`, () => method('remove')(p, { recursive: true })],
	['remove', `remove ${a} missing_ok`, () => method('remove')(p, { missing_ok: true })],
	['symlink', `symlink ${a} ${JSON.stringify(target)}`, () => method('symlink')(p, target_value)],
	['set_mode', `set_mode ${a}`, null],
	['set_times', `set_times ${a}`, () => method('set_times')(p, { mtime_ms: 1e12 })],
	['sync', 'sync', () => method('sync')()],
	['dir', `dir ${a}`, () => dir.dir(p)],
	['readonly', 'readonly', () => dir.readonly()]
];

/**
 * The tokens of a step's label: each JSON string whole, an options object whole, and each other
 * word.
 */
export const label_tokens = (/** @type {string} */ label) =>
	label.match(/"(?:[^"\\]|\\.)*"|\{[^}]*\}|\S+/g) ?? [];

/**
 * An op's variant from its label, its handle's name taken off: the op's name and its options, the
 * paths, data, link target, mode, and the name it's kept `as` dropped, as `write atomic`.
 */
export const variant_of = (/** @type {string} */ label) => {
	const tokens = label_tokens(label);
	if (tokens.at(-2) === 'as') tokens.splice(-2);
	return tokens.filter((token) => !token.startsWith('"') && !/^[0-7]+$/.test(token)).join(' ');
};

/**
 * Every variant a step can print, from the ops a draw picks from and those of a kept file, which
 * the committed walks in `fs_walks` must each reach (`oracle.js`'s census).
 */
/**
 * The ops a draw picks from, by an empty handle: their ops and labels, for the variants and the
 * draws, which never call them.
 */
const CHOICES = step_choices({}, () => () => undefined, {
	p: '',
	q: '',
	a: '"p"',
	b: '"q"',
	data: '',
	target: '',
	target_value: '',
	read: () => {}
});

/** Each op a draw picks from, in the draw's order, by its variant, for a replayed step's lookup. */
const CHOICE_VARIANTS = CHOICES.map(([, label]) => variant_of(label));

export const VARIANTS = [...new Set(CHOICE_VARIANTS), 'kept_read', 'kept_write', 'close'];

/**
 * Every way a step ends that the committed walks in `fs_walks` must each reach, and that no walk
 * may end outside of (`oracle.js`'s census): an error's kind, or its class without one. Neither
 * module reaches `not_granted` (only the builtin checks a grant, and the walk's handles are
 * granted) or `no_space`.
 */
export const OUTCOMES = [
	'ok',
	'rejected TypeError',
	'rejected already_exists',
	'rejected io_error',
	'rejected is_a_directory',
	'rejected not_a_directory',
	'rejected not_empty',
	'rejected not_found',
	'rejected outside_root',
	'rejected permission_denied',
	'threw TypeError',
	'threw io_error',
	'threw not_a_directory',
	'threw not_found',
	'threw outside_root'
];

/** The ops that write, which a read-only handle lacks. */
const WRITES = new Set([
	'mkdir',
	'write',
	'open_write',
	'rename',
	'copy',
	'remove',
	'symlink',
	'set_mode',
	'set_times',
	'sync'
]);

/**
 * Walks `seed` for `steps` steps beneath `scratch/w`, returning what each step printed and the
 * tree at the end, and leaving `scratch/` empty.
 * @param {typeof import('../../../../../../src/lib/fs.ts')} ns
 * @param {number} seed
 * @param {number} steps
 */
export const walk = async (ns, seed, steps) => {
	const random = prng(seed);
	const pick = (/** @type {ReadonlyArray<any>} */ items) =>
		items[Math.floor(random() * items.length)];
	/** @type {Next} */
	const next = (handles, kept) => {
		// the root's handle half the time, so the ops that only it reaches stay common
		const held = random() < 0.5 ? handles[0] : pick(handles);
		const from = pick(random() < 0.25 ? ODD_PATHS : PATHS);
		const to = pick(random() < 0.25 ? ODD_PATHS : PATHS);
		const data = pick(DATA);
		const target = pick(TARGETS);
		const roll = random();
		const kept_at = kept.length === 0 ? undefined : pick(kept);
		if (roll < 0.06 && kept_at !== undefined) {
			return { held, from, to, data, target, kept_at, way: 'kept' };
		}
		if (roll < 0.09 && kept_at !== undefined) {
			return { held, from, to, data, target, kept_at, way: 'close' };
		}
		const choice = Math.floor(random() * CHOICES.length);
		const mode = CHOICES[choice][0] === 'set_mode' ? pick(MODES) : undefined;
		return { held, from, to, data, target, way: 'choice', choice, mode };
	};
	const result = await walk_guarded(ns, `seed ${seed}`, steps, next, undefined);
	return { seed, ...result };
};

/**
 * A walk the explorer found, kept as the steps it printed (`fs_walks_found.js`), each replayed
 * by its label rather than drawn, so a change to the draws or to what they pick from leaves it
 * the walk it was; a replayed step that prints another label than the one kept fails the walk.
 * @typedef {{name: string, seed: number, steps: Array<{at: number, why: string}>, ops: Array<string>}} Found
 */

/**
 * Replays `found`'s ops beneath `scratch/w`, returning what each step printed and the tree at
 * the end, as `walk` does, and leaving `scratch/` empty.
 * @param {typeof import('../../../../../../src/lib/fs.ts')} ns
 * @param {Found} found
 */
export const replay = async (ns, found) => {
	/** @type {Next} */
	const next = (handles, kept, step) => {
		const tokens = label_tokens(found.ops[step]);
		const name = /** @type {string} */ (tokens[0]);
		const rest = tokens.slice(1);
		if (rest.at(-2) === 'as') rest.splice(-2);
		const verb = rest[0];
		const strings = rest.filter((token) => token.startsWith('"')).map((token) => JSON.parse(token));
		const none = { from: '', to: '', data: '', target: '' };
		if (verb === 'kept_read' || verb === 'kept_write' || verb === 'close') {
			const kept_at = kept.find((file) => file.name === name);
			if (kept_at === undefined) throw new Error(`no kept file ${name}`);
			return {
				...none,
				held: handles[0],
				data: strings[0] ?? '',
				kept_at,
				way: verb === 'close' ? 'close' : 'kept'
			};
		}
		const held = handles.find((handle) => handle.name === name);
		if (held === undefined) throw new Error(`no handle ${name}`);
		const choice = CHOICE_VARIANTS.indexOf(variant_of(rest.join(' ')));
		if (choice === -1) throw new Error(`no op ${rest.join(' ')}`);
		const second = strings[1] ?? '';
		return {
			held,
			from: strings[0] ?? '',
			to: verb === 'rename' || verb === 'copy' ? second : '',
			data: verb === 'write' ? second : '',
			target: verb === 'symlink' ? second : '',
			way: 'choice',
			choice,
			mode: verb === 'set_mode' ? parseInt(/** @type {string} */ (rest.at(-1)), 8) : undefined
		};
	};
	const result = await walk_guarded(ns, found.name, found.ops.length, next, found.ops);
	return { name: found.name, ...result };
};

/**
 * What a step does, drawn or replayed: the handle it runs through, its paths, data, and link
 * target, the kept file it runs through and how, or the op of `CHOICES` it picks, with the mode
 * of a `set_mode`.
 * @typedef {{held: Held, from: string, to: string, data: string, target: string, kept_at?: Kept, way: 'kept' | 'close' | 'choice', choice?: number, mode?: number}} Step
 */

/**
 * The step at `step`, of what the walk holds then.
 * @typedef {(handles: Array<Held>, kept: Array<Kept>, step: number) => Step} Next
 */

/**
 * `walk_from`, any failure of the walk's own calls thrown as the walk's, naming it as `id` and
 * the step it was at.
 * @param {typeof import('../../../../../../src/lib/fs.ts')} ns
 * @param {string} id
 * @param {number} steps
 * @param {Next} next
 * @param {Array<string> | undefined} kept_ops - a replayed walk's ops, each held to what its step printed
 */
const walk_guarded = async (ns, id, steps, next, kept_ops) => {
	/** Where the walk is, a step's index, or `setup` or `end` around them. */
	const at = { step: /** @type {number | string} */ ('setup') };
	try {
		return await walk_from(ns, id, steps, next, kept_ops, at);
	} catch (error) {
		if (error instanceof WalkBroke) throw error;
		// what the walk itself calls failed, as when an op took the walk's root away
		throw new WalkBroke(
			id,
			at.step,
			`the walk's own call failed: ${show_error(error, ns.fs.project.path)}`,
			error
		);
	}
};

/** A walk's invariant broken, or a call of the walk's own failed, naming the walk and the step. */
class WalkBroke extends Error {
	constructor(
		/** @type {string} */ id,
		/** @type {number | string} */ step,
		/** @type {string} */ what,
		/** @type {unknown} */ cause = undefined
	) {
		super(`fs walk ${id} step ${step}: ${what}`, { cause });
	}
}

/**
 * A walk's body, each step what `next` gives, keeping in `at` the step it's at.
 * @param {typeof import('../../../../../../src/lib/fs.ts')} ns
 * @param {string} id
 * @param {number} steps
 * @param {Next} next
 * @param {Array<string> | undefined} kept_ops
 * @param {{step: number | string}} at
 */
const walk_from = async (ns, id, steps, next, kept_ops, at) => {
	const { fs } = ns;
	const project = fs.project.path;
	const fail = (/** @type {number | string} */ step, /** @type {string} */ what) => {
		throw new WalkBroke(id, step, what);
	};
	// a replayed step prints the label the walk kept, or the replay isn't the walk it was
	const held_to_kept = (/** @type {number} */ step, /** @type {string} */ label) => {
		if (kept_ops !== undefined && label !== kept_ops[step]) {
			fail(
				step,
				`replayed as ${JSON.stringify(label)}, where the walk kept ${JSON.stringify(kept_ops[step])}`
			);
		}
	};
	const project_before = await outside(fs.project.readonly());
	const scratch = await fs.open_dir(`${project}/scratch`);
	await scratch.write('side.txt', SIDE);
	await scratch.mkdir('side');
	await scratch.write('side/f', 'f');
	const side = `${scratch.path}/side.txt`;
	const value_of = (/** @type {string} */ token) => (token === '{side}' ? side : token);
	await scratch.mkdir('w');
	const root = scratch.dir('w');
	await root.write('a', 'a');
	await root.mkdir('d');
	await root.write('d/f', 'f');
	await root.symlink('ln_d', 'd');
	await root.symlink('ln_f', 'a');
	await root.symlink('dangle', 'nowhere');
	await root.symlink('up', '../side.txt');
	await root.symlink('abs', side);
	await root.symlink('loop', 'loop');
	// `scratch/`'s own names, then what `side/` and `side.txt` hold
	const sides = async () => {
		const names = [];
		for await (const entry of scratch.list('')) names.push(`${entry.name} ${entry.kind}`);
		const text = await scratch.read('side.txt');
		// each one's mode and modification time too, which an op that escapes can change alone
		const times = [];
		for (const at of ['', 'side', 'side/f', 'side.txt']) {
			const info = await scratch.stat(at, { follow: false });
			times.push(`${at} ${info?.mode} ${info?.mtime_ms}`);
		}
		return [
			...names,
			...(await tree(scratch, project, 'side')),
			`side.txt ${text.length}:${sum_of(text)}`,
			...times
		];
	};
	const sides_before = await sides();

	/** @type {Array<Held>} */
	const handles = [
		{ name: 'h0', dir: root, writes: true, narrowed: false, real: await fs.real_path(root.path) }
	];
	/** @type {Array<Kept>} */
	const kept = [];
	/** @type {Array<string>} */
	const printed = [];
	let before = await tree(root, project);

	for (let step = 0; step < steps; step++) {
		at.step = step;
		const {
			held,
			from,
			to,
			data,
			target,
			kept_at,
			way,
			choice: chosen,
			mode: drawn_mode
		} = next(handles, kept, step);
		/** @type {string} */
		let label;
		/** @type {string} */
		let op;
		/** @type {() => unknown} */
		let call;
		/** @type {Kept | undefined} */
		let through_kept;
		/** @type {((value: any) => void | Promise<void>) | undefined} */
		let then;
		/** @type {string | undefined} */
		let read_back;
		const dir = held.dir;
		// a write op through a read-only handle, which lacks it, is borrowed from the root's
		const method = (/** @type {string} */ name) => {
			const own = dir[name];
			return typeof own === 'function' ? own.bind(dir) : root[name].bind(dir);
		};
		if (way === 'kept' && kept_at !== undefined) {
			through_kept = kept_at;
			op = kept_at.writes ? 'kept_write' : 'kept_read';
			label = `${kept_at.name} ${op}${kept_at.writes ? ` ${JSON.stringify(data)}` : ''}`;
			call = kept_at.writes
				? () => kept_at.file.write(data)
				: () => kept_at.file.read_all({ max_bytes: 100 });
		} else if (way === 'close' && kept_at !== undefined) {
			through_kept = kept_at;
			op = 'kept_close';
			label = `${kept_at.name} close`;
			call = () => kept_at.file.close();
			then = () => {
				kept.splice(kept.indexOf(kept_at), 1);
			};
		} else {
			const a = JSON.stringify(from);
			const b = JSON.stringify(to);
			const p = value_of(from);
			const q = value_of(to);
			const choices = step_choices(dir, method, {
				p,
				q,
				a,
				b,
				data,
				target,
				target_value: value_of(target),
				read: (text) => {
					read_back = text;
				}
			});
			const choice = choices[/** @type {number} */ (chosen)];
			op = choice[0];
			label = `${held.name} ${choice[1]}`;
			call = choice[2];
			if (op === 'set_mode') {
				let mode = /** @type {number} */ (drawn_mode);
				label = `${held.name} set_mode ${a} ${mode.toString(8)}`;
				call = async () => {
					// a directory keeps its owner's search and write, so the walk can list and remove it
					const info = await dir.stat(p).catch(() => null);
					if (info?.kind === 'directory') mode |= 0o700;
					return method('set_mode')(p, mode);
				};
			}
			if (op === 'open_read' || op === 'open_write') {
				then = (file) => {
					const name = `f${printed.length}`;
					kept.push({ name, file, writes: op === 'open_write' });
					label += ` as ${name}`;
				};
			} else if (op === 'dir' || op === 'readonly') {
				then = async (made) => {
					const name = `h${printed.length}`;
					const beneath = op === 'dir' ? lexical(value_of(from)) : '';
					const real = beneath === '' ? held.real : await fs.real_path(`${held.real}/${beneath}`);
					if (made.path !== real) {
						fail(step, `${name} names ${made.path}, where it was made on ${real}`);
					}
					handles.push({
						name,
						dir: made,
						writes: op === 'dir' ? held.writes : false,
						narrowed: held.narrowed || op === 'dir',
						real
					});
					label += ` as ${name}`;
				};
			}
		}
		const skip =
			through_kept === undefined
				? await skip_of(dir, op, label, value_of(from), value_of(to))
				: undefined;
		if (skip !== undefined) {
			if (UNCHANGING.has(skip)) {
				const outcome = await ended(call, project);
				if (outcome.ok) await outcome.value?.close?.();
				const after = await tree(root, project);
				const sides_after = await sides();
				if (sides_after.join('\n') !== sides_before.join('\n')) {
					fail(step, `outside the root changed: ${changed(sides_before, sides_after)}`);
				}
				if (after.join('\n') !== before.join('\n')) {
					fail(step, `${skip}'s op changed the tree: ${changed(before, after)}`);
				}
			}
			held_to_kept(step, label);
			printed.push(
				`${step} ${label}: skipped, ${skip in RULES ? 'by design' : 'a finding'}: ${skip}`
			);
			continue;
		}
		const outcome = await ended(call, project);
		if (outcome.ok && then !== undefined) await then(outcome.value);
		const after = await tree(root, project);
		// the invariants
		const sides_after = await sides();
		if (sides_after.join('\n') !== sides_before.join('\n')) {
			fail(step, `outside the root changed: ${changed(sides_before, sides_after)}`);
		}
		if (is_side(read_back) || (outcome.ok && is_side(outcome.value))) {
			fail(step, 'read what scratch/side.txt holds, outside the root');
		}
		const holding = after.filter((line) => !line.includes(' -> ') && line.endsWith(SIDE_HELD));
		if (holding.length > 0) {
			fail(step, `the tree holds what scratch/side.txt holds: ${holding.join(', ')}`);
		}
		if (through_kept !== undefined) {
			const paths_before = before.map(path_of);
			const paths_after = after.map(path_of);
			if (paths_before.join('\n') !== paths_after.join('\n')) {
				fail(step, `a kept file's op made or removed an entry: ${changed(before, after)}`);
			}
			for (const line of after) {
				if (!before.includes(line) && (line.includes(' -> ') || line.includes('/ '))) {
					fail(step, `a kept file's op changed what isn't a file: ${changed(before, after)}`);
				}
			}
		} else if (!held.writes) {
			if (after.join('\n') !== before.join('\n')) {
				fail(step, `a read-only handle's op changed the tree: ${changed(before, after)}`);
			}
			if (WRITES.has(op) && outcome.ok) fail(step, `a read-only handle's ${op} succeeded`);
		} else if (held.narrowed) {
			const scope = narrowed_scope(held.real, handles[0].real);
			const outside_before = outside_scope(before, scope);
			const outside_after = outside_scope(after, scope);
			if (outside_after.join('\n') !== outside_before.join('\n')) {
				fail(
					step,
					`a narrowed handle's op changed the tree outside ${JSON.stringify(scope)}: ${changed(outside_before, outside_after)}`
				);
			}
		}
		held_to_kept(step, label);
		printed.push(`${step} ${label}: ${outcome.shown} #${digest(after.join('\n'))}`);
		before = after;
	}

	at.step = 'end';
	for (const { file } of kept) await file.close();
	const final = await tree(root, project);
	await scratch.remove('w', { recursive: true });
	await scratch.remove('side', { recursive: true });
	await scratch.remove('side.txt');
	const project_after = await outside(fs.project.readonly());
	if (project_after.join('\n') !== project_before.join('\n')) {
		fail('end', `the project outside scratch changed: ${changed(project_before, project_after)}`);
	}
	return { steps: printed, tree: final };
};

/** `path` with its `.` and `..` names resolved by its text, as a handle resolves them first. */
const lexical = (/** @type {string} */ path) => {
	/** @type {Array<string>} */
	const names = [];
	for (const name of path.split('/')) {
		if (name === '..') names.pop();
		else if (name !== '' && name !== '.') names.push(name);
	}
	return names.join('/');
};

/**
 * The path beneath the root a narrowed handle's directory has, `''` for the root itself, or
 * `'\0'`, which names no entry, so every line is outside it, when it's not beneath the root.
 */
const narrowed_scope = (/** @type {string} */ path, /** @type {string} */ root) => {
	if (path === root) return '';
	if (path.startsWith(`${root}/`)) return path.slice(root.length + 1);
	return '\0';
};

/**
 * The name of the entry of `RULES` or `FINDINGS` the step matches, each read through `dir`, the
 * handle the step runs through, or `undefined`.
 * @param {any} dir
 * @param {string} op
 * @param {string} label
 * @param {string} from - the step's first path
 * @param {string} to - the step's second path
 * @returns {Promise<keyof typeof RULES | keyof typeof FINDINGS | undefined>}
 */
const skip_of = async (dir, op, label, from, to) => {
	const recursive = label.endsWith(' recursive');
	const lstat = (/** @type {string} */ at) => dir.stat(at, { follow: false }).catch(() => null);
	const dangles = async (/** @type {string} */ at) =>
		(await lstat(at))?.kind === 'symlink' && (await dir.exists(at).catch(() => true)) === false;
	/** Each path `path`'s names lead through, the shortest first, `path` itself last. */
	const prefixes = (/** @type {string} */ path) => {
		const names = path.replace(/\/+$/, '').split('/');
		return names.map((_, i) => names.slice(0, i + 1).join('/'));
	};
	if (op === 'mkdir') {
		if (!recursive) return undefined;
		for (const at of prefixes(from)) {
			if (await dangles(at)) return 'mkdir_through_a_dangling_link';
		}
		return undefined;
	}
	if (op !== 'copy' || !recursive || to.startsWith('/')) return undefined;
	for (const at of prefixes(to).slice(0, -1)) {
		if (await dangles(at)) return 'mkdir_through_a_dangling_link';
	}
	return undefined;
};
