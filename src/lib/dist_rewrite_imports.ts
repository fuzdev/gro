/**
 * Rewrites relative `.ts` import specifiers to `.js` in the `dist` that `svelte-package` writes.
 *
 * Source has the real extension in its specifiers (`./foo.ts`, `./bar.svelte.ts`). The rewrite covers
 * the `.js`, `.svelte`, and `.d.ts` files, so a consumer resolves the package's modules and types
 * without `allowImportingTsExtensions`. It changes nothing on a second run.
 *
 * Only `./` and `../` specifiers change. A bare `@fuzdev/*.ts` specifier resolves in both source and
 * dist through its package's `exports`. A subpath import (`#lib`, `#routes`) stays as written, so
 * published code can't rely on this pass for one. `tsc`'s `rewriteRelativeImportExtensions` isn't
 * used because under it a subpath import like `#lib/a.ts` is an error.
 *
 * `.js` and `.svelte` files are rewritten at the specifier spans tsv's import parse reports, so
 * a specifier-shaped string inside a template literal or comment, as in a package's code-generation
 * templates, stays as written. tsv doesn't report the spans of a type-position `import('./y.ts')`,
 * so a `.d.ts` file is rewritten by a pattern over its text, which also reaches its comments and its
 * string-literal types. A string-literal type can then disagree with its value in the `.js` file.
 *
 * @module
 */

import { map_concurrent } from '@fuzdev/fuz_util/async.ts';
import type { Logger } from '@fuzdev/fuz_util/log.ts';

import { SVELTE_SCRIPT_MATCHER, SVELTEKIT_DIST_DIRNAME } from './constants.ts';
import { fs_search } from './fs_search.ts';
import type { FsPaths } from './fs_paths.ts';
import { posix_join, posix_resolve } from '@fuzdev/fuz_util/path.ts';
import { parse_imports_svelte, parse_imports_typescript } from './tsv.ts';

/**
 * Matches a relative import/export specifier ending in `.ts`, capturing the introducer,
 * the opening quote, and the path body before the `.ts`.
 *
 * Anchored on a module-specifier introducer (`from`, `import`, `require`) so it
 * doesn't touch incidental relative-looking string literals, on a `./`/`../`
 * prefix so bare specifiers like `@fuzdev/fuz_util/foo.ts` are left untouched, and
 * on a `(?<!\.)` lookbehind so member calls like `arr.from('./x.ts')` are skipped.
 * It sees text, not syntax, so it also matches inside strings and comments.
 */
