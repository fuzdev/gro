import type { DirEntry, FileInfo, FileKind, FsReadDir } from '#lib/fs.ts';
import { FsError, is_fs_error } from '#lib/fs_error.ts';
import { fs_search } from '#lib/fs_search.ts';
import { is_gen_path, type Gen } from '#lib/gen.ts';
import { create_empty_gro_config } from '#lib/gro_config.ts';
import { to_search_filters_relative } from '#lib/paths.ts';

/*

Writes the fixture the policy diff's genfile search (gro's `run_entries`) is held to:
each case's tree under a project root, and the genfiles `gro gen` finds in its `src` with Gro's
default `search_filters`, as `find_genfiles` searches (`fs_search` with the filters made relative
to the root and `is_gen_path` as the file filter), or the kind of `FsError` the search throws.
The trees and the cases are here and the results are the search's, so the fixture is never
edited by hand, and `gro gen --check` fails when the search moves until it's regenerated,
the twin's test then failing where it hasn't followed.

The search reads the tree through a handle made of the case's entries, whose listing reports
each entry's kind without following a symlink and throws `permission_denied` for a directory
marked unreadable, as the fs host module's `list` does; the twin builds each tree on disk.
It composes the search as `find_genfiles` does rather than calling it, so a change to
`find_genfiles`'s own filters moves no case until this follows it.

*/

/**
 * An entry of a case's tree, by its path relative to the project root;
 * every directory holding one is a directory of the tree too.
 */
interface TreeEntry {
	path: string;
	kind: Exclude<FileKind, 'other'>;
	/**
	 * A symlink's target, as the link holds it.
	 */
	target?: string;
	/**
	 * A directory that can't be listed.
	 */
	unreadable?: true;
}

interface GenfileSearchCase {
	name: string;
	entries: Array<TreeEntry>;
}

/**
 * Where the handle says the project root is, which the found paths are made relative to.
 */
const ROOT = '/p';

const CASES: Array<GenfileSearchCase> = [
	{
		name: 'tree',
		entries: [
			{ path: 'package.json', kind: 'file' },
			{ path: 'gro.config.ts', kind: 'file' },
			{ path: 'gen_outside_src.gen.ts', kind: 'file' },
			{ path: 'src/a.gen.ts', kind: 'file' },
			{ path: 'src/a-b.gen.ts', kind: 'file' },
			{ path: 'src/a/z.gen.ts', kind: 'file' },
			{ path: 'src/a.gen.b.ts', kind: 'file' },
			{ path: 'src/A.GEN.ts', kind: 'file' },
			{ path: 'src/m.gen.svelte.ts', kind: 'file' },
			{ path: 'src/notes.gen.md', kind: 'file' },
			{ path: 'src/data.gen.json', kind: 'file' },
			{ path: 'src/.hidden.gen.ts', kind: 'file' },
			{ path: 'src/.dot/c.gen.ts', kind: 'file' },
			{ path: 'src/node_modules/d.gen.ts', kind: 'file' },
			{ path: 'src/build/e.gen.ts', kind: 'file' },
			{ path: 'src/dist/f.gen.ts', kind: 'file' },
			{ path: 'src/deep/node_modules/g.gen.ts', kind: 'file' },
			{ path: 'src/deep/build/h.gen.ts', kind: 'file' },
			{ path: 'src/deep/.git/i.gen.ts', kind: 'file' },
			{ path: 'src/builds/j.gen.ts', kind: 'file' },
			{ path: 'src/build.gen.ts', kind: 'file' },
			{ path: 'src/x/dist.gen.ts', kind: 'file' },
			{ path: 'src/Build/k.gen.ts', kind: 'file' },
			{ path: 'src/dir.gen.ts/inner.gen.js', kind: 'file' },
			{ path: 'src/empty', kind: 'directory' },
			{ path: 'src/linked_file.gen.ts', kind: 'symlink', target: 'a.gen.ts' },
			{ path: 'src/linked_dir', kind: 'symlink', target: 'a' },
			{ path: 'src/linked_dir.gen.ts', kind: 'symlink', target: 'a' },
			{ path: 'src/dangling.gen.ts', kind: 'symlink', target: 'missing.gen.ts' }
		]
	},
	{
		name: 'unreadable',
		entries: [
			{ path: 'src/a.gen.ts', kind: 'file' },
			{ path: 'src/locked', kind: 'directory', unreadable: true },
			{ path: 'src/locked/b.gen.ts', kind: 'file' },
			{ path: 'src/z.gen.ts', kind: 'file' }
		]
	},
	{
		name: 'no_src',
		entries: [{ path: 'lib/a.gen.ts', kind: 'file' }]
	}
];

