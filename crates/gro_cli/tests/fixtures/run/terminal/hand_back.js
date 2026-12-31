// a program that takes the terminal's foreground and hands it back, then one
// that reads the terminal
import { spawn } from '@fuzdev/gro/spawn.ts';

const python3 = spawn.program('python3');
await python3.run(['-I', 'takes.py']);
await python3.run(['-I', 'reads.py']);
