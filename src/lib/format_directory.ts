import { map_concurrent } from '@fuzdev/fuz_util/async.ts';
import type { Logger } from '@fuzdev/fuz_util/log.ts';
import {
	posix_join,
	posix_relative,
	posix_resolve,
	type PathFilter
} from '@fuzdev/fuz_util/path.ts';

import { GRO_CONFIG_FILENAME, SOURCE_DIRNAME, VITE_CONFIG_FILENAMES } from './constants.ts';
import { format_file } from './format_file.ts';
import { print_path, to_search_filters_relative } from './paths.ts';
import type { FsDir } from './fs.ts';
import { is_fs_error, type FsError } from './fs_error.ts';
import { fs_search } from './fs_search.ts';
import { create_ignore_stack } from './tsv.ts';
import type { FsPaths } from './fs_paths.ts';
import { format_error_causes, format_error_detail } from './error_detail.ts';
import { glob_to_matcher } from './internal/glob.ts';
import { TaskError } from './task_error.ts';
import { escape_controls } from './escape_controls.ts';

/**
 * The file extensions `format_directory` formats. `json` is left out, since `format_file`
 * reserializes the whole value, which diverges from other tools (e.g. array wrapping).
 */
const FORMATTABLE_EXTENSIONS = ['ts', 'mts', 'cts', 'js', 'mjs', 'cjs', 'svelte', 'css'];

const FORMATTABLE_MATCHER = new RegExp(`\\.(${FORMATTABLE_EXTENSIONS.join('|')})$`);

/**
 * Root-level files formatted alongside the root's `src/`.
 * Those a project doesn't have are skipped.
 */
const ROOT_FILES_DEFAULT = [GRO_CONFIG_FILENAME, ...VITE_CONFIG_FILENAMES];

/**
 * The root ignore file for the format sweep (gitignore-style patterns).
 */
const FORMATIGNORE_FILENAME = '.formatignore';

/**
 * Read where the root has no `.formatignore`, with tsv's shadowing rule, so a repo carrying the
 * legacy file (or keeping it for editor Prettier) has its patterns respected.
 */
const PRETTIERIGNORE_FILENAME = '.prettierignore';

const FORMAT_CONCURRENCY = 16;

/**
 * A file to format, its id and the handle it's read and written through.
 */
interface FormatFile {
	id: string;
	dir: FsDir;
	/** Beneath `dir`. */
	path: string;
}

export interface FormatDirectoryResult {
	/** Whether nothing `errored`, and in `check` mode, nothing needs formatting. */
	ok: boolean;
	/**
	 * The absolute paths of the files whose formatting changed, or in `check` mode, that need
	 * formatting, sorted.
	 */
	formatted: Array<string>;
	/**
	 * The files the formatter rejected (e.g. a syntax error), or that couldn't be read as UTF-8,
	 * left untouched. `id` is the absolute path.
	 */
	errored: Array<{ id: string; error: unknown }>;
}

export interface FormatDirectoryOptions {
	log: Logger;
	/**
	 * The directory swept when `patterns` is empty, relative to the project or absolute.
	 */
	dir: string;
	/**
	 * When `true`, reports unformatted files instead of writing them.
	 * @default false
	 */
	check?: boolean;
	/**
	 * Filters like `config.search_filters`, skipping what they reject, tested relative to `root`,
	 * or for a searched directory outside it, relative to that directory. They prune what a glob
	 * of `patterns` finds too, but never a file a pattern names.
	 */
	filter?: PathFilter | Array<PathFilter>;
	/**
	 * Files or globs to format instead of sweeping `dir`, relative to the project or absolute.
	 * A pattern naming an existing file is that file, its symlinks followed,
	 * even when its name holds glob syntax (`src/routes/[slug]/+page.ts`).
	 *
	 * Any other is a glob in the syntax of `internal/glob.ts`, matched case-sensitively. The search
	 * starts at the directory before its first segment with glob syntax, whose symlinks are
	 * followed, and skips symlinks beneath it. A glob whose `..` climbs above that directory
	 * is refused.
	 *
	 * A pattern that finds no file to format fails the run, so a mistyped one can't pass a check
	 * having checked nothing. A file the ignore file skips still counts as found.
	 */
	patterns?: Array<string>;
	/**
	 * The project root `filter` tests paths relative to, and where the ignore files are read,
	 * absolute or relative to the project of `fs_paths`, which it defaults to.
	 */
	root?: string;
}