/**
 * A handle on `ROOT` made of `entries`, serving what `fs_search` reads: `stat` and `list`.
 */
const to_tree_dir = (entries: Array<TreeEntry>): FsReadDir => {
	const kinds: Map<string, TreeEntry> = new Map();
	for (const entry of entries) {
		const parts = entry.path.split('/');
		for (let i = 1; i < parts.length; i++) {
			const dir = parts.slice(0, i).join('/');
			if (!kinds.has(dir)) kinds.set(dir, { path: dir, kind: 'directory' });
		}
		kinds.set(entry.path, entry);
	}
	const stat = (path: string): Promise<FileInfo | null> => {
		const entry = path === '' ? { kind: 'directory' as const } : kinds.get(path);
		return Promise.resolve(
			entry ? { kind: entry.kind, size: 0, mtime_ms: 0, mode: 0o755, nlink: 1 } : null
		);
	};
	async function* list(path = ''): AsyncIterable<DirEntry> {
		if (kinds.get(path)?.unreadable) throw new FsError('permission_denied', `${ROOT}/${path}`);
		const prefix = path === '' ? '' : path + '/';
		const children: Array<DirEntry> = [];
		for (const [child, entry] of kinds) {
			if (!child.startsWith(prefix)) continue;
			const name = child.slice(prefix.length);
			if (name.includes('/')) continue;
			children.push({ name, kind: entry.kind });
		}
		yield* children.sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
	}
	const dir: Pick<FsReadDir, 'path' | 'stat' | 'list'> = { path: ROOT, stat, list };
	return dir as FsReadDir;
};

/**
 * The genfiles `find_genfiles` finds in `src` beneath `dir` with the default config's filters,
 * by their paths relative to the root, or the kind of the `FsError` it throws.
 */
const search = async (
	dir: FsReadDir
): Promise<{ found: Array<string> | null; error: string | null }> => {
	const src = `${ROOT}/src`;
	try {
		const found = await fs_search(dir, {
			path: 'src',
			filter: to_search_filters_relative(create_empty_gro_config().search_filters, ROOT, src),
			file_filter: is_gen_path
		});
		return { found: found.map((file) => `src/${file.path}`), error: null };
	} catch (error) {
		if (is_fs_error(error)) return { found: null, error: error.kind };
		throw error;
	}
};

export const gen: Gen = async ({ origin_path }) => {
	const names: Set<string> = new Set();
	for (const { name } of CASES) {
		if (names.has(name)) throw Error(`two genfile search cases are named ${name}`);
		names.add(name);
	}
	const cases = [];
	for (const c of CASES) {
		cases.push({ ...c, ...(await search(to_tree_dir(c.entries))) });
	}
	const fixture = {
		description:
			"Each case's tree under a project root, and the genfiles `gro gen` finds in its `src` " +
			"with Gro's default `search_filters` (`find_genfiles` in `src/lib/gen.ts`), " +
			'by path from the root, or the kind of `FsError` the search throws. ' +
			`Generated by ${origin_path}, never edited by hand.`,
		cases
	};
	return {
		filename: '../../crates/gro_runtime/tests/fixtures/genfile_search.json',
		content: JSON.stringify(fixture, null, '\t') + '\n'
	};
};
