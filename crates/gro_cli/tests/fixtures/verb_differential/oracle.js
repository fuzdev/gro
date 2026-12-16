// The oracle of the verb's differential: runs each case in `cases.json` under this Node on the
// Node gro in `src/lib`, launched as `spawn_with_loader_args` launches it, and writes what each
// printed to `expected.json` (`node oracle.js --write`) or checks the file against it
// (`node oracle.js --check`, exit 1 naming what differs). `expected.json` is never edited by hand:
// `tests/verb_differential.rs` holds gro to it, but where a case's `differs` names a declared
// difference.
//
// A case runs in a fresh copy of the project, its `files` written over it, beside a
// `node_modules` that links the checkout's, where the project's tools and Gro's peers are
// installed, in a directory under the OS temp directory, so no `package.json` above it is read.
// Both consoles break an inspected array whose string reaches 66 characters onto lines of their
// own, so a one-string array holding the root is laid out by the root's length alone, and is read
// on one line whatever the length (`unwrap_root_arrays`). Its environment
// holds `PATH`, for the tools' `node`, and a `HOME` that's an empty directory of its own, never
// the developer's. What it printed is normalized as gro's test normalizes it: the
// project's root as `{root}`, gro's version as `{version}`, and each duration as `{ms}`.

import { spawnSync } from 'node:child_process';
import {
	mkdirSync,
	mkdtempSync,
	readFileSync,
	realpathSync,
	rmSync,
	symlinkSync,
	writeFileSync
} from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';

import {
	CHECKOUT,
	finish_oracle,
	node_gro_launch,
	read_oracle_mode
} from '../../../../oracle_runner.js';

const mode = read_oracle_mode();
const dir = realpathSync(import.meta.dirname);

/** @typedef {{code: number, stdout: string, stderr: string}} Output */
/** @typedef {{name: string, args: Array<string>, files?: Record<string, string>}} Case */

/** @type {{project: Record<string, string>, cases: Array<Case>}} */
const { project, cases } = JSON.parse(readFileSync(join(dir, 'cases.json'), 'utf8'));

/** @type {string} */
const version = JSON.parse(readFileSync(join(CHECKOUT, 'package.json'), 'utf8')).version;

const launch = node_gro_launch();

/**
 * `text` with each array the console broke onto lines that holds one string, `{root}` or a path
 * under it, on one line, as the console prints it when the string is short.
 * @param {string} text
 */
const unwrap_root_arrays = (text) =>
	text.replace(/\[\n {2}('\{root\}(?:\/[^'\n]*)?')\n\]/g, (_, string) => `[ ${string} ]`);

/**
 * `text` with the project's `root`, gro's version, and each duration normalized.
 * @param {string} text
 * @param {string} root
 */
const normalize = (text, root) =>
	unwrap_root_arrays(text.replaceAll(root, '{root}'))
		.replaceAll(version, '{version}')
		.replace(/\d[\d,]*(?:\.\d+)?ms/g, '{ms}');

/**
 * Runs `test_case` under Node in a fresh copy of the project.
 * @param {Case} test_case
 * @returns {Output}
 */
const run = (test_case) => {
	const scratch = realpathSync(mkdtempSync(join(tmpdir(), 'vd')));
	try {
		const root = join(scratch, 'p');
		const home = join(scratch, 'home');
		mkdirSync(home);
		for (const [path, content] of Object.entries({ ...project, ...test_case.files })) {
			mkdirSync(dirname(join(root, path)), { recursive: true });
			writeFileSync(join(root, path), content);
		}
		symlinkSync(join(CHECKOUT, 'node_modules'), join(root, 'node_modules'));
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
			stdout: normalize(result.stdout, root),
			stderr: normalize(result.stderr, root)
		};
	} finally {
		rmSync(scratch, { recursive: true, force: true });
	}
};

/** @type {Record<string, Output>} */
const results = {};
for (const test_case of cases) results[test_case.name] = run(test_case);

finish_oracle(mode, dir, results, { subject: 'the Node gro', verb: 'prints' });