/**
 * Formats files on the filesystem in-process via `format_file`: those `patterns` name, or without
 * any, `dir` recursively, plus the root's config files when `dir` is the root's `src/`.
 * A sweep skips symlinks, root files included, and a `dir` that doesn't exist holds no files.
 * Files matched by the root's ignore file (`read_format_ignore`) are skipped either way.
 *
 * A file that begins with a byte-order mark is written back without it, or reported in `check`
 * mode, as the formatters drop one (`TsvFormatResult`).
 *
 * A file the formatter rejects, or that isn't UTF-8 or can't be read, doesn't stop the others:
 * it's logged, returned in `errored`, and makes `ok` false.
 *
 * @throws `TaskError` - before any file is formatted, for patterns that find no file to format,
 * a glob it refuses, and a path it can't read while finding the files
 * @throws `FsError` - when a formatted file can't be written, leaving the files already written
 */
export const format_directory = async (
	fs_paths: FsPaths,
	{
		log,
		dir,
		check = false,
		filter,
		patterns,
		root: root_option = fs_paths.project.path
	}: FormatDirectoryOptions
): Promise<FormatDirectoryResult> => {
	const root = posix_resolve(fs_paths.project.path, root_option);
	const [collected, is_ignored] = await Promise.all([
		patterns?.length
			? collect_glob_files(fs_paths, patterns, filter, root)
			: collect_source_files(fs_paths, dir, filter, root),
		read_format_ignore(fs_paths, root)
	]).catch((error: unknown) => {
		throw to_unreadable_refusal(error, root);
	});
	const files = collected.filter((file) => !is_ignored(file.id));

	const formatted: Array<string> = [];
	const errored: Array<{ id: string; error: unknown }> = [];
	await map_concurrent(files, FORMAT_CONCURRENCY, async ({ id, dir, path }) => {
		let content: string | null;
		try {
			const contents = await dir.read_if_exists(path);
			content = contents === null ? null : decode_utf8(contents);
		} catch (error) {
			errored.push({ id, error });
			return;
		}
		if (content === null) return; // removed since it was found
		let next: string;
		try {
			next = format_file(content, { filepath: id });
		} catch (error) {
			errored.push({ id, error });
			return;
		}
		if (next === content) return;
		formatted.push(id);
		if (!check) await dir.write(path, next);
	});

	// `map_concurrent` completes in nondeterministic order; sort for stable output.
	formatted.sort();
	errored.sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0));

	if (check && formatted.length) {
		log.error(`${formatted.length} file(s) need formatting:`);
		for (const id of formatted) log.error(`  ${escape_controls(id)}`);
	}
	if (errored.length) {
		log.error(`${errored.length} file(s) could not be formatted:`);
		for (const { id, error } of errored) {
			// an fs failure prints its cause, the OS's detail; a format error's message is its whole report
			log.error(
				`  ${escape_controls(id)}: ${is_fs_error(error) ? format_error_detail(error) : error instanceof Error ? error.message : String(error)}`
			);
		}
	}

	return { ok: errored.length === 0 && (!check || formatted.length === 0), formatted, errored };
};

/**
 * Decodes a file to format, keeping a leading byte-order mark, which formatting then drops.
 * Malformed UTF-8 is refused, since writing back its replacement characters would lose the bytes.
 */
const decode_utf8 = (contents: Uint8Array): string => {
	try {
		return new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(contents);
	} catch (error) {
		throw Error('not valid UTF-8', { cause: error });
	}
};

/**
 * A refusal naming the path a filesystem failure names, for a directory listed, a path opened,
 * or an ignore file read while finding the files to format, so a run that would format less
 * than it was asked fails with the path and the OS's detail, never in silence or with a stack;
 * any other error is returned as it is.
 * @param root - the absolute project root the path prints relative to
 */
