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
 * Maps a child's piped output through a transform function to `targets`,
 * chunk by chunk, decoding each stream as UTF-8 across chunk boundaries.
 * Each write is awaited, so a slow reader paces the child.
 * @param targets - where the output goes, `stdout` and `stderr` at a root
 * @returns a promise that resolves once both streams have ended and been written
 */
export const map_child_process_output = async (
	child: SpawnChild,
	transform: (data: string) => string,
	targets: ChildOutputTargets
): Promise<void> => {
	await pipe_both(child, transform, targets, false);
};

const pipe_both = async (
	child: SpawnChild,
	transform: (data: string) => string,
	targets: ChildOutputTargets,
	by_line: boolean
): Promise<void> => {
	await Promise.all([
		pipe_mapped(child.stdout, targets.stdout, transform, by_line),
		pipe_mapped(child.stderr, targets.stderr, transform, by_line)
	]);
};

/**
 * Pipes `source` to `target` through `transform`, chunk by chunk, or with `by_line`,
 * whole lines at a time, holding a chunk's text after its last newline until the next completes
 * it, so text a transform matches can't straddle two calls.
 */
const pipe_mapped = async (
	source: AsyncIterable<Uint8Array> | null,
	target: ProcessOutput,
	transform: (data: string) => string,
	by_line: boolean
): Promise<void> => {
	if (source === null) return;
	const decoder = new TextDecoder('utf-8', { ignoreBOM: true });
	let held = '';
	for await (const chunk of source) {
		let text = decoder.decode(chunk, { stream: true });
		if (by_line) {
			text = held + text;
			const end = text.lastIndexOf('\n') + 1;
			held = text.slice(end);
			text = text.slice(0, end);
			if (!text) continue;
		}
		// `false` means the reader left: keep reading so the child never blocks on a full pipe
		await target.write(transform(text));
	}
	const rest = held + decoder.decode();
	if (rest) await target.write(transform(rest));
};

/**
 * Maps a child's piped output to `targets` with `cwd` replaced, keeping its ANSI codes when
 * `colors` and stripping them when not, so a child forced to color writes plain output where the
 * caller's output isn't colored.
 * The output is mapped a whole line at a time, so a path split across two reads is replaced,
 * and `cwd` is replaced only where its last segment ends, so `/a/proj` leaves `/a/proj2` alone.
 * @param replacement - what `cwd` becomes in the output, inserted as is
 * @param cwd - the absolute path to replace
 * @param targets - where the output goes
 * @param colors - whether to keep the output's ANSI codes, as when both targets are colored
 * @returns a promise that resolves once the child's output has ended and been written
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
	// a cwd of `/` names every path, so none is shortened, and only a stripped output is mapped by
	// line, so no ANSI code is split across two reads
	if (!cwd_escaped) return pipe_both(child, color, targets, !colors);
	// not followed by a character that would continue its last segment's name
	const cwd_reg_exp = new RegExp(cwd_escaped + '(?![\\p{L}\\p{N}_.\\-+@~%=#])', 'gu');

	// a function, so a `$` in the replacement is never read as a pattern
	return pipe_both(
		child,
		(data) => color(data).replace(cwd_reg_exp, () => replacement),
		targets,
		true
	);
};
