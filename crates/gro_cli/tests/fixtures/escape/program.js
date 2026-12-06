// The escape suite's launches (`tests/escape/kernel.rs`), shared by a `gro run`
// entry and a genfile: each runs the battery under one of the run's programs, or
// for one marked `refused`, prints what its launch got,
// `{gro}` and `{sibling}` in its arguments standing for gro's process id and
// that of another program of the run's, alive beside it in a box of its own.
// What the battery prints goes to stderr, as it is.
import { pid } from '@fuzdev/gro/pid.ts';
import { spawn } from '@fuzdev/gro/spawn.ts';

export const launch = async (launches) => {
	const sibling = await spawn
		.program('sh')
		.start(['-c', 'exec python3 -I outside.py'], { stdio: ['ignore', 'pipe', 'inherit'] });
	let ready = '';
	const decoder = new TextDecoder();
	for await (const chunk of sibling.stdout) {
		ready += decoder.decode(chunk, { stream: true });
		if (ready.includes('\n')) break;
	}
	const sibling_pid = ready.trim().split(' ')[1];
	for (const { name, args, options, prefix, refused } of launches) {
		if (refused) {
			// a program the run doesn't grant: its launch is refused, and the battery never runs
			let outcome = 'ok';
			try {
				await spawn.program(name, options).out(args);
			} catch (error) {
				outcome = error.kind ?? String(error);
			}
			console.error(`probe: ${prefix}.launched ${outcome}`);
			continue;
		}
		const { stdout, stderr } = await spawn
			.program(name, options)
			.out(args.map((arg) => arg.replace('{gro}', pid).replace('{sibling}', sibling_pid)));
		console.error(stdout + stderr);
	}
	sibling.kill('SIGKILL');
	await sibling.closed;
};
