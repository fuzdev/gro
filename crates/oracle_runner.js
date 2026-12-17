// What the differentials' oracles share: reading the mode they run in, launching the Node gro, and
// writing or checking the `expected.json` beside each. An oracle (`oracle.js` in a fixture
// directory under `crates/`) keeps its cases and its normalizing, and takes the rest from here.
//
// `node oracle.js --write` writes what Node did to `expected.json`, printing each case it added,
// removed, or changed from the file it replaced; `node oracle.js --check` compares the file with it
// and exits 1 naming each case that differs, with its first line that does. Any other arguments print the usage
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
 * The cases of a recorded file's JSON, each by its name: a map's keys, or an array's items, each by
 * its `name` where it has one, else its index.
 * @param {unknown} json
 * @returns {Map<string, unknown>}
 */
const cases_of = (json) => {
	if (Array.isArray(json)) {
		return new Map(
			json.map((item, i) => [typeof item?.name === 'string' ? item.name : `[${i}]`, item])
		);
	}
	if (typeof json === 'object' && json !== null) return new Map(Object.entries(json));
	return new Map([['', json]]);
};

/**
 * What moved between two recordings, a line for each case added, removed, or changed, a changed one
 * with its first line that differs, each as tab-indented JSON prints it.
 * @param {string} before
 * @param {string} after
 * @returns {Array<string>}
 */
const cases_moved = (before, after) => {
	const was = cases_of(JSON.parse(before));
	const is = cases_of(JSON.parse(after));
	/** @type {Array<string>} */
	const moved = [];
	for (const [name, value] of is) {
		if (!was.has(name)) {
			moved.push(`added ${name}`);
			continue;
		}
		const old_lines = JSON.stringify(was.get(name), null, '\t').split('\n');
		const new_lines = JSON.stringify(value, null, '\t').split('\n');
		const at = new_lines.findIndex((line, i) => line !== old_lines[i]);
		const first = at === -1 && old_lines.length !== new_lines.length ? new_lines.length : at;
		if (first !== -1) {
			moved.push(
				`changed ${name}, first at its line ${first + 1}:\n` +
					`  was ${old_lines[first]?.trim() ?? '(no line)'}\n` +
					`  now ${new_lines[first]?.trim() ?? '(no line)'}`
			);
		}
	}
	for (const name of was.keys()) if (!is.has(name)) moved.push(`removed ${name}`);
	return moved;
};

/**
 * Writes `results` to `expected.json` in `dir`, printing what moved from the file it replaced, or
 * checks the file holds them, setting the exit code to 1 with each case that differs when it
 * doesn't.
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
		/** @type {string | undefined} */
		let before;
		try {
			before = readFileSync(expected_path, 'utf8');
		} catch {
			before = undefined;
		}
		writeFileSync(expected_path, actual);
		const moved =
			before === undefined ? ['every case: no file before'] : cases_moved(before, actual);
		if (moved.length > 0) console.error(`${expected_path} moved:\n${moved.join('\n')}`);
		return;
	}
	const recorded = expected(readFileSync(expected_path, 'utf8'));
	if (recorded !== actual) {
		const moved = cases_moved(recorded, actual);
		console.error(
			`${expected_path} isn't what ${subject} ${verb} under ${process.version}. ` +
				`If the change is meant, regenerate it with \`node ${join(dir, 'oracle.js')} --write\` ` +
				`and review the diff. What ${subject} ${verb} moved from the file:\n` +
				(moved.length > 0 ? moved.join('\n') : "no case, only the file's text")
		);
		process.exitCode = 1;
	}
};