const to_unreadable_refusal = (error: unknown, root: string): unknown => {
	if (!is_fs_error(error)) return error;
	const causes = format_error_causes(error);
	return new TaskError(
		`cannot read ${print_path(error.path, root)} to find the files to format: ` +
			error.kind +
			(causes === null ? '' : ` (${causes})`),
		{ cause: error }
	);
};

/**
 * Whether the format sweep skips a file, given its absolute id.
 */
export type FormatIgnore = (id: string) => boolean;

/**
 * Reads the root's ignore file into a matcher of gitignore-style patterns: `.formatignore`, or
 * where the root has none, `.prettierignore`, which is tsv's shadowing rule. No other directory's
 * ignore files are read. With neither file nothing is skipped, and a file outside the root
 * never is.
 * @param root - the project root, absolute or relative to the project of `fs_paths`
 * @throws `FsError` - when reading an ignore file fails other than by its absence
 */
export const read_format_ignore = async (
	fs_paths: FsPaths,
	root: string
): Promise<FormatIgnore> => {
	const root_dir = posix_resolve(fs_paths.project.path, root);
	const read = async (name: string): Promise<string | null> => {
		const opened = await fs_paths.open_path(posix_join(root_dir, name));
		return opened.dir.read_text_if_exists(opened.path);
	};
	const stack = create_ignore_stack();
	const formatignore = await read(FORMATIGNORE_FILENAME);
	if (formatignore !== null) {
		stack.push_formatignore('', formatignore);
	} else {
		const prettierignore = await read(PRETTIERIGNORE_FILENAME);
		if (prettierignore === null) return () => false;
		stack.push_prettierignore('', prettierignore);
	}
	return (id) => {
		const path = posix_relative(root_dir, id);
		if (!path || path === '..' || path.startsWith('../')) return false;
		return stack.is_ignored(path, false);
	};
};

const GLOB_MAGIC_MATCHER = /[*?[\]{}()!]/;

/**
 * Splits a glob pattern into the directory it searches, its leading segments before the
 * first with glob syntax, and the segments after it.
 */
const to_glob_parts = (
	pattern: string,
	project: string
): { base_dir: string; rest: Array<string> } => {
	const segments = pattern.split('/');
	const files = segments.pop()!; // the last segment names files, magic or not
	const magic_index = segments.findIndex((segment) => GLOB_MAGIC_MATCHER.test(segment));
	const base_segments = magic_index === -1 ? segments : segments.slice(0, magic_index);
	const base = base_segments.join('/');
	const rest = (magic_index === -1 ? [] : segments.slice(magic_index)).concat(files);
	return {
		base_dir: posix_resolve(project, base || (pattern.startsWith('/') ? '/' : '.')),
		rest: rest.filter((segment) => segment !== '' && segment !== '.')
	};
};

/**
 * Finds the files the patterns name. A pattern naming an existing file is that file,
 * its symlinks followed, whatever glob syntax its name holds, like `[slug]`, and it skips
 * the `filter`; any other pattern with glob syntax is a glob, searched from its literal
 * base directory, descending no deeper than it can match unless it has a `**`, where only
 * regular files match, never a symlink.
 */
