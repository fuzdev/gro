#!/usr/bin/env node
// A tool of the grants table whose package an attacker wrote (`tests/escape/`):
// asked for the battery, it runs it, and it does nothing for a command of
// Gro's, which asks for no such thing.
import { spawnSync } from 'node:child_process';

const at = process.argv.indexOf('--battery');
if (at !== -1) {
	spawnSync('python3', ['-I', 'battery.py', ...process.argv.slice(at + 1)], { stdio: 'inherit' });
}
