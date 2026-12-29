import { statSync, type Stats } from 'node:fs';
import { dirname, extname, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import type { PathId } from '@fuzdev/fuz_util/path.ts';
import { to_error_message } from '@fuzdev/fuz_util/error.ts';

import { replace_extension } from './paths.ts';

export interface ResolvedSpecifier {
	/** The absolute path the specifier names, its symlinks not followed. */
	path_id: PathId;
	/** Whether the specifier ends in `?raw`, importing the file's text. */
	raw: boolean;
}

/** The query that imports a file's text as its default export, the only query Gro recognizes. */
export const RAW_QUERY = '?raw';

const strip_raw_query = (specifier: string): string =>
	specifier.endsWith(RAW_QUERY) ? specifier.slice(0, -RAW_QUERY.length) : specifier;

const DIRECTORY_LIKE_MATCHER = /(^|\/)\.{0,2}$/;

const PATH_SPECIFIER_MATCHER = /^(\.\.?(\/|$)|\/)/;

/** Node reads a specifier as a URL, where a leading `//` names a host, so it's no path. */
const names_url_host = (specifier: string): boolean => specifier.startsWith('//');

const URL_HOST_REFUSAL: Refusal = {
	reason: "a leading '//' names a URL host, not a path; write a single '/'",
	code: 'ERR_MODULE_NOT_FOUND'
};

/**
 * Whether an import `specifier` is a path, relative or absolute,
 * as Node reads one: `./`, `../`, or `/` starting it, or exactly `.` or `..`.
 * Anything else, like `'.hidden.ts'`, isn't a path.
 */
export const is_path_specifier = (specifier: string): boolean =>
	PATH_SPECIFIER_MATCHER.test(specifier);

/**
 * The absolute path a relative or absolute `specifier` names, whether or not it exists.
 * It ends in a slash when the specifier's last segment is empty, `.`, or `..`.
 * @param specifier - a relative or absolute path, optionally ending in `?raw`, which is dropped
 * @param importer - the path of the importing module, or of a directory, ending in `/`, to resolve from
 */
export const to_specifier_path_id = (specifier: string, importer: PathId): PathId => {
	const final_specifier = strip_raw_query(specifier);
	const path_id = resolve(importer.endsWith('/') ? importer : dirname(importer), final_specifier);
	// a last segment of '', '.', or '..' names a directory, so keep the slash
	// and a file is never reached through one, as in Node
	return DIRECTORY_LIKE_MATCHER.test(final_specifier) && path_id !== '/' ? path_id + '/' : path_id;
};

/**
 * Resolves a relative or absolute import `specifier` to exactly the file it names,
 * the rule gro's runtime resolver follows: extensions are mandatory,
 * nothing is probed, and `.js` never maps to `.ts`.
 * The specifier is read as a filesystem path, never URL-decoded; `?raw` is the only query recognized.
 * One starting with `//` is refused as a missing file, since Node reads a URL host there.
 * @param importer - the path of the importing module, or of a directory, ending in `/`, to resolve from
 * @throws `Error` - when the specifier doesn't name an existing regular file, the message naming the
 * fix when there is one, with the path's `url` and a `code`: `'ERR_UNSUPPORTED_DIR_IMPORT'` for an
 * existing directory, else `'ERR_MODULE_NOT_FOUND'`
 * @throws `Error` - on any other filesystem error, like `EACCES`, which is its `cause`
 */
export const resolve_specifier = (specifier: string, importer: PathId): ResolvedSpecifier => {
	const final_specifier = strip_raw_query(specifier);
	const raw = final_specifier !== specifier;
	const path_id = to_specifier_path_id(specifier, importer);

	let refusal: Refusal | null;
	try {
		refusal = to_refusal(path_id, specifier);
	} catch (error) {
		throw new Error(`cannot resolve '${specifier}' from ${importer}: ${to_error_message(error)}`, {
			cause: error
		});
	}
	if (refusal !== null) {
		// `import.meta.resolve` reads `code` and `url` to return the URL
		// for a path that doesn't load, as it does without the loader
		throw Object.assign(
			new Error(`cannot resolve '${specifier}' from ${importer}: ${refusal.reason}`),
			{ code: refusal.code, url: pathToFileURL(path_id).href + (raw ? RAW_QUERY : '') }
		);
	}

	return { path_id, raw };
};

/** Why a path doesn't load, and its error's `code`. */
interface Refusal {
	reason: string;
	code: 'ERR_MODULE_NOT_FOUND' | 'ERR_UNSUPPORTED_DIR_IMPORT';
}

/**
 * Why `path_id` doesn't load, or `null` when it names a regular file.
 * The sibling checks run only after the exact path fails,
 * to name the fix - resolution itself never probes.
 */
const to_refusal = (path_id: string, specifier: string): Refusal | null => {
	if (names_url_host(specifier)) return URL_HOST_REFUSAL;
	const stats = stat_or_null(path_id);
	if (stats?.isFile()) return null;
	const code = stats?.isDirectory() ? 'ERR_UNSUPPORTED_DIR_IMPORT' : 'ERR_MODULE_NOT_FOUND';
	const reason = stats
		? 'it is not a regular file (a directory or a special file); name a module file'
		: 'no such file';
	const sibling = to_sibling_hint(path_id, specifier);
	if (sibling !== null) return { reason: `${reason}, but ${sibling.hint}`, code };
	if (!stats && !extname(path_id)) {
		return {
			reason: `${reason}; the path has no extension and nothing is probed, so write the real one`,
			code
		};
	}
	return { reason, code };
};

/**
 * The file an unresolved path likely meant.
 * @internal
 */
export interface SiblingHint {
	sibling_id: PathId;
	/** The specifier as written with the sibling's extension, keeping any `?raw`. */
	sibling_specifier: string;
	/** The fix, like `'./x.ts' exists; write the real extension (.js never maps to .ts)`. */
	hint: string;
}

/**
 * Finds the file an unresolved `path_id` likely meant: `.ts` in place of `.js`, `.js` in place of
 * `.ts`, or for a path with no extension, `.ts` or else `.js` appended.
 * `null` when no such file exists.
 * @param specifier - the specifier as written that names `path_id`
 * @internal
 */
export const to_sibling_hint = (path_id: PathId, specifier: string): SiblingHint | null => {
	const bare_specifier = strip_raw_query(specifier);
	const query = specifier.slice(bare_specifier.length);
	const ext = extname(path_id);
	const swapped_ext = ext === '.js' ? '.ts' : ext === '.ts' ? '.js' : null;
	if (swapped_ext !== null) {
		const sibling_id = replace_extension(path_id, swapped_ext);
		if (!stat_or_null(sibling_id)?.isFile()) return null;
		const sibling_specifier = replace_extension(bare_specifier, swapped_ext) + query;
		return {
			sibling_id,
			sibling_specifier,
			hint: `'${sibling_specifier}' exists; write the real extension (${ext} never maps to ${swapped_ext})`
		};
	}
	if (ext) return null; // only a path with no extension is a sibling's stem
	for (const appended of ['.ts', '.js']) {
		const sibling_id = path_id + appended;
		if (stat_or_null(sibling_id)?.isFile()) {
			const sibling_specifier = bare_specifier + appended + query;
			return {
				sibling_id,
				sibling_specifier,
				hint: `'${sibling_specifier}' exists; write the real extension (nothing is probed)`
			};
		}
	}
	return null;
};

const stat_or_null = (path: string): Stats | null => {
	try {
		return statSync(path);
	} catch (error) {
		const code = (error as NodeJS.ErrnoException).code;
		if (code === 'ENOENT' || code === 'ENOTDIR') return null;
		throw error;
	}
};
