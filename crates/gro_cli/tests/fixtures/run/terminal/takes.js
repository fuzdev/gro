// a program that takes the terminal's foreground, then what the case its argument
// names has after it
import { args } from '@fuzdev/gro/args.ts';
import { exit } from '@fuzdev/gro/exit.ts';
import { fs } from '@fuzdev/gro/fs.ts';
import { spawn } from '@fuzdev/gro/spawn.ts';

const python3 = spawn.program('python3');
const out = await fs.open_dir(`${fs.project.path}/out`);
const forever = () => new Promise((resolve) => setTimeout(resolve, 120_000));

const cases = {
	// nothing that touches the terminal
	keys: async () => {
		await python3.run(['-I', 'takes.py']);
		await out.write('going_on', '');
		await forever();
	},
	// a program that sets the terminal's modes
	modes: async () => {
		await python3.run(['-I', 'takes.py']);
		await python3.run(['-I', 'sets_modes.py']);
	},
	// one that reads it, the first killed while it holds the foreground
	killed: async () => {
		const result = await python3.run(['-I', 'takes.py', 'holds'], { timeout_ms: 3000 });
		await out.write('ended', result.kind === 'timed_out' ? 'timed out' : 'ended itself');
		await python3.run(['-I', 'reads.py']);
	},
	// the run's end once the shell has seen the first, which still holds it
	exits: async () => {
		void python3.run(['-I', 'takes.py', 'holds']);
		while (!(await out.exists('seen'))) await new Promise((resolve) => setTimeout(resolve, 10));
		exit(3);
	},
	// the same, in a run in the background
	background_takes: () => cases.keys(),
	// one that takes it once the job has been moved to the background
	moved: async () => {
		await python3.run(['-I', 'takes.py', 'waits']);
		await out.write('going_on', '');
		await forever();
	},
	// no program that takes it, in a run in the background
	background: async () => {
		await python3.run(['-I', 'inherits.py']);
		await out.write('going_on', '');
		await forever();
	}
};
await cases[args[0]]();
