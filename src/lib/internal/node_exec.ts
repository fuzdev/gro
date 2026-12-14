/**
 * Replaces the Node gro's process with another `node`, so a command is one process
 * that gets each signal once and ends as the program it became does.
 *
 * Node-only.
 *
 * @module
 */

const host_process = globalThis.process;

// the part of a pipe stream's undocumented handle used here, absent for a file
interface StreamHandle {
	setBlocking?: (blocking: boolean) => number;
}

/**
 * Replaces this process with the same `node` running `node_args`, with the same working directory,
 * environment, and stdio. No exit handler or `finally` runs, and a write still queued is lost,
 * so call it before anything writes to a stream or reads stdin.
 * @param node_args - the arguments after `argv[0]`
 * @throws `Error` on a platform without `execve`, like Windows
 */
export const exec_node = (node_args: ReadonlyArray<string>): never => {
	if (!host_process.execve) throw new Error('Gro needs a platform with `execve`');
	// Node makes an output pipe non-blocking when it opens the stream, as importing `node:util`
	// alone does for stderr, and undoes it only as it exits, so without this the pipe would stay
	// non-blocking for everything that holds it, the new program included
	for (const stream of [host_process.stdout, host_process.stderr]) {
		(stream as { _handle?: StreamHandle | null })._handle?.setBlocking?.(true);
	}
	return host_process.execve(
		host_process.execPath,
		[host_process.execPath, ...node_args],
		host_process.env
	);
};
