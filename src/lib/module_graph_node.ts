import type { PathId } from '@fuzdev/fuz_util/path.ts';

import type { CreateModuleGraph, FileChangeCallback } from './module_graph.ts';
import type { Filer, filter_dependents } from './internal/filer.ts';

interface LoadedFiler {
	filer: Filer;
	filter_dependents: typeof filter_dependents;
}

/**
 * Creates the Node `ModuleGraph`, which watches `watch.dir` with chokidar and reads each module's
 * imports. Its implementation, chokidar and the import parser included, is imported on first use.
 *
 * Bare and `#` imports resolve with `import.meta.resolve` against their importer, which Node
 * honors only under `--experimental-import-meta-resolve`, as the `gro` CLI and
 * `spawn_with_loader` pass it. Without the flag Node resolves them as if Gro's own module had
 * imported them. One Gro can resolve, like a package both depend on or Gro's own `#lib/*`, is then
 * an edge to Gro's file, and one it can't is logged as an error and gives no edge.
 */
export const create_node_module_graph: CreateModuleGraph = (options) => {
	const { watch, log } = options;
	let loading: Promise<LoadedFiler> | undefined;
	let closed = false;
	let closing: Promise<void> | undefined;

	// re-checks `closed` after the await, so a query racing `close` rejects
	// instead of reading a cleaned-up Filer
	const load = async (): Promise<LoadedFiler> => {
		if (closed) throw Error('ModuleGraph is closed');
		loading ??= (async () => {
			const { Filer, filter_dependents } = await import('./internal/filer.ts');
			const filer = new Filer({
				dir: watch.dir,
				filter: watch.filter,
				on_error: (error) => (log ?? console).warn('watch error, changes may be missed:', error),
				log
			});
			await filer.init();
			return { filer, filter_dependents };
		})();
		const loaded = await loading;
		if (closed) throw Error('ModuleGraph is closed');
		return loaded;
	};

	return {
		modules: async (filter) => {
			const { filer } = await load();
			const ids: Array<PathId> = [];
			for (const disknode of filer.files.values()) {
				if (disknode.external || disknode.contents === null) continue;
				if (filter && !filter(disknode.id)) continue;
				ids.push(disknode.id);
			}
			return ids;
		},
		dependents: async (id, filter) => {
			const { filer, filter_dependents } = await load();
			const disknode = filer.get_by_id(id);
			if (!disknode) return new Set();
			return filter_dependents(disknode, filer.get_by_id, filter, log);
		},
		watch: async (on_change: FileChangeCallback) => {
			const { filer } = await load();
			const unwatch = await filer.watch((change, disknode) => {
				if (disknode.external) return;
				if (change.type !== 'delete' && disknode.contents === null) {
					// the Filer holds imported paths that don't exist, so a file created later links
					if (change.type === 'add') return;
					// a change whose read found no file, like a save racing a delete, is a deletion
					on_change({ type: 'delete', id: disknode.id });
					return;
				}
				on_change({ type: change.type, id: disknode.id });
			});
			if (closed) {
				unwatch();
				throw Error('ModuleGraph is closed');
			}
			return () => {
				unwatch();
				return Promise.resolve();
			};
		},
		close: () =>
			(closing ??= (async () => {
				closed = true;
				if (!loading) return;
				const l = loading;
				loading = undefined;
				let loaded: LoadedFiler;
				try {
					loaded = await l;
				} catch {
					return; // a failed load already cleaned up
				}
				await loaded.filer.close();
			})())
	};
};
