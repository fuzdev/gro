import { describe, test, assert } from 'vitest';
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import * as s from '@fuzdev/fuz_schema/schema.ts';

import { paths } from './test_helpers.ts';
import {
	RuntimeStatus,
	parse_runtime_status_host_modules,
	render_runtime_status
} from '../docs/runtime_status_helpers.ts';

/*

`src/runtime_status.json` is kept by hand, and `src/docs/status.md`, generated from it, is the one
place the runtime's docs say what's built. So the data is held to what the repo can check:
its builtins are exactly the grants table's, the ones it says gro runs are the ones no fallback
of the grants table reaches, and every doc it names is a file with that heading.
Whether a row's state is true is review's.

*/

const DOCS_DIR = join(paths.root, 'src/docs');

const read_status = (): RuntimeStatus =>
	s.parse_or_throw(
		RuntimeStatus,
		JSON.parse(readFileSync(join(paths.root, 'src/runtime_status.json'), 'utf8'))
	);

/**
 * A heading's anchor, as GitHub makes it: lowercased, punctuation dropped, spaces to hyphens.
 */
const to_anchor = (heading: string): string =>
	heading
		.toLowerCase()
		.replace(/[^\p{L}\p{N} _-]/gu, '')
		.replaceAll(' ', '-');

/**
 * The anchors of a doc's headings, a `#` line inside a code fence being no heading.
 */
const read_anchors = (file: string): Set<string> => {
	const anchors: Set<string> = new Set();
	let fenced = false;
	for (const line of readFileSync(join(DOCS_DIR, file), 'utf8').split('\n')) {
		if (line.startsWith('```')) {
			fenced = !fenced;
		} else if (!fenced && /^#{1,6} /.test(line)) {
			anchors.add(to_anchor(line.replace(/^#+ /, '')));
		}
	}
	return anchors;
};

/**
 * The builtin gro leaves to the Node gro by a rule of its own, not for lack of grants:
 * the `BuiltinRow::Policy` row of `crates/gro_cli/src/verb/fallback.rs`.
 */
const POLICY_LEFT_TO_NODE = ['clean'];

interface BuiltinGrants {
	invokes?: Record<string, { when?: string }>;
}

const read_builtins = (): Record<string, BuiltinGrants | null> =>
	(
		JSON.parse(readFileSync(join(paths.root, 'src/builtin_grants.json'), 'utf8')) as {
			builtins: Record<string, BuiltinGrants | null>;
		}
	).builtins;

describe('runtime_status', () => {
	test('its builtins are exactly those of the grants table, each in one list', () => {
		const { commands } = read_status();
		const listed = [...commands.on_gro, ...commands.left_to_node, ...commands.own_words];
		assert.deepEqual([...listed].sort(), Object.keys(read_builtins()).sort());
		assert.equal(new Set(listed).size, listed.length, 'no builtin is listed twice');
	});

	test('the builtins it says gro runs are the ones no fallback reaches', () => {
		const builtins = Object.entries(read_builtins());
		// a builtin with no grants falls back, and so does one that always invokes one that does
		const left_to_node = new Set(POLICY_LEFT_TO_NODE);
		for (const [name, grants] of builtins) {
			if (grants === null) left_to_node.add(name);
		}
		for (let changed = true; changed;) {
			changed = false;
			for (const [name, grants] of builtins) {
				if (grants === null || left_to_node.has(name)) continue;
				const always_falls_back = Object.entries(grants.invokes ?? {}).some(
					([invoked, { when }]) => when === undefined && left_to_node.has(invoked)
				);
				if (always_falls_back) {
					left_to_node.add(name);
					changed = true;
				}
			}
		}
		assert.deepEqual(
			[...read_status().commands.on_gro].sort(),
			builtins
				.map(([name]) => name)
				.filter((name) => !left_to_node.has(name))
				.sort()
		);
	});

	test('every state is in the legend once, and every row uses one of them', () => {
		const status = read_status();
		const legend = status.states.map(({ state }) => state);
		assert.deepEqual(legend, ['built', 'in part', 'designed', 'planned', 'later']);
		for (const area of status.areas) {
			assert.ok(area.rows.length > 0, area.title);
			for (const row of area.rows) {
				assert.include(legend, row.state, row.what);
				assert.ok(row.docs.length > 0, row.what);
			}
		}
	});

	test('every doc a row names is a file with that heading', () => {
		const anchors: Map<string, Set<string>> = new Map();
		for (const area of read_status().areas) {
			for (const row of area.rows) {
				for (const doc of row.docs) {
					const [file, anchor] = doc.split('#') as [string, string | undefined];
					assert.ok(existsSync(join(DOCS_DIR, file)), doc);
					if (anchor === undefined) continue;
					let file_anchors = anchors.get(file);
					if (!file_anchors) anchors.set(file, (file_anchors = read_anchors(file)));
					assert.ok(file_anchors.has(anchor), `${doc} names no heading of ${file}`);
				}
			}
		}
	});

	test('the host modules render by what each is on gro, error modules left out', () => {
		const host_modules = parse_runtime_status_host_modules(
			'@fuzdev/gro/args.ts grant args\n' +
				'@fuzdev/gro/env_error.ts error EnvError\n' +
				'@fuzdev/gro/cwd.ts grant-free\n' +
				'@fuzdev/gro/watch.ts unbuilt\n'
		);
		assert.deepEqual(host_modules, { granted: ['args'], grant_free: ['cwd'], unbuilt: ['watch'] });
		const rendered = render_runtime_status(read_status(), host_modules);
		assert.include(rendered, '| built, each its own grant | `args` |');
		assert.include(rendered, '| not yet | `watch` |');
		assert.throws(() => parse_runtime_status_host_modules('@fuzdev/gro/x.ts shared\n'));
	});
});
