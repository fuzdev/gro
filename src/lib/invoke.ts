import { gro_main, log_cli_error, to_exit_code } from './gro_main.ts';
import { fs } from './fs.ts';
import { spawn } from './spawn.ts';
import { create_fs_paths } from './fs_paths.ts';
import { cwd } from './cwd.ts';
import { args } from './args.ts';
import { env } from './env.ts';
import { exit, set_exit_code } from './exit.ts';
import { stderr } from './stderr.ts';
import { stdout } from './stdout.ts';
import { listen_to_node_process } from './internal/node_cli_process.ts';
import { import_module_node } from './internal/node_import_module.ts';
import { exec_run_script } from './internal/node_run_script.ts';
import { create_node_platform, NODE_COMMAND_PLAN } from './internal/node_platform.ts';

/*

This module is the Node gro CLI's entry, its composition root:
the fs, env, spawn, and stream host modules, `PUBLIC_LOG_LEVEL`, the project loader, and the platform enter here,
and `gro_main` (`gro_main.ts`) runs what the CLI args name with them.
Only the Node-only parts stay here: `gro run <file>` becoming its script,
the listeners on the global `process`, and the exit's flush.

*/

/** How long an uncaught error's exit waits on a reader that isn't reading. */
const FLUSH_TIMEOUT_MS = 5_000;

// TODO: libuv clears `O_NONBLOCK` on the host's own stdio when it starts a child inheriting it,
// so after one a write past a pipe's buffer blocks in the kernel, where this timer can't reach

/**
 * Waits for what's been written so far to be accepted,
 * as `exit` drops writes still queued for a slow reader on a pipe,
 * and at most `FLUSH_TIMEOUT_MS`, so a reader that never reads can't hold the exit.
 */
const flush_output = async (): Promise<void> => {
	await Promise.race([
		Promise.all([stdout.write(''), stderr.write('')]),
		new Promise((resolve) => {
			setTimeout(resolve, FLUSH_TIMEOUT_MS).unref();
		})
	]);
};

// first, while no write is queued: `gro run <file>` is its script from here
exec_run_script(args, env.get('NODE_ENV'));

// handle uncaught errors, the spawn module's exit hook ending any child still running
listen_to_node_process((err, origin) => {
	// so every exit path carries the code, even if the flush below never settles
	set_exit_code(to_exit_code(err));
	log_cli_error(err, origin);
	void flush_output().finally(() => exit(to_exit_code(err)));
});

const fs_paths = create_fs_paths(fs, { cwd: cwd(), home: env.get('HOME') });

await gro_main({
	args,
	grant_flags: null,
	fs_paths,
	import_module: import_module_node,
	env,
	spawn,
	stdout,
	stderr,
	platform: await create_node_platform(fs_paths),
	plan: NODE_COMMAND_PLAN,
	log_level: env.get('PUBLIC_LOG_LEVEL')
});
