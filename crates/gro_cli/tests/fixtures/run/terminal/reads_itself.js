// Reads the terminal itself, a line at a time, writing each to `out/read` (`shell.py`'s
// `reads_itself`), and waits for the next until the terminal's keys end the run.
import { fs } from '@fuzdev/gro/fs.ts';
import { stdin } from '@fuzdev/gro/stdin.ts';

const out = await fs.open_dir(`${fs.project.path}/out`);
for await (const line of stdin) await out.write('read', line);
