// What the differentials' oracles share: reading the mode they run in, launching the Node gro, and
// writing or checking the `expected.json` beside each. An oracle (`oracle.js` in a fixture
// directory under `crates/`) keeps its cases and its normalizing, and takes the rest from here.
//
// `node oracle.js --write` writes what Node did to `expected.json`; `node oracle.js --check`
// compares the file with it and exits 1 naming what differs. Any other arguments print the usage
// and exit 2, before a case runs.

import { readFileSync, realpathSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';

/** @typedef {'--write' | '--check'} OracleMode */

/**
 * The mode the oracle runs in, from its arguments. Exits 2 with the usage on any other arguments.
 * @returns {OracleMode}
 */
export const read_oracle_mode = () => {
	const mode = process.argv[2];
	if ((mode === '--write' || mode === '--check') && process.argv.length === 3) return mode;
	console.error('usage: node oracle.js --write | --check');
	process.exit(2);
};

/** The checkout this file is in, by its real path. */
export const CHECKOUT = realpathSync(join(import.meta.dirname, '..'));

/**
 * Node's arguments that start the Node gro in `src/lib` as `spawn_with_loader_args` launches it,
 * the loader's hooks registered by its file URL; the command line follows them.
 * @returns {Array<string>}
 */
export const node_gro_launch = () => {
	const lib = join(CHECKOUT, 'src/lib');
	const register = `data:text/javascript,${encodeURIComponent(
		`import {registerHooks} from "node:module"; import {resolve, load} from ${JSON.stringify(
			pathToFileURL(join(lib, 'loader.ts')).href
		)}; registerHooks({resolve, load});`
	)}`;
	return [
		'--import',
		register,
		'--experimental-import-meta-resolve',
		'-C',
		'development',
		join(lib, 'invoke.ts')
	];
};

/**
 * Writes `results` to `expected.json` in `dir`, or checks the file holds them, setting the exit
 * code to 1 with what Node did when it doesn't.
 * @param {OracleMode} mode
 * @param {string} dir the oracle's directory
 * @param {unknown} results what Node did, written as tab-indented JSON
 * @param {{subject: string, verb: string, expected?: (text: string) => string}} options
 * 	`subject` and `verb` name what the file records, as `the Node gro` and `prints`; `expected`
 * 	maps the file's text before it's compared, for cases a check skipped
 */
export const finish_oracle = (mode, dir, results, { subject, verb, expected = (text) => text }) => {
	const expected_path = join(dir, 'expected.json');
	const actual = `${JSON.stringify(results, null, '\t')}\n`;
	if (mode === '--write') {
		writeFileSync(expected_path, actual);
		return;
	}
	if (expected(readFileSync(expected_path, 'utf8')) !== actual) {
		console.error(
			`${expected_path} isn't what ${subject} ${verb} under ${process.version}. ` +
				`If the change is meant, regenerate it with \`node ${join(dir, 'oracle.js')} --write\` ` +
				`and review the diff. ${subject[0].toUpperCase()}${subject.slice(1)} ${verb}:\n${actual}`
		);
		process.exitCode = 1;
	}
};
