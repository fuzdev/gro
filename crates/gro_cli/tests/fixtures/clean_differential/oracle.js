// The oracle of `gro clean`'s differential: runs each case in `cases.json` under this Node on the
// Node gro in `src/lib`, launched as `spawn_with_loader_args` launches it, and writes what each
// did to `expected.json` (`node oracle.js --write`) or checks the file against it
// (`node oracle.js --check`, exit 1 naming what differs). `expected.json` is never edited by hand:
// `src/test/clean_differential.test.ts` checks it under Node, and it's what a clean of gro's own
// must do, case for case.
//
// A case runs in a fresh scratch directory under the OS temp directory, its `tree` made there
// (`cases.json`'s description has the form) and the project's files written into `p`, which holds
// no `node_modules` but what the tree makes, so nothing a case removes is outside the scratch
// directory. It runs in `p` with an environment holding `PATH` and a `HOME` of the scratch
// directory's own, never the developer's. What it did is its exit code, its stdout and stderr,
// and every entry of the scratch directory after the run, symlinks never followed, sorted by
// path: its kind, a link's target, and a file's text. The outputs are normalized: the scratch
// directory as `{scratch}`, gro's version as `{version}`, each duration as `{ms}`, and each stack
// frame of an error dropped, since a frame names a line of the Node gro's source, which no other
// implementation has.
//
// Node 26 deprecates `module.register()`, which the Node gro's launch calls, and warns on every
// run; that warning is Node's own about the launch, so the oracle turns it off by its code.

import { spawnSync } from 'node:child_process';
import {
	lstatSync,
	mkdirSync,
	mkdtempSync,
	readFileSync,
	readdirSync,
	readlinkSync,
	realpathSync,
	rmSync,
	symlinkSync,
	writeFileSync
} from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { pathToFileURL } from 'node:url';

const dir = realpathSync(import.meta.dirname);
const expected_path = join(dir, 'expected.json');
const checkout = join(dir, '../../../../..');
const lib = join(checkout, 'src/lib');

/** @typedef {{dir: string} | {file: string, content: string} | {link: string, target: string}} TreeEntry */
/** @typedef {{name: string, args: Array<string>, tree: Array<TreeEntry>}} Case */
/** @typedef {{path: string, kind: 'dir'} | {path: string, kind: 'file', content: string} | {path: string, kind: 'link', target: string} | {path: string, kind: 'other'}} Entry */
/** @typedef {{code: number, stdout: string, stderr: string, after: Array<Entry>}} Outcome */

/** @type {{project: Record<string, string>, cases: Array<Case>}} */
const { project, cases } = JSON.parse(readFileSync(join(dir, 'cases.json'), 'utf8'));

/** @type {string} */
const version = JSON.parse(readFileSync(join(checkout, 'package.json'), 'utf8')).version;

const SCRATCH = '{scratch}';

// `spawn_with_loader_args`'s launch, the loader registered by its file URL
const register = `data:text/javascript,${encodeURIComponent(
	`import {register} from "node:module"; register(${JSON.stringify(
		pathToFileURL(join(lib, 'loader.ts')).href
	)});`
)}`;
const launch = [
	'--disable-warning=DEP0205',
	'--import',
	register,
	'--experimental-import-meta-resolve',
	'-C',
	'development',
	join(lib, 'invoke.ts')
];

/**
 * `text` without the frames of an error's stack, `at` lines and the console's note of the
 * lines a cause's stack shares with its error's.
 * @param {string} text
 */
