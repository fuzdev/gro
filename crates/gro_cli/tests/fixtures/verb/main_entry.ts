import { fs } from '@fuzdev/gro/fs.ts';
import { env } from '@fuzdev/gro/env.ts';
import { spawn } from '@fuzdev/gro/spawn.ts';
import { stdout } from '@fuzdev/gro/stdout.ts';
import { stderr } from '@fuzdev/gro/stderr.ts';
import { args } from '@fuzdev/gro/args.ts';
import { cwd } from '@fuzdev/gro/cwd.ts';
import { set_exit_code } from '@fuzdev/gro/exit.ts';
import { binary_main } from '@fuzdev/gro/binary_main.ts';

await binary_main({
	args,
	fs,
	env,
	spawn,
	stdout,
	stderr,
	cwd,
	set_exit_code,
	import_url: (url) => import(url),
	// format-ignore
	plan: {"home":"/home/fixture","log_level":"warn","version":"0.0.0-fixture","cli_name":"{binary}","command_line":"{binary} gen","grant_flags":["--allow-read=src","-A"],"node_command":"node_modules/.bin/gro gen src/lib/x.gen.ts","vitest_module_cache":"/home/fixture/p/node_modules/.vite/vitest/boxed-module-cache","diffs_policy":false,"listed_task":{"entry":"src/routes/post.task.ts","invokes":["gen","format"]}}
});