const RELATIVE_TS_IMPORT_MATCHER =
	/(?<!\.)((?:\bfrom|\bimport|\brequire)\b\s*\(?\s*)(['"])(\.\.?\/[^'"\n]*?)\.ts\2/g;

/**
 * Matches a dynamic import of a relative specifier ending in `.ts`, capturing the opening quote
 * and the specifier. Like `RELATIVE_TS_IMPORT_MATCHER` it sees text, not syntax.
 */
const RELATIVE_TS_DYNAMIC_IMPORT_MATCHER =
	/(?<!\.)\bimport\s*\(\s*(['"`])(\.\.?\/[^'"`\n]*?\.ts)\1/g;

/** Matches what in a `.svelte` file isn't markup: its scripts, styles, and HTML comments. */
const SVELTE_NON_MARKUP_MATCHER = /<!--[\s\S]*?-->|<(script|style)(?:\s+[^>]*)?>[\s\S]*?<\/\1>/g;

/** Matches the text of a relative specifier ending in `.ts`, quotes excluded. */
const RELATIVE_TS_SPECIFIER_MATCHER = /^\.\.?\/[^'"\n]*\.ts$/;

/**
 * Rewrites relative `.ts` import specifiers to `.js` by pattern across a chunk of TypeScript
 * source, specifier-shaped text inside its strings and comments included.
 * For a dist file, use `rewrite_dist_file_imports`.
 */
export const rewrite_relative_ts_imports = (content: string): string =>
	content.replace(
		RELATIVE_TS_IMPORT_MATCHER,
		(_match, intro: string, quote: string, body: string) => `${intro}${quote}${body}.js${quote}`
	);

/**
 * Rewrites relative `.ts` import specifiers to `.js` by pattern inside each
 * `<script>` block of a `.svelte` file, leaving template markup untouched.
 */
const rewrite_svelte_ts_imports = (content: string): string =>
	content.replace(SVELTE_SCRIPT_MATCHER, (full: string, inner: string) => {
		const rewritten = rewrite_relative_ts_imports(inner);
		if (rewritten === inner) return full;
		// replace via a function so `$`-sequences in the script (`$$props`, `$:`,
		// `$&`, ...) aren't interpreted as `String.prototype.replace` substitution patterns
		return full.replace(inner, () => rewritten);
	});

/** The specifiers of the dynamic `.ts` imports in a component's markup, which tsv doesn't report. */
const find_markup_ts_imports = (content: string): Array<string> => {
	const markup = content.replace(SVELTE_NON_MARKUP_MATCHER, '');
	const specifiers = new Set<string>();
	for (const match of markup.matchAll(RELATIVE_TS_DYNAMIC_IMPORT_MATCHER)) {
		specifiers.add(match[2]!);
	}
	return [...specifiers];
};

/**
 * Rewrites the relative `.ts` import specifiers of one file of `dist` to `.js`. A `.js`
 * or `.svelte` file changes only at its import requests, a `.d.ts` file by pattern.
 * A `.js` or `.svelte` file that doesn't parse is rewritten by pattern too, with a warning.
 *
 * A dynamic import in a component's markup, like `{#await import('./x.ts')}`, isn't rewritten, only
 * warned of, by pattern. Import it in the `<script>` instead.
 * @param path - the file's path, whose extension picks the rewrite and which names it in the warning
 */
export const rewrite_dist_file_imports = (path: string, content: string, log?: Logger): string => {
	// TODO: if tsv reports type-position `import()` spans, `.d.ts` can use them too, and `.svelte`
	// scripts can rewrite theirs
	if (path.endsWith('.d.ts')) return rewrite_relative_ts_imports(content);

	const is_svelte = path.endsWith('.svelte');
	if (is_svelte && log) {
		// TODO rewrite these when tsv reports the imports in markup
		const markup_specifiers = find_markup_ts_imports(content);
		if (markup_specifiers.length) {
			log.warn(
				`the markup of ${path} has .ts imports that aren't rewritten and won't resolve in the built package: ${markup_specifiers.join(', ')}. Import them in its <script> instead, or ignore this if they are only text`
			);
		}
	}
	const parsed = is_svelte ? parse_imports_svelte(content) : parse_imports_typescript(content);
	if (!parsed.ok) {
		log?.warn(
			`rewriting .ts imports in ${path} by pattern, which also reaches its strings and comments, because it doesn't parse: ${parsed.error.message}`
		);
		return is_svelte ? rewrite_svelte_ts_imports(content) : rewrite_relative_ts_imports(content);
	}

	// tsv's Svelte offsets are after its documented removal of a leading BOM, which `read_text` keeps
	const offset = is_svelte && content.charCodeAt(0) === 0xfeff ? 1 : 0;
	let next = '';
	let cursor = 0;
	// the records are in source order
	for (const { specifier } of parsed.records) {
		if (!specifier) continue;
		const start = specifier.start + offset;
		const end = specifier.end + offset;
		if (!RELATIVE_TS_SPECIFIER_MATCHER.test(content.slice(start, end))) continue;
		next += content.slice(cursor, end - 2) + 'js';
		cursor = end;
	}
	return next + content.slice(cursor);
};

export interface RewriteDistImportsResult {
	/** How many `.js`, `.d.ts`, and `.svelte` files were read. */
	scanned: number;
	/** How many of them changed. */
	rewritten: number;
}

/** Bounds open file descriptors while rewriting the dist tree. */
const DIST_REWRITE_CONCURRENCY = 16;

/**
 * Rewrites every `.js`, `.d.ts`, and `.svelte` file beneath `dist_dir` in place, as
 * `rewrite_dist_file_imports` does. A symlink inside it is skipped, one that is the directory itself
 * is followed, and a missing directory holds no files.
 * @param dist_dir - the packaged output directory, absolute or relative to the `fs_paths` project,
 * defaults to `dist`
 */
export const rewrite_dist_imports = async (
	fs_paths: FsPaths,
	dist_dir: string = SVELTEKIT_DIST_DIRNAME,
	log?: Logger
): Promise<RewriteDistImportsResult> => {
	// opened once, the found files read and written beneath it
	const dist = await fs_paths.open_dir_path(dist_dir);
	if (dist === null) return { scanned: 0, rewritten: 0 };
	// regular files only, a symlink never followed into what it points at
	const found = (
		await fs_search(dist, {
			id_dir: posix_resolve(fs_paths.project.path, dist_dir),
			file_filter: (id) => id.endsWith('.js') || id.endsWith('.d.ts') || id.endsWith('.svelte')
		})
	).filter((f) => f.kind === 'file');

	const changed = await map_concurrent(found, DIST_REWRITE_CONCURRENCY, async ({ path }) => {
		const content = await dist.read_text(path);
		// named by its path as the caller gave `dist_dir`, as the warning shows it
		const next = rewrite_dist_file_imports(posix_join(dist_dir, path), content, log);
		if (next === content) return false;
		await dist.write(path, next);
		// log?.debug(`rewrote relative .ts import specifiers to .js in ${path}`);
		return true;
	});
	const rewritten = changed.filter(Boolean).length;

	if (found.length) {
		log?.debug(
			`rewrote relative .ts\u2192.js import specifiers in ${rewritten}/${found.length} dist files`
		);
	}

	return { scanned: found.length, rewritten };
};
