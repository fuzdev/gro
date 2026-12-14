/**
 * Runs a child that decides how its host's `SIGTERM` ends, for `gro run`,
 * which is like the script it runs.
 *
 * Node-only.
 *
 * @module
 */

import type { SpawnChild, SpawnProgram, SpawnResult } from '../spawn.ts';

/**
 * Runs the program with stdio inherited, as `SpawnProgram.run` does, but a `SIGTERM` of this
 * process is passed on and waited out rather than ending it, so a server that shuts down
 * cleanly on one ends the host with its own exit code, where a host that died by the signal
 * would read as killed whatever the child did. Each `SIGTERM` is passed on, and a child that
 * ignores them keeps the host running, as it would by itself.
 *
 * A `SIGTERM` sent to the whole process group reaches the child by itself too, so more than once.
 *
 * The listener also makes the spawn module's own signal hook stand aside for every child of this
 * process, so only a process with no other child and nothing to do after this one may call it.
 * @param args - the arguments after `argv[0]`
 * @returns how the child ended, whether or not a signal was passed on
 * @throws `SpawnError` - `launch_failed`
 */
export const run_until_child_ends = async (
	program: SpawnProgram,
	args: ReadonlyArray<string>
): Promise<SpawnResult> => {
	const host_process = globalThis.process;
	let child: SpawnChild | undefined;
	let signaled = false;
	const on_sigterm = (): void => {
		signaled = true;
		child?.kill('SIGTERM');
	};
	host_process.on('SIGTERM', on_sigterm);
	try {
		child = await program.start(args, { stdio: 'inherit' });
		// one that arrived while the child launched
		if (signaled) child.kill('SIGTERM');
		return await child.closed;
	} finally {
		host_process.off('SIGTERM', on_sigterm);
	}
};
