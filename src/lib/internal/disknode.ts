import type { PathId } from '@fuzdev/fuz_util/path.ts';

// TODO extract more here from Filer

export interface Disknode {
	id: PathId;
	// TODO figure out the best API that makes this lazy
	/**
	 * The file decoded as UTF-8. Invalid sequences, as in binary files, decode to U+FFFD.
	 * `null` when it hasn't been read, or isn't a readable regular file. The node still tracks its
	 * dependents.
	 */
	contents: string | null;
	/** Whether the file is outside the Filer's `root_dir` or rejected by its `filter`. */
	external: boolean;
	/**
	 * The BLAKE3 hash of the file's raw bytes, so binary files compare exactly.
	 * `null` when `contents` is `null`.
	 */
	content_hash: string | null;
	dependents: Map<PathId, Disknode>;
	dependencies: Map<PathId, Disknode>;
}
