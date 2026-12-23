import type { PathFilter, PathId } from '@fuzdev/fuz_util/path.ts';
import type { Logger } from '@fuzdev/fuz_util/log.ts';

/**
 * The project's module graph: which files exist under the watched directory
 * and which import which. Tasks and plugins get one on their context.
 * It loads on the first query, and a load that fails stays failed: later queries reject with the
 * same error. `close` tears it down for good.
 */
export interface ModuleGraph {
	/** Gets the ids of the project modules that exist on disk. */
	modules: (filter?: (id: PathId) => boolean) => Promise<Array<PathId>>;
	/**
	 * Gets every module that imports `id`, directly or transitively, `id` itself among them in an import
	 * cycle. `id` can be an imported path that doesn't exist yet. Type-only imports don't count.
	 *
	 * A module that reaches `id` only through a package's file outside the watched directory isn't
	 * found, since that file isn't read. That holds for a file imported only by package name, even when
	 * linked, and for one whose path from the watched directory passes through a `node_modules`.
	 * @param filter - narrows the results, not the traversal
	 */
	dependents: (id: PathId, filter?: (id: PathId) => boolean) => Promise<Set<PathId>>;
	/**
	 * Subscribes to changes of project modules, first calling `on_change`
	 * with an `add` for each module already in the graph.
	 * Changes are content-based, so saving a file unchanged emits nothing.
	 * @returns a function that unsubscribes
	 */
	watch: (on_change: FileChangeCallback) => Promise<() => Promise<void>>;
	/**
	 * Stops watching and drops the graph. A graph that never loaded closes without loading.
	 * Closing is permanent: later queries and watches reject, as do any pending when it's called.
	 * A `watch` pending when it's called may already have delivered its initial `add`s before rejecting.
	 * Every call returns the same teardown, so an awaited `close` means fully closed.
	 */
	close: () => Promise<void>;
}

export interface FileChange {
	type: FileChangeType;
	/** The file's absolute path. */
	id: PathId;
}

export type FileChangeType = 'add' | 'update' | 'delete';

export type FileChangeCallback = (change: FileChange) => void;

/** What a `ModuleGraph` watches, from `GroConfig.watch`. */
export interface WatchOptions {
	/**
	 * The directory to watch, which holds the project modules.
	 * A file outside it enters the graph only when a module in the graph imports it, and is read at
	 * most once: a later edit to it emits no change, and imports it gains or loses don't change
	 * the graph.
	 */
	dir: PathId;
	/**
	 * Excludes the paths it rejects from the change events and from the project modules.
	 * It's called with absolute paths, unlike `GroConfig.search_filters`,
	 * which get paths relative to the project root.
	 * It filters events, not the directory walk: a rejected directory is still watched,
	 * so each path below it is filtered on its own.
	 */
	filter: PathFilter | null;
}

export interface ModuleGraphOptions {
	watch: WatchOptions;
	/**
	 * Reports a watch error (`EACCES` reading a directory), a failure processing a change
	 * (an unexpected read error), a file whose imports don't parse, an import that doesn't resolve,
	 * and an error an `on_change` throws. Without it the first two go to `console` and the others
	 * are silent.
	 */
	log?: Logger;
}

/** Creates a `ModuleGraph`, as `create_node_module_graph` does on Node. */
export type CreateModuleGraph = (options: ModuleGraphOptions) => ModuleGraph;