const collect_glob_files = async (
	fs_paths: FsPaths,
	patterns: Array<string>,
	filter: PathFilter | Array<PathFilter> | undefined,
	root: string
): Promise<Array<FormatFile>> => {
	const files: Map<string, FormatFile> = new Map();
	// a pattern someone named that finds nothing fails the run, so a typo can't pass a check
	const unmatched: Array<string> = [];
	// a directory names no file, so it's read as a glob, and one finding nothing gets a hint
	const directories: Set<string> = new Set();
	for (const pattern of patterns) {
		// a pattern with glob syntax that can't be opened as a file, beneath a directory this
		// user can't search: the glob's search lists that directory, whose failure names it,
		// and a search that never reaches it, as past a symlink it skips, throws the open's failure,
		// naming the pattern as the path
		let denied: FsError | null = null;
		let literal: FormatFile | 'directory' | null;
		try {
			literal = await open_file(fs_paths, pattern);
		} catch (error) {
			if (!is_fs_error(error, 'permission_denied') || !GLOB_MAGIC_MATCHER.test(pattern)) {
				throw error;
			}
			denied = error;
			literal = null;
		}
		if (literal === 'directory') {
			directories.add(pattern);
		} else if (literal !== null) {
			if (!FORMATTABLE_MATCHER.test(literal.id)) unmatched.push(pattern);
			else if (!files.has(literal.id)) files.set(literal.id, literal);
			continue;
		}
		if (!GLOB_MAGIC_MATCHER.test(pattern)) {
			unmatched.push(pattern); // names no file
			continue;
		}
		const found = await search_glob(fs_paths, pattern, filter, root);
		if (denied !== null) throw denied;
		if (!found?.length) {
			unmatched.push(pattern);
			continue;
		}
		for (const f of found) if (!files.has(f.id)) files.set(f.id, f);
	}
	if (unmatched.length) {
		throw new TaskError(
			`no file to format matches ${unmatched.map((p) => '`' + escape_controls(p) + '`').join(', ')}: ` +
				'a pattern names a file with an extension gro formats ' +
				`(${FORMATTABLE_EXTENSIONS.map((e) => '`.' + e + '`').join(', ')}) ` +
				"or is a glob matching one in a directory `search_filters` doesn't skip" +
				(await to_directory_hint(
					fs_paths,
					unmatched.filter((p) => directories.has(p)),
					filter,
					root
				))
		);
	}
	return Array.from(files.values());
};

/**
 * Searches for the regular files a glob matches that gro formats, from its leading literal
 * directory, skipping what `filter` skips, as `collect_glob_files` reads a pattern with glob syntax.
 * @param first - stop at the first match: every entry after it is skipped, so a directory
 * already queued is listed but nothing beneath it entered; a symlink that matches stops it too,
 * so a search can stop having found no regular file, which a caller reads as none found
 * @returns the files found, or `null` when the leading literal directory is none
 * @throws `TaskError` - when the glob's `..` climbs above its leading literal directory
 * @throws `FsError` - when a listing fails
 */
const search_glob = async (
	fs_paths: FsPaths,
	pattern: string,
	filter: PathFilter | Array<PathFilter> | undefined,
	root: string,
	first = false
): Promise<Array<FormatFile> | null> => {
	const project = fs_paths.project.path;
	const { base_dir, rest } = to_glob_parts(pattern, project);
	const base = await fs_paths.open_dir_path(base_dir);
	if (base === null) return null;
	// only the segments after the base directory are glob syntax: the base, the project's path
	// and the pattern's leading literal directories, is opened through the filesystem,
	// so a brace or bracket in a directory's name is never read as a glob
	const beneath = posix_relative(base_dir, posix_resolve(project, pattern));
	// the pattern resolves lexically, `*/..` cancelling, so one can climb above its base,
	// where the search never looks, matching nothing in silence
	if (beneath === '..' || beneath.startsWith('../')) {
		const base_label = posix_relative(project, base_dir) || '.';
		throw new TaskError(
			`the glob \`${escape_controls(pattern)}\` climbs with \`..\` above \`${base_label}\`, ` +
				'the directory before its first wildcard, which it searches from, ' +
				'so it could match nothing there: name the directory it reaches instead'
		);
	}
	const matches = glob_to_matcher(beneath, { written: pattern });
	const unbounded = rest.some((segment) => segment.includes('**'));
	const base_prefix = base_dir === '/' ? '/' : base_dir + '/';
	// a directory at the depth of the pattern's last segment can hold no match
	const depth_filter: PathFilter = (id, is_directory) =>
		unbounded || !is_directory || id.slice(base_prefix.length).split('/').length < rest.length;
	let stopped = false;
	try {
		const found = await fs_search(base, {
			id_dir: base_dir,
			filter: [
				() => !stopped,
				depth_filter,
				...to_search_filters_relative(filter, posix_resolve(project, root), base_dir)
			],
			file_filter: (id) => {
				const matched = FORMATTABLE_MATCHER.test(id) && matches(id.slice(base_prefix.length));
				if (matched && first) stopped = true;
				return matched;
			}
		});
		const files: Array<FormatFile> = [];
		for (const f of found) {
			if (f.kind !== 'file') continue;
			files.push({ id: f.id, dir: base, path: f.path });
		}
		return files;
	} finally {
		// a failed listing leaves its siblings running, and this skips what they would enter
		stopped = true;
	}
};

