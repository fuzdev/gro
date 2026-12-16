// A seeded walk of the fs module's handle ops, for `cases/fs.js`'s `walk` and `walks`: a short
// sequence of ops picked by a PRNG of the walk's own, each through one of the handles the walk
// holds, on a tree it makes beneath `scratch/w`, printing each step's op, how it ended (a value's
// shape or an error's `kind`, never a message), and a digest of the tree after it, then the tree
// at the end. The Node module and gro's builtin run the same seed to the same ops, so a step where
// they part shows as the first line that differs. The walk holds no model of what an op should
// do: it compares the two modules with each other, and holds three invariants on each, any break
// thrown naming the seed and the step, so it fails the run on either runtime:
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
// the cases expect a runner that isn't root.
//
// `cases.json` runs `fs_walks`, seeds picked so that together they reach every op and its
// options, every outcome kind, each kind of handle, and every path, and `fs_walks_found`, the
// seeds the explorer found, among them ones that reach each rule and ops that escape through a
// link. The explorer, which no gate runs, walks a range
// of fresh seeds on both runtimes and prints the first that differs or breaks an invariant:
// `GRO_FS_WALKS=<from>..<to>` before
// `cargo test -p gro_cli --test host -- --ignored explore_fs_walks` (`tests/host/differential.rs`),
// run alone, as printed, since it writes the `scratch/` the cases do. A seed it finds joins
// `fs_walks_found` once its difference is fixed or named in `FINDINGS` by what the tree holds.

/**
 * The rules a step's ops are skipped by, since the two modules' outcomes differ by design there,
 * each with why.
 */
export const RULES = {
	copy_a_dangling_link_onto_a_link:
		"a recursive copy of a dangling symlink onto a symlink: gro copies the link over the link, where Node's cp follows the source link and fails",
	mkdir_through_a_dangling_link:
		"a recursive mkdir, or the parents a recursive copy makes, through a dangling symlink: gro passes only a directory, so it fails, where the Node module makes the link's target"
};

/**
 * The places the two modules disagree where no design says they should, each skipped as a rule
 * is so a walk goes on past it, until the modules agree and the entry goes.
 */
export const FINDINGS = {
	a_slashed_write_through_a_failing_link:
		"a write, or an open_write but with create: 'new', to a symlink's name with a trailing `/` where the link loops or leaves the handle: gro fails is_a_directory by the slash, where the Node module follows the link first and fails outside_root or io_error",
	copy_a_dangling_link_to_a_file_slashed:
		"a recursive copy of a dangling symlink to a file's name with a trailing `/`: gro fails already_exists, where the Node module fails not_a_directory, as both do for any other source",
	the_own_directory_of_a_gone_handle:
		"an op naming a handle's own directory ('', '.') once it's removed or a file is in its place: gro's symlink returns 'exists' for a removed one, and its mkdir, stat, exists, set_mode, and set_times fail not_a_directory for a file, as its sync does, where the Node module's symlink fails not_found and the rest act on the file",
	a_handle_on_a_failing_link:
		"an op through a handle whose directory, or one on the way to it, is now a symlink that loops, dangles, or leaves the root: gro fails outside_root, as `sync`'s doc says for a symlink in its place, where the Node module follows the link and fails io_error or not_found, or `stat` returns null",
	copy_recursive_over_a_file_held_open:
		"a recursive copy over a file, which a file held open shows: the Node module's cp removes the file and makes a new one, so the held file writes one no name reaches, where gro writes the file in place, as both do without recursive",
	copy_recursive_making_parents_that_are_there:
		'a recursive copy to a path whose parent beneath the handle is there: gro fails already_exists, since making the parents fails on the whole path existing, where the Node module copies into a directory, and fails not_a_directory for a file, which gro checks before making parents for any source but a dangling symlink',
	create_new_on_a_link_that_fails:
		"a write with create_new onto a symlink that loops or leaves the handle: the Node module follows it and fails (io_error, outside_root), where gro returns 'exists', as both do for open_write's create: 'new' (already_exists)",
	copy_a_directory_onto_an_entry:
		"a copy of a directory, without recursive, onto an entry: both fail is_a_directory, and the Node module removes what was there: a file, or the file a symlink leads to, leaving the link, and for a dangling link it makes the link's target, an empty file with the directory's mode, and may remove the link, where gro leaves all of it",
	two_ends_refused:
		"a copy or a rename whose source is refused (missing, or a non-recursive copy's directory or dangling symlink) to a path through something not a directory, or a copy's to a symlink: the Node module fails with the destination's kind (outside_root, not_a_directory, not_found), where gro fails with the source's (not_found, is_a_directory)",
	copy_recursive_onto_a_dangling_link:
		"a recursive copy onto a dangling symlink: the Node module replaces the link with a file, or fails io_error for a directory, where gro writes the link's target, as both do without recursive, or fails already_exists"
};