const strip_stack_frames = (text) =>
	text.replace(
		/\n +(?:at .*?|\.\.\. \d+ lines? matching cause stack trace \.\.\.)(?= \{$|$)/gm,
		''
	);

/**
 * `text` with the scratch directory, gro's version, and each duration normalized.
 * @param {string} text
 * @param {string} scratch
 */
const normalize = (text, scratch) =>
	strip_stack_frames(text.replaceAll(scratch, SCRATCH))
		.replaceAll(version, '{version}')
		.replace(/\d[\d,]*(?:\.\d+)?ms/g, '{ms}');

/**
 * Makes `tree` beneath `scratch`, each entry's parents as directories.
 * @param {string} scratch
 * @param {Array<TreeEntry>} tree
 */
const make_tree = (scratch, tree) => {
	for (const entry of tree) {
		if ('dir' in entry) {
			mkdirSync(join(scratch, entry.dir), { recursive: true });
		} else if ('file' in entry) {
			mkdirSync(dirname(join(scratch, entry.file)), { recursive: true });
			writeFileSync(join(scratch, entry.file), entry.content);
		} else {
			mkdirSync(dirname(join(scratch, entry.link)), { recursive: true });
			symlinkSync(entry.target.replaceAll(SCRATCH, scratch), join(scratch, entry.link));
		}
	}
};

/**
 * Every entry beneath `scratch`, symlinks never followed, sorted by path.
 * @param {string} scratch
 * @returns {Array<Entry>}
 */
const read_tree = (scratch) => {
	/** @type {Array<Entry>} */
	const entries = [];
	/** @param {string} path */
	const walk = (path) => {
		for (const name of readdirSync(join(scratch, path))) {
			const child = path ? `${path}/${name}` : name;
			const full = join(scratch, child);
			const stats = lstatSync(full);
			if (stats.isSymbolicLink()) {
				entries.push({
					path: child,
					kind: 'link',
					target: readlinkSync(full).replaceAll(scratch, SCRATCH)
				});
			} else if (stats.isDirectory()) {
				entries.push({ path: child, kind: 'dir' });
				walk(child);
			} else if (stats.isFile()) {
				entries.push({ path: child, kind: 'file', content: readFileSync(full, 'utf8') });
			} else {
				entries.push({ path: child, kind: 'other' });
			}
		}
	};
	walk('');
	return entries.sort((a, b) => (a.path < b.path ? -1 : a.path > b.path ? 1 : 0));
};

/**
 * Runs `test_case` under Node in a fresh scratch directory.
 * @param {Case} test_case
 * @returns {Outcome}
 */
const run = (test_case) => {
	const scratch = realpathSync(mkdtempSync(join(tmpdir(), 'cd')));
	try {
		const root = join(scratch, 'p');
		const home = join(scratch, 'home');
		mkdirSync(root);
		mkdirSync(home);
		make_tree(scratch, test_case.tree);
		for (const [path, content] of Object.entries(project)) {
			mkdirSync(dirname(join(root, path)), { recursive: true });
			writeFileSync(join(root, path), content);
		}
		const result = spawnSync(process.execPath, [...launch, ...test_case.args], {
			cwd: root,
			env: { PATH: process.env.PATH ?? '', HOME: home },
			encoding: 'utf8',
			stdio: ['ignore', 'pipe', 'pipe'],
			timeout: 60_000
		});
		if (result.error || result.signal !== null || result.status === null) {
			throw new Error(
				`the case ${test_case.name} didn't run under Node: ${result.error ?? result.signal}`
			);
		}
		return {
			code: result.status,
			stdout: normalize(result.stdout, scratch),
			stderr: normalize(result.stderr, scratch),
			after: read_tree(scratch)
		};
	} finally {
		rmSync(scratch, { recursive: true, force: true });
	}
};

/** @type {Record<string, Outcome>} */
const results = {};
for (const test_case of cases) results[test_case.name] = run(test_case);

const actual = `${JSON.stringify(results, null, '\t')}\n`;

const mode = process.argv[2];
if (mode === '--write' && process.argv.length === 3) {
	writeFileSync(expected_path, actual);
} else if (mode === '--check' && process.argv.length === 3) {
	const expected = readFileSync(expected_path, 'utf8');
	if (expected !== actual) {
		console.error(
			`${expected_path} isn't what the Node gro does under ${process.version}. ` +
				`If the change is meant, regenerate it with \`node ${join(dir, 'oracle.js')} --write\` ` +
				`and review the diff. The Node gro does:\n${actual}`
		);
		process.exitCode = 1;
	}
} else {
	console.error('usage: node oracle.js --write | --check');
	process.exitCode = 2;
}
