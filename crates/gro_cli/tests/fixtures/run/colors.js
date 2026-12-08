// Prints each stream's `colors` beside what the console's inspection hook is
// told of color for a value logged to that stream, on one line written raw.
import { stdout } from '@fuzdev/gro/stdout.ts';
import { stderr } from '@fuzdev/gro/stderr.ts';

const seen = {};
const probe = (level) => ({
	[Symbol.for('Deno.customInspect')]: (_inspect, options) => {
		seen[level] = options.colors;
		return '';
	}
});
console.log(probe('log'));
console.error(probe('error'));
const line = [stdout.colors, stderr.colors, seen.log, seen.error];
await stdout.write(`colors ${JSON.stringify(line)}\n`);
