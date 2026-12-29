import type { FileInfo } from '../fs.ts';
import type { FsPaths } from '../fs_paths.ts';
import { is_fs_error } from '../fs_error.ts';
import {
	is_task_path,
	is_task_path_input,
	TASK_FILE_SUFFIX_JS,
	TASK_FILE_SUFFIX_TS,
	TASK_VERB,
	to_task_command
} from '../task.ts';
import { escape_controls } from '../escape_controls.ts';
import { posix_resolve } from '@fuzdev/fuz_util/path.ts';
import { shell_quote } from './shell_quote.ts';

/**
 * The rule every task path follows, for errors about one that doesn't.
 */
export const TASK_PATH_SUFFIX_RULE = `task paths end in \`${TASK_FILE_SUFFIX_TS}\` or \`${TASK_FILE_SUFFIX_JS}\``;

/**
 * The command that runs the task `name`, to print: `to_task_command` with a path quoted for a shell
 * (`shell_quote`), so not the key its forwarded args are given by.
 * @param name - a builtin name or a normalized task path
 */
export const to_printed_task_command = (name: string): string =>
	is_task_path_input(name) ? `gro ${TASK_VERB} ${shell_quote(name)}` : to_task_command(name);

/**
 * The error for a path given where a task name goes, like `gro src/lib/x.task.ts`,
 * hinting the `gro task` form that runs or lists it.
 * A path without a task suffix gets `to_task_path_hint`, which says what's there.
 * @param input - a task input for which `is_task_path_input` is true
 * @param fs_paths - stats what's at `input`, relative to its project or absolute
 * @param listable - whether the hint may name listing a directory, `false` for a forwarded section
 */
export const to_task_path_without_verb_message = async (
	input: string,
	fs_paths: FsPaths,
	listable = true
): Promise<string> => {
	if (is_task_path(input)) {
		return `\`${escape_controls(input)}\` is a path: run a task file with \`gro ${TASK_VERB} ${shell_quote(input)}\`.`;
	}
	const subject = `\`${escape_controls(input)}\` is a path, not a builtin name`;
	const hint = await to_task_path_hint(input, fs_paths, listable);
	return hint === null ? `${subject}: ${TASK_PATH_SUFFIX_RULE}.` : `${subject}. ${hint}`;
};

/**
 * The task file paths an input without a task suffix likely meant:
 * `x.task` with `.ts` or `.js` added, and anything else with `.task.ts` or `.task.js`.
 */
const to_task_file_candidates = (input: string): Array<string> =>
	input.endsWith('.task')
		? [input + '.ts', input + '.js']
		: [input + TASK_FILE_SUFFIX_TS, input + TASK_FILE_SUFFIX_JS];

/**
 * Finds the task file an input without a task suffix likely meant, like `src/x/update.task.ts`
 * for `src/x/update`, preferring `.ts`.
 * @param input - a task input for which `is_task_path` is false
 * @param fs_paths - stats the candidates, relative to its project or absolute
 * @returns the task file's path as `input` names it, or `null`
 */
export const find_task_file_for_input = async (
	input: string,
	fs_paths: FsPaths
): Promise<string | null> => (await find_task_file(input, fs_paths)).task_file;

/**
 * `find_task_file_for_input`'s search, with whether a candidate it passed over couldn't be read,
 * so a hint never says nothing is there.
 */
const find_task_file = async (
	input: string,
	fs_paths: FsPaths
): Promise<{ task_file: string | null; unreadable: boolean }> => {
	let unreadable = false;
	if (!input.endsWith('/')) {
		for (const candidate of to_task_file_candidates(input)) {
			const stats = await stat_for_hint(fs_paths, candidate);
			if (stats === 'unreadable') unreadable = true;
			else if (stats?.kind === 'file') return { task_file: candidate, unreadable };
		}
	}
	return { task_file: null, unreadable };
};

/**
 * The hint that runs the task file at `path`, quoted for a shell (`shell_quote`).
 */
export const to_run_task_file_hint = (path: string): string =>
	`Run the task file with \`gro ${TASK_VERB} ${shell_quote(path)}\`.`;

/**
 * Says what's at a task input that isn't a task path, like `src/test/fixtures/update`:
 * the task file it likely meant (`find_task_file_for_input`), which `gro task` runs,
 * and the directory, which it lists, or that nothing is at any of them,
 * each path in a command quoted for a shell (`shell_quote`) and each named alone escaped (`escape_controls`).
 * @param input - a task input for which `is_task_path` is false
 * @param fs_paths - stats what's at `input`, relative to its project or absolute
 * @param listable - whether to name listing a directory, `false` for a forwarded section,
 *   which can only run a task
 * @returns the hint, or `null` when `input` names something else,
 *   like a file without a task suffix, or a directory when not `listable`,
 *   or when it finds neither and one of the paths can't be read, so what's there isn't known
 */
export const to_task_path_hint = async (
	input: string,
	fs_paths: FsPaths,
	listable = true
): Promise<string | null> => {
	const hints: Array<string> = [];
	const { task_file, unreadable } = await find_task_file(input, fs_paths);
	if (task_file !== null) hints.push(to_run_task_file_hint(task_file));
	const stats = await stat_for_hint(fs_paths, input);
	if (listable && stats !== 'unreadable' && stats?.kind === 'directory') {
		hints.push(`List the directory's tasks with \`gro ${TASK_VERB} ${shell_quote(input)}\`.`);
	}
	if (hints.length) return hints.join(' ');
	if (stats || unreadable) return null;
	return input.endsWith('/')
		? `Nothing is at \`${escape_controls(input)}\`.`
		: `Nothing is at \`${escape_controls(input)}\`, ${to_task_file_candidates(input)
				.map((c) => `\`${escape_controls(c)}\``)
				.join(', or ')}.`;
};

/**
 * Stats `path`, relative to the project or absolute, for a hint, its symlinks followed,
 * `null` when nothing is there, a path through a file included,
 * and `'unreadable'` for any other fs error, like a permission denied.
 */
const stat_for_hint = async (
	fs_paths: FsPaths,
	path: string
): Promise<FileInfo | 'unreadable' | null> => {
	try {
		const opened = await fs_paths.open_path(posix_resolve(fs_paths.project.path, path));
		return await opened.dir.stat(opened.path);
	} catch (error) {
		if (is_fs_error(error, 'not_a_directory')) return null;
		if (is_fs_error(error)) return 'unreadable';
		throw error;
	}
};