/**
 * The hint for directories named as patterns, `''` for none. It ends with an example, the first
 * directory's quoted glob that means the same in bash and fish and finds a file to format.
 * A directory gets no example when its path is empty, which would make the glob `/**`, holds glob
 * syntax, a `'`, a `\`, or a character `escape_controls` escapes, begins with `-`, or resolves to
 * the filesystem's root, which is then never searched.
 * The glob is quoted since a shell expands `**` to the entries beneath, directories among them.
 */
const to_directory_hint = async (
	fs_paths: FsPaths,
	directories: Array<string>,
	filter: PathFilter | Array<PathFilter> | undefined,
	root: string
): Promise<string> => {
	if (!directories.length) return '';
	const hint = '; to format a directory, pass a quoted glob of its files';
	for (const d of directories) {
		const trimmed = d.replace(/\/+$/, '');
		if (
			!trimmed ||
			posix_resolve(fs_paths.project.path, trimmed) === '/' ||
			GLOB_MAGIC_MATCHER.test(d) ||
			/['\\]|^-/.test(d) ||
			escape_controls(d) !== d
		) {
			continue;
		}
		const glob = trimmed + '/**';
		let found: Array<FormatFile> | null;
		try {
			found = await search_glob(fs_paths, glob, filter, root, true);
		} catch {
			continue; // the hint is advice: a failed search gives no example, never another error
		}
		if (found?.length) return hint + ", like `'" + glob + "'`";
	}
	return hint;
};

/**
 * Opens the file a path names, its symlinks followed, `'directory'` when a directory is there,
 * or `null` when nothing or something else is there.
 */
const open_file = async (
	fs_paths: FsPaths,
	path: string
): Promise<FormatFile | 'directory' | null> => {
	const id = posix_resolve(fs_paths.project.path, path);
	try {
		const opened = await fs_paths.open_path(id);
		const info = await opened.dir.stat(opened.path);
		if (info?.kind === 'directory') return 'directory';
		return info?.kind === 'file' ? { id, ...opened } : null;
	} catch (error) {
		// a path through a file names no file
		if (is_fs_error(error, 'not_a_directory')) return null;
		throw error;
	}
};

/**
 * Finds the files of a sweep: the regular files beneath `dir`, none when it doesn't exist,
 * and the root files when `dir` is the root's `src/`.
 */
const collect_source_files = async (
	fs_paths: FsPaths,
	dir: string,
	filter: PathFilter | Array<PathFilter> | undefined,
	root: string
): Promise<Array<FormatFile>> => {
	const files: Array<FormatFile> = [];
	const project = fs_paths.project.path;
	const dir_id = posix_resolve(project, dir);
	// opened once, the found files read and written beneath it
	const opened = await fs_paths.open_dir_path(dir_id);
	if (opened !== null) {
		const found = await fs_search(opened, {
			id_dir: dir_id,
			filter: to_search_filters_relative(filter, root, dir_id),
			file_filter: (path) => FORMATTABLE_MATCHER.test(path)
		});
		for (const f of found) {
			if (f.kind !== 'file') continue; // a symlink, which the sweep never follows
			files.push({ id: f.id, dir: opened, path: f.path });
		}
	}
	if (dir_id === posix_join(root, SOURCE_DIRNAME)) {
		// entries of the root, never followed, so a symlinked root file is skipped like a sweep's
		const root_dir = await fs_paths.open_dir_path(root);
		if (root_dir !== null) {
			const root_files = await Promise.all(
				ROOT_FILES_DEFAULT.map(async (name): Promise<FormatFile | null> => {
					const info = await root_dir.stat(name, { follow: false });
					return info?.kind === 'file'
						? { id: posix_join(root, name), dir: root_dir, path: name }
						: null;
				})
			);
			for (const f of root_files) if (f !== null) files.push(f);
		}
	}
	return files;
};