/**
 * The findings where neither module changes the tree, so the walk still runs a step one matches
 * and holds the tree and what's outside the root to what they were, skipping only its outcome.
 */
const UNCHANGING = new Set([
	'two_ends_refused',
	'create_new_on_a_link_that_fails',
	'a_handle_on_a_failing_link',
	'copy_a_dangling_link_to_a_file_slashed',
	'a_slashed_write_through_a_failing_link'
]);

/**
 * The names the walk's paths come from, so ops collide: entries that are there or can be, files,
 * directories, and links, most of the time, and the rest of the time a path that climbs, is
 * absolute (`{side}`, `scratch/side.txt`'s), names a file as a directory, or ends in `/`.
 */
const PATHS = [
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
const ODD_PATHS = [
	'up',
	'abs',
	'loop',
	'd/..',
	'd/../b',
	'a/x',
	'd/',
	'',
	'..',
	'../side.txt',
	'missing/x',
	'{side}'
];

/** The targets a symlink the walk makes points at. */
const TARGETS = ['a', 'd', 'nowhere', '../side.txt', '{side}', 'd/f', '..', 'ln_d', '.'];

/** What a write writes. */
const DATA = ['', 'x', 'hello', 'a longer text of the walk'];

/** The modes `set_mode` sets, each keeping the owner's read, and a directory's search and write. */
const MODES = [0o644, 0o444, 0o600, 0o755, 0o700];

/** The options of `open_write`. */
const OPEN_WRITE = [{}, { append: true }, { create: 'new' }, { create: false }];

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

/** An op's error, shown by its kind, or its class when it has none. */
const show_error = (/** @type {any} */ error) =>
	typeof error?.kind === 'string' ? error.kind : (error?.constructor?.name ?? typeof error);

/**
 * How `call` ended: `ok` and its value's shape, or `threw` at the call or `rejected` after it,
 * with the error's kind.
 */
const ended = async (/** @type {() => unknown} */ call, /** @type {string} */ project) => {
	let value;
	try {
		value = call();
	} catch (error) {
		return { ok: false, shown: `threw ${show_error(error)}`, value: undefined };
	}
	try {
		const settled = await value;
		return { ok: true, shown: show_value(settled, project), value: settled };
	} catch (error) {
		return { ok: false, shown: `rejected ${show_error(error)}`, value: undefined };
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
	/** Where the walk is, a step's index, or `setup` or `end` around them. */
	const at = { step: /** @type {number | string} */ ('setup') };
	try {
		return await walk_from(ns, seed, steps, at);
	} catch (error) {
		if (error instanceof WalkBroke) throw error;
		// what the walk itself calls failed, as when an op took the walk's root away
		throw new WalkBroke(seed, at.step, `the walk's own call failed: ${show_error(error)}`, error);
	}
};

/** A walk's invariant broken, or a call of the walk's own failed, naming the seed and the step. */
class WalkBroke extends Error {
	constructor(
		/** @type {number} */ seed,
		/** @type {number | string} */ step,
		/** @type {string} */ what,
		/** @type {unknown} */ cause = undefined
	) {
		super(`fs walk seed ${seed} step ${step}: ${what}`, { cause });
	}
}

/**
 * `walk`'s body, keeping in `at` the step it's at.
 * @param {typeof import('../../../../../../src/lib/fs.ts')} ns
 * @param {number} seed
 * @param {number} steps
 * @param {{step: number | string}} at
 */
const walk_from = async (ns, seed, steps, at) => {
	const { fs } = ns;
	const project = fs.project.path;
	const fail = (/** @type {number | string} */ step, /** @type {string} */ what) => {
		throw new WalkBroke(seed, step, what);
	};
	const project_before = await outside(fs.project.readonly());
	const scratch = await fs.open_dir(`${project}/scratch`);
	await scratch.write('side.txt', 'side');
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

	const random = prng(seed);
	const pick = (/** @type {ReadonlyArray<any>} */ items) =>
		items[Math.floor(random() * items.length)];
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
		// the root's handle half the time, so the ops that only it reaches stay common
		const held = random() < 0.5 ? handles[0] : pick(handles);
		const from = pick(random() < 0.25 ? ODD_PATHS : PATHS);
		const to = pick(random() < 0.25 ? ODD_PATHS : PATHS);
		const data = pick(DATA);
		const target = pick(TARGETS);
		const roll = random();
		const kept_at = kept.length === 0 ? undefined : pick(kept);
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
		const dir = held.dir;
		// a write op through a read-only handle, which lacks it, is borrowed from the root's
		const method = (/** @type {string} */ name) => {
			const own = dir[name];
			return typeof own === 'function' ? own.bind(dir) : root[name].bind(dir);
		};
		if (roll < 0.06 && kept_at !== undefined) {
			through_kept = kept_at;
			op = kept_at.writes ? 'kept_write' : 'kept_read';
			label = `${kept_at.name} ${op}${kept_at.writes ? ` ${JSON.stringify(data)}` : ''}`;
			call = kept_at.writes
				? () => kept_at.file.write(data)
				: () => kept_at.file.read_all({ max_bytes: 100 });
		} else if (roll < 0.09 && kept_at !== undefined) {
			through_kept = kept_at;
			op = 'kept_close';
			label = `${kept_at.name} close`;
			call = () => kept_at.file.close();
			then = () => {
				kept.splice(kept.indexOf(kept_at), 1);
			};
		} else {
			const which = random();
			const a = JSON.stringify(from);
			const b = JSON.stringify(to);
			const p = value_of(from);
			const q = value_of(to);
			const choices = [
				['stat', `stat ${a}`, () => dir.stat(p)],
				['stat', `stat ${a} nofollow`, () => dir.stat(p, { follow: false })],
				['exists', `exists ${a}`, () => dir.exists(p)],
				['read', `read_text ${a}`, async () => (await dir.read_text(p)).length],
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
				['remove', `remove ${a}`, () => method('remove')(p)],
				['remove', `remove ${a} recursive`, () => method('remove')(p, { recursive: true })],
				['remove', `remove ${a} missing_ok`, () => method('remove')(p, { missing_ok: true })],
				[
					'symlink',
					`symlink ${a} ${JSON.stringify(target)}`,
					() => method('symlink')(p, value_of(target))
				],
				['set_mode', `set_mode ${a}`, null],
				['set_times', `set_times ${a}`, () => method('set_times')(p, { mtime_ms: 1e12 })],
				['sync', 'sync', () => method('sync')()],
				['dir', `dir ${a}`, () => dir.dir(p)],
				['readonly', 'readonly', () => dir.readonly()]
			];
			const choice = choices[Math.floor(which * choices.length)];
			op = choice[0];
			label = `${held.name} ${choice[1]}`;
			call = choice[2];
			if (op === 'set_mode') {
				let mode = pick(MODES);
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
				? ((await gone_handle_of(root, held, handles[0], op, value_of(from))) ??
					(await skip_of(dir, op, label, value_of(from), value_of(to), kept.length > 0)))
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
	return { seed, steps: printed, tree: final };
};

/**
 * The finding a step through `held` matches when the directory it was made on is gone, read
 * through `root`, the root's handle: one on the way to it, or it, is now a symlink that reaches
 * no directory, or the step names the handle's own directory, which is missing or a file.
 * @param {any} root
 * @param {Held} held
 * @param {Held} rooted - the root's own
 * @param {string} op
 * @param {string} path - the step's first path
 * @returns {Promise<keyof typeof FINDINGS | undefined>}
 */
const gone_handle_of = async (root, held, rooted, op, path) => {
	const beneath = narrowed_scope(held.real, rooted.real);
	if (beneath === '' || beneath === '\0') return undefined;
	const names = beneath.split('/');
	for (let i = 1; i <= names.length; i++) {
		const at = names.slice(0, i).join('/');
		const link = (await root.stat(at, { follow: false }).catch(() => null))?.kind === 'symlink';
		if (link && (await root.stat(at).catch(() => null))?.kind !== 'directory') {
			return 'a_handle_on_a_failing_link';
		}
	}
	const own = op !== 'dir' && op !== 'readonly' && op !== 'sync' && lexical(path) === '';
	if (
		own &&
		(await root.stat(beneath, { follow: false }).catch(() => null))?.kind !== 'directory'
	) {
		return 'the_own_directory_of_a_gone_handle';
	}
	return undefined;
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
 * @param {boolean} keeps - whether the walk keeps a file open
 * @returns {Promise<keyof typeof RULES | keyof typeof FINDINGS | undefined>}
 */
const skip_of = async (dir, op, label, from, to, keeps) => {
	const recursive = label.endsWith(' recursive');
	const stat = (/** @type {string} */ at) => dir.stat(at).catch(() => null);
	const lstat = (/** @type {string} */ at) => dir.stat(at, { follow: false }).catch(() => null);
	const dangles = async (/** @type {string} */ at) =>
		(await lstat(at))?.kind === 'symlink' && (await dir.exists(at).catch(() => true)) === false;
	/** Each path `path`'s names lead through, the shortest first, `path` itself last. */
	const prefixes = (/** @type {string} */ path) => {
		const names = path.replace(/\/+$/, '').split('/');
		return names.map((_, i) => names.slice(0, i + 1).join('/'));
	};
	const fails = (/** @type {string} */ at) =>
		dir.exists(at).then(
			() => false,
			() => true
		);
	const slashed_write =
		(op === 'write' && !label.endsWith(' atomic')) ||
		(op === 'open_write' && !label.includes('"new"'));
	if (
		slashed_write &&
		from.endsWith('/') &&
		(await lstat(from.replace(/\/+$/, '')))?.kind === 'symlink' &&
		(await fails(from))
	) {
		return 'a_slashed_write_through_a_failing_link';
	}
	if (op === 'write') {
		if (
			label.endsWith(' create_new') &&
			(await lstat(from))?.kind === 'symlink' &&
			(await fails(from))
		) {
			return 'create_new_on_a_link_that_fails';
		}
		return undefined;
	}
	if (op === 'mkdir') {
		if (!recursive) return undefined;
		for (const at of prefixes(from)) {
			if (await dangles(at)) return 'mkdir_through_a_dangling_link';
		}
		return undefined;
	}
	if (op !== 'copy' && op !== 'rename') return undefined;
	const source = await stat(from);
	const source_link = (await lstat(from))?.kind === 'symlink';
	const parents = to.startsWith('/') ? [] : prefixes(to).slice(0, -1);
	// only where the destination resolves beneath the handle, dangling or not, so a copy onto a
	// symlink that loops or leaves runs as `two_ends_refused`, its tree held
	if (
		op === 'copy' &&
		!recursive &&
		source?.kind === 'directory' &&
		(await lstat(to)) !== null &&
		(await dir.stat(to).then(
			() => true,
			() => false
		))
	) {
		return 'copy_a_directory_onto_an_entry';
	}
	// both ends refused, each found by what's there: the source missing (or, for a copy without
	// recursive, a directory or a dangling symlink), and the destination's way through something
	// not a directory or, for a copy, its final name a symlink
	const source_refused =
		(await lstat(from)) === null ||
		(op === 'copy' && !recursive && (source === null || source.kind === 'directory'));
	if (source_refused && to !== '' && !to.startsWith('/')) {
		for (const at of parents) {
			if ((await stat(at))?.kind !== 'directory') return 'two_ends_refused';
		}
		if (op === 'copy' && (await lstat(to))?.kind === 'symlink') return 'two_ends_refused';
	}
	if (op === 'rename') return undefined;
	const source_dangles = await dangles(from);
	if (recursive && source_dangles && (await lstat(to))?.kind === 'symlink') {
		return 'copy_a_dangling_link_onto_a_link';
	}
	if (
		recursive &&
		source_dangles &&
		to.endsWith('/') &&
		(await lstat(to.replace(/\/+$/, '')))?.kind === 'file'
	) {
		return 'copy_a_dangling_link_to_a_file_slashed';
	}
	if (recursive) {
		for (const at of parents) {
			if (await dangles(at)) return 'mkdir_through_a_dangling_link';
		}
	}
	if (!recursive || (source === null && !source_link)) return undefined;
	const parent = parents.length > 0 ? await stat(/** @type {string} */ (parents.at(-1))) : null;
	// a source that's there, or a dangling symlink, which gro copies as the link, unlike one that
	// loops or leaves the handle, which both refuse first
	const copied = source !== null || source_dangles;
	if (copied && (parent?.kind === 'directory' || (parent?.kind === 'file' && source === null))) {
		return 'copy_recursive_making_parents_that_are_there';
	}
	if (await dangles(to)) return 'copy_recursive_onto_a_dangling_link';
	if (keeps && (await stat(to))?.kind === 'file') return 'copy_recursive_over_a_file_held_open';
	return undefined;
};
