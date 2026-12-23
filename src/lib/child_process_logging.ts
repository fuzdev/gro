import { strip_ansi, strip_end } from '@fuzdev/fuz_util/string.ts';

import type { ProcessOutput } from './stdout.ts';
import type { SpawnChild } from './spawn.ts';

/**
 * Where a child's mapped output goes, like the `stdout` and `stderr` host modules.
 */
export interface ChildOutputTargets {
	stdout: ProcessOutput;
	stderr: ProcessOutput;
}

/**
 * Pipes both of a child's piped streams through `transform`, each write awaited,
 * so a slow reader paces the child.
 * @returns a promise that resolves once both streams have ended and been written
 */
const pipe_both = async (
	child: SpawnChild,
	transform: (data: string) => string,
	targets: ChildOutputTargets
): Promise<void> => {
	await Promise.all([
		pipe_mapped(child.stdout, targets.stdout, transform),
		pipe_mapped(child.stderr, targets.stderr, transform)
	]);
};

/**
 * Pipes `source` to `target` through `transform`, decoded as UTF-8 across chunk boundaries,
 * whole lines at a time, holding a chunk's text after its last newline until the next completes
 * it, so text a transform matches can't straddle two calls.
 */
const pipe_mapped = async (
	source: AsyncIterable<Uint8Array> | null,
	target: ProcessOutput,
	transform: (data: string) => string
): Promise<void> => {
	if (source === null) return;
	const decoder = new TextDecoder('utf-8', { ignoreBOM: true });
	let held = '';
	for await (const chunk of source) {
		const text = held + decoder.decode(chunk, { stream: true });
		const end = text.lastIndexOf('\n') + 1;
		held = text.slice(end);
		// `false` means the reader left: keep reading so the child never blocks on a full pipe
		if (end) await target.write(transform(text.slice(0, end)));
	}
	const rest = held + decoder.decode();
	if (rest) await target.write(transform(rest));
};

/**
 * Matches where a path starts: not after a character that usually makes it the rest of a longer path, a
 * glob, or a URL, reading past ANSI codes, which end in a letter, to the character before them.
 * An `=` may come before a path, as in `--config=/a`.
 */
const PATH_START = '(?<=(?:^|[^\\p{L}\\p{M}\\p{N}_.\\-+@~%#*/)\\]}])(?:\\x1b\\[[0-9;]*[A-Za-z])*)';

/**
 * Matches where a path's last segment ends: not before a character that would continue
 * its name, reading past ANSI codes as `PATH_START` does.
 */
const PATH_END = '(?!(?:\\x1b\\[[0-9;]*[A-Za-z])*[\\p{L}\\p{M}\\p{N}_.\\-+@~%=#])';

/**
 * Maps a child's piped output to `targets` with `cwd` replaced, keeping its ANSI codes when
 * `colors` and stripping them when not, so a child forced to color writes plain output where the
 * caller's output isn't colored.
 * The output is mapped a whole line at a time, so a path split across two reads is replaced,
 * and `cwd` is replaced only where it reads as a whole path or the start of one, so `/a/proj` leaves `/a/proj2`,
 * `/b/a/proj`, and `file:///a/proj` alone. A line with no newline yet, such as a prompt or a
 * progress line redrawn with `\r`, isn't written until it gets one or the output ends.
 * @param replacement - what `cwd` becomes in the output, inserted as is
 * @param cwd - the absolute path to replace
 * @param targets - where the output goes
 * @param colors - whether to keep the output's ANSI codes, as when both targets are colored
 * @returns a promise that resolves once the child's output has ended and been written, and rejects
 * when a write fails for another reason than its reader leaving
 */
export const map_child_process_output_cwd = (
	child: SpawnChild,
	replacement: string,
	cwd: string,
	targets: ChildOutputTargets,
	colors: boolean
): Promise<void> => {
	const color = colors ? (data: string): string => data : strip_ansi;
	// Escape special characters in the cwd for regexp safety
	const cwd_escaped = strip_end(cwd, '/').replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
	// a cwd of `/` names every path, so none is shortened
	if (!cwd_escaped) return pipe_both(child, color, targets);
	const cwd_reg_exp = new RegExp(PATH_START + cwd_escaped + PATH_END, 'gu');

	// a function, so a `$` in the replacement is never read as a pattern
	return pipe_both(child, (data) => color(data).replace(cwd_reg_exp, () => replacement), targets);
};
