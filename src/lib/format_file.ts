import { posix_extname } from '@fuzdev/fuz_util/path.ts';

import { format_css, format_svelte, format_typescript, type TsvFormatResult } from './tsv.ts';

/**
 * A language `format_file` formats: `typescript`, which includes JS, `svelte`, and `css` with the
 * tsv host module (`tsv.ts`), and `json` with `JSON.parse` and `JSON.stringify`.
 */
export type FormatLang = 'typescript' | 'svelte' | 'css' | 'json';

export interface FormatFileOptions {
	/** The file path, whose extension gives the language. A `.json` path gives none. */
	filepath?: string;
	/** The language to format as, whatever `filepath` is. */
	lang?: FormatLang;
}

/**
 * Formats a string of source code in-process. The source comes back unchanged when `options`
 * give no language.
 *
 * JSON is reserialized with tabs, so a number loses the digits a JS number can't hold and only
 * the last of a repeated key is kept. JSON that doesn't parse, like a `tsconfig.json` with
 * comments, comes back unchanged.
 * @throws Error - when the formatter rejects the source, as for a syntax error
 */
export const format_file = (content: string, options: FormatFileOptions = {}): string => {
	const lang = options.lang ?? (options.filepath ? infer_lang(options.filepath) : null);
	switch (lang) {
		case 'typescript':
			return unwrap_format_result(format_typescript(content));
		case 'svelte':
			return unwrap_format_result(format_svelte(content));
		case 'css':
			return unwrap_format_result(format_css(content));
		case 'json':
			return format_json(content);
		default:
			return content;
	}
};

/**
 * Unwraps a tsv format result, throwing its error with the excerpt and caret
 * under the one-line message, as the `tsv` CLI prints it.
 */
const unwrap_format_result = (result: TsvFormatResult): string => {
	if (result.ok) return result.code;
	const { error } = result;
	throw new Error(`${error.message}\n${error.frame}`, { cause: error });
};

/**
 * Formats JSON with tabs, returning what doesn't parse unchanged,
 * as unparseable JSON is usually JSONC, not a mistake.
 */
const format_json = (content: string): string => {
	let parsed;
	try {
		parsed = JSON.parse(content);
	} catch (_err) {
		return content;
	}
	return JSON.stringify(parsed, null, '\t') + '\n';
};

/**
 * The language of a file path's extension, or `null` for one Gro doesn't format by path:
 * `json` is left out so gen leaves its json output as written.
 */
const infer_lang = (path: string): FormatLang | null => {
	switch (posix_extname(path).substring(1)) {
		case 'ts':
		case 'mts':
		case 'cts':
		case 'js':
		case 'mjs':
		case 'cjs': {
			return 'typescript';
		}
		case 'svelte': {
			return 'svelte';
		}
		case 'css': {
			return 'css';
		}
		default: {
			return null;
		}
	}
};
