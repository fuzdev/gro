import type { Logger } from '@fuzdev/fuz_util/log.ts';
import type { Result } from '@fuzdev/fuz_util/result.ts';
import type { Timings } from '@fuzdev/fuz_util/timings.ts';
import {
	posix_basename,
	posix_dirname,
	posix_join,
	posix_normalize,
	type PathId
} from '@fuzdev/fuz_util/path.ts';
import { each_concurrent, map_concurrent } from '@fuzdev/fuz_util/async.ts';
import { ensure_end } from '@fuzdev/fuz_util/string.ts';

import { print_path, to_root_path, to_search_filters_relative } from './paths.ts';
import type { GroConfig } from './gro_config.ts';
import type { ParsedSvelteConfig } from './svelte_config.ts';
import {
	load_modules,
	type ImportModule,
	type LoadModulesFailure,
	type ModuleMeta
} from './modules.ts';
import {
	InputPath,
	resolve_input_files,
	resolve_input_paths,
	type ResolvedInputFile,
	type ResolvedInputPath
} from './input_path.ts';
import { TaskError } from './task_error.ts';
import { escape_controls } from './escape_controls.ts';
import type { FsOpenedPath, FsPaths } from './fs_paths.ts';

export const GEN_FILE_PATTERN_TEXT = 'gen';
export const GEN_FILE_PATTERN = '.' + GEN_FILE_PATTERN_TEXT + '.';

/**
 * Whether a path names a genfile, by its file name alone, so a directory like `my.gen.x/`
 * doesn't make every file under it a genfile.
 */
export const is_gen_path = (path: string): boolean =>
	posix_basename(path).includes(GEN_FILE_PATTERN);

export interface GenResult {
	origin_id: PathId;
	files: Array<GenFile>;
}
export interface GenFile {
	id: PathId;
	content: string;
	origin_id: PathId;
	format: boolean;
}

/**
 * What a genfile reads besides its imports, so `gro dev` reruns it when one changes:
 * `'all'` for any file, or the files and patterns that add to its imports.
 *
 * `gro dev` sees changes only under `GroConfig.watch.dir` (default `src/`), so an input outside it
 * never triggers a rerun. Neither does deleting a file.
 */
export type GenInputs =
	| 'all'
	| {
			/** Exact paths, relative to the project root or absolute, possibly outside the root. */
			files?: Array<string>;
			/**
			 * Gitignore-syntax patterns anchored at the project root, like a root `.gitignore`,
			 * so `*.json` matches at any depth and `/package.json` only at the root.
			 * `!` excludes a file an earlier pattern matched, but as in git,
			 * not one under a directory an earlier pattern matched.
			 *
			 * They match only files inside the root. One starting with `./`, `../`,
			 * or the root's absolute path is refused.
			 */
			patterns?: Array<string>;
	  };

export type Gen = GenFunction | GenConfig;

export type GenFunction = (ctx: GenContext) => RawGenResult | Promise<RawGenResult>;

// TODO add a GenConfigRaw variant and change `normalize_gen_config` to `gen_cook_config`
export interface GenConfig {
	generate: GenFunction;
	/**
	 * What the genfile reads besides its imports. The genfile itself and the modules it imports
	 * rerun it without being listed.
	 */
	inputs?: GenInputs;
	// TODO think about what could be added
	// cache?: boolean;
}

export interface GenContext {
	config: GroConfig;
	/**
	 * Resolved on first access, so genfiles that don't touch it
	 * never pay to read the SvelteKit config.
	 */
	svelte_config: Promise<ParsedSvelteConfig>;
	log: Logger;
	timings: Timings;
	/** The genfile's absolute path. */
	origin_id: PathId;
	/** The `origin_id` relative to the project root. */
	origin_path: string;
}

/**
 * What every genfile in a run shares, from which `create_gen_context` makes each one's `GenContext`.
 */
export interface GenContextBase extends Pick<GenContext, 'config' | 'log' | 'timings'> {
	/** Called each time a genfile reads `svelte_config`, so it should memoize. */
	load_svelte_config: () => Promise<ParsedSvelteConfig>;
}

/**
 * Creates the `GenContext` for one genfile. Its `svelte_config` is a getter, so a genfile that
 * ignores it never loads it.
 * @param root - the absolute project root `origin_path` is relative to
 */
export const create_gen_context = (
	base: GenContextBase,
	origin_id: PathId,
	root: PathId
): GenContext => {
	const { config, log, timings, load_svelte_config } = base;
	return {
		config,
		get svelte_config() {
			return load_svelte_config();
		},
		log,
		timings,
		origin_id,
		origin_path: to_root_path(origin_id, root)
	};
};

// TODO consider other return data - metadata? effects? non-file build artifacts?
export type RawGenResult = string | RawGenFile | null | Array<RawGenResult>;
export interface RawGenFile {
	content: string;
	// TODO maybe support a transform pattern or callback fn? like '[stem].thing.[ext]'
	/**
	 * The output's path, relative to the genfile's directory or absolute.
	 * An output that resolves outside the project is refused.
	 * @default the genfile's name through `to_output_file_name`
	 */
	filename?: string;
	/** @default true */
	format?: boolean;
}

export interface GenResults {
	results: Array<GenfileModuleResult>;
	successes: Array<GenfileModuleResultSuccess>;
	failures: Array<GenfileModuleResultFailure>;
	input_count: number;
	output_count: number;
	elapsed: number;
}
export type GenfileModuleResult = GenfileModuleResultSuccess | GenfileModuleResultFailure;
export interface GenfileModuleResultSuccess {
	ok: true;
	id: PathId;
	files: Array<GenFile>;
	elapsed: number;
}
export interface GenfileModuleResultFailure {
	ok: false;
	id: PathId;
	reason: string;
	error: Error;
	elapsed: number;
}

/**
 * Normalizes what a genfile returned into its output files, nested arrays flattened and `null` none.
 * @throws `TaskError` - for a result that isn't a `RawGenResult`
 * @throws `Error` - for an output file name that is empty, repeated, a directory's, or the genfile's
 * own, and, with no `filename`, for a genfile's name that `to_output_file_name` refuses
 */
export const to_gen_result = (
	origin_id: PathId,
	raw_result: RawGenResult,
	root: PathId
): GenResult => {
	return {
		origin_id,
		files: to_gen_files(origin_id, raw_result, root)
	};
};

const to_gen_files = (
	origin_id: PathId,
	raw_result: RawGenResult,
	root: PathId
): Array<GenFile> => {
	if (raw_result === null) {
		return [];
	} else if (typeof raw_result === 'string') {
		return [to_gen_file(origin_id, { content: raw_result })];
	} else if (Array.isArray(raw_result)) {
		const files = raw_result.flatMap((f) => to_gen_files(origin_id, f, root));
		validate_gen_files(files, root);
		return files;
	}
	if (typeof raw_result !== 'object' || find_invalid_field(raw_result) !== null) {
		throw new TaskError(
			`Genfile ${print_path(origin_id, root)} returned ${describe_raw_gen_result(raw_result)},` +
				' expected a string, `{content: string, filename?: string, format?: boolean}`,' +
				' an array of them, or `null`' +
				' (a `gen` export that is a factory, like `gen_task_registry`, must be called)'
		);
	}
	return [to_gen_file(origin_id, raw_result)];
};

/** What a genfile returned, for the error when it isn't a `RawGenResult`. */
const describe_raw_gen_result = (raw_result: unknown): string => {
	if (raw_result === undefined) return 'undefined';
	if (typeof raw_result !== 'object' || raw_result === null) return 'a ' + typeof raw_result;
	const raw_file: UncheckedRawGenFile = raw_result;
	const keys = Object.keys(raw_file);
	const field = find_invalid_field(raw_file) ?? 'content';
	const value = raw_file[field];
	const type = typeof value;
	return (
		`an object with ${keys.length ? 'keys ' + keys.map((k) => `\`${k}\``).join(', ') : 'no keys'}` +
		` whose \`${field}\` is ${value === undefined ? 'missing' : value === null ? 'null' : (type === 'object' ? 'an ' : 'a ') + type}`
	);
};

type UncheckedRawGenFile = { [K in keyof RawGenFile]?: unknown };

/** The first field of a returned file whose type isn't `RawGenFile`'s, or `null`. */
const find_invalid_field = (raw_file: UncheckedRawGenFile): keyof RawGenFile | null => {
	const { content, filename, format } = raw_file;
	if (typeof content !== 'string') return 'content';
	if (filename !== undefined && typeof filename !== 'string') return 'filename';
	if (format !== undefined && typeof format !== 'boolean') return 'format';
	return null;
};

const to_gen_file = (origin_id: PathId, raw_gen_file: RawGenFile): GenFile => {
	const { content, filename, format = true } = raw_gen_file;
	const id = to_output_file_id(origin_id, filename);
	return { id, content, origin_id, format };
};

const to_output_file_id = (origin_id: PathId, raw_file_name: string | undefined): string => {
	if (raw_file_name === '') {
		throw Error(`Output file name cannot be an empty string`);
	}
	if (raw_file_name !== undefined && /(^|\/)\.{0,2}$/.test(raw_file_name)) {
		throw Error(`Output file name cannot name a directory: ${escape_controls(raw_file_name)}`);
	}
	const filename = raw_file_name ?? to_output_file_name(posix_basename(origin_id));
	// normalized, so two spellings of one path are one output
	const output_file_id = filename.startsWith('/')
		? posix_normalize(filename)
		: posix_join(posix_dirname(origin_id), filename);
	if (output_file_id === origin_id) {
		throw Error('Gen origin and output file ids cannot be the same');
	}
	return output_file_id;
};

/**
 * The default output file name for a genfile's file name: `a.gen.ts` gives `a.ts`,
 * and `a.gen.html.ts` gives `a.html`.
 * @throws `Error` - for a name without exactly one `gen` segment, or with more than two after it
 */
export const to_output_file_name = (filename: string): string => {
	const parts = filename.split('.');
	const gen_pattern_index = parts.indexOf(GEN_FILE_PATTERN_TEXT);
	if (gen_pattern_index === -1) {
		throw Error(`Invalid gen file name - '${GEN_FILE_PATTERN_TEXT}' not found in '${filename}'`);
	}
	if (gen_pattern_index !== parts.lastIndexOf(GEN_FILE_PATTERN_TEXT)) {
		throw Error(
			`Invalid gen file name - multiple instances of '${GEN_FILE_PATTERN_TEXT}' found in '${
				filename
			}'`
		);
	}
	if (gen_pattern_index < parts.length - 3) {
		// This check is technically unneccessary,
		// but ensures a consistent file naming convention.
		throw Error(
			`Invalid gen file name - only one additional extension is allowed to follow '${
				GEN_FILE_PATTERN
			}' in '${filename}'`
		);
	}
	const final_parts: Array<string> = [];
	const has_different_ext = gen_pattern_index === parts.length - 3;
	const length = has_different_ext ? parts.length - 1 : parts.length;
	for (let i = 0; i < length; i++) {
		if (i === gen_pattern_index) continue; // skip the `.gen.` pattern
		if (i === length - 1 && parts[i] === '') continue; // allow empty extension
		final_parts.push(parts[i]!);
	}
	return final_parts.join('.');
};

const validate_gen_files = (files: Array<GenFile>, root: PathId): void => {
	const ids = new Set();
	for (const file of files) {
		if (ids.has(file.id)) {
			throw Error(`Duplicate gen file id: ${print_path(file.id, root)}`);
		}
		ids.add(file.id);
	}
};

/**
 * Refuses an output path that more than one genfile writes, since their writes would race. It
 * sees only the genfiles in `gen_results`, so a run over some of the project's genfiles can miss a
 * collision that a full `gro gen` refuses.
 * @param root - the project root the paths print relative to
 * @throws `TaskError` - when an output is written by more than one genfile
 */
export const validate_gen_outputs = (gen_results: GenResults, root: PathId): void => {
	const origins_by_id: Map<PathId, Array<PathId>> = new Map();
	for (const result of gen_results.successes) {
		for (const file of result.files) {
			const origins = origins_by_id.get(file.id);
			if (origins) origins.push(file.origin_id);
			else origins_by_id.set(file.id, [file.origin_id]);
		}
	}
	const collisions: Array<string> = [];
	for (const [id, origins] of origins_by_id) {
		if (origins.length < 2) continue;
		collisions.push(
			`\n\t${print_path(id, root)} from ${origins.map((o) => print_path(o, root)).join(' and ')}`
		);
	}
	if (collisions.length) {
		throw new TaskError(
			'More than one genfile writes the same output, so their writes would race:' +
				collisions.join('')
		);
	}
};

export type AnalyzedGenResult =
	| {
			file: GenFile;
			existing_content: string;
			is_new: false;
			has_changed: boolean;
	  }
	| {
			file: GenFile;
			existing_content: null;
			is_new: true;
			has_changed: true;
	  };

/**
 * Reads each output of the successful genfiles to say whether it's new or changed.
 * @throws `TaskError` - for an output outside the project or at the project directory itself
 */
export const analyze_gen_results = async (
	fs_paths: FsPaths,
	gen_results: GenResults
): Promise<Array<AnalyzedGenResult>> => {
	const files = gen_results.successes.flatMap((result) => result.files);
	return map_concurrent(files, 10, (file) => analyze_gen_result(fs_paths, file));
};

/**
 * Opens a gen output's path, its symlinks followed, so a genfile writes and `gro gen --check`
 * reads only the project's files.
 * @throws `TaskError` - for an output outside the project or at the project directory itself
 */
const open_gen_output = async (fs_paths: FsPaths, file: GenFile): Promise<FsOpenedPath> => {
	const output = await fs_paths.open_path(file.id);
	if (output.dir !== fs_paths.project) {
		throw new TaskError(
			`Gen output ${print_path(file.id, fs_paths.project.path)} from ${print_path(file.origin_id, fs_paths.project.path)} resolves outside the project` +
				` (${escape_controls(output.path ? output.dir.path + '/' + output.path : output.dir.path)}),` +
				' and genfiles write only inside it'
		);
	}
	if (!output.path) {
		throw new TaskError(
			`Gen output ${print_path(file.id, fs_paths.project.path)} from ${print_path(file.origin_id, fs_paths.project.path)} resolves to the project` +
				' directory itself, which a genfile can never write'
		);
	}
	return output;
};

/**
 * Reads a gen output to say whether it's new or changed.
 * @throws `TaskError` - for an output outside the project or at the project directory itself
 */
export const analyze_gen_result = async (
	fs_paths: FsPaths,
	file: GenFile
): Promise<AnalyzedGenResult> => {
	const output = await open_gen_output(fs_paths, file);
	const existing_content = await output.dir.read_text_if_exists(output.path);
	if (existing_content === null) {
		return {
			file,
			existing_content: null,
			is_new: true,
			has_changed: true
		};
	}
	return {
		file,
		existing_content,
		is_new: false,
		has_changed: file.content !== existing_content
	};
};

/**
 * Writes the new and changed outputs of the successful genfiles, making missing directories.
 * @param analyzed_gen_results - what `analyze_gen_results` returned for the same `gen_results`
 * @throws `TaskError` - for an output outside the project or at the project directory itself
 */
export const write_gen_results = async (
	fs_paths: FsPaths,
	gen_results: GenResults,
	analyzed_gen_results: Array<AnalyzedGenResult>,
	log: Logger
): Promise<void> => {
	const files = gen_results.successes.flatMap((result) => result.files);
	await each_concurrent(files, 10, async (file) => {
		const analyzed = analyzed_gen_results.find((r) => r.file.id === file.id);
		if (!analyzed) throw Error('Expected to find analyzed result: ' + file.id);
		const root = fs_paths.project.path;
		const log_args = [
			print_path(file.id, root),
			'generated from',
			print_path(file.origin_id, root)
		];
		if (analyzed.is_new) {
			log.info('writing new', ...log_args);
			const output = await open_gen_output(fs_paths, file);
			const parent = posix_dirname(output.path);
			if (parent !== '.') await output.dir.mkdir(parent, { recursive: true });
			await write_gen_output(fs_paths, file);
		} else if (analyzed.has_changed) {
			log.info('writing changed', ...log_args);
			await write_gen_output(fs_paths, file);
		} else {
			log.info('skipping unchanged', ...log_args);
		}
	});
};

/** Opens the output at the write, after any directory it needs is made. */
const write_gen_output = async (fs_paths: FsPaths, file: GenFile): Promise<void> => {
	const output = await open_gen_output(fs_paths, file);
	await output.dir.write(output.path, file.content);
};

export interface FoundGenfiles {
	resolved_input_files: Array<ResolvedInputFile>;
	resolved_input_paths: Array<ResolvedInputPath>;
}

export type FindGenfilesResult = Result<{ value: FoundGenfiles }, FindGenfilesFailure>;
export type FindGenfilesFailure =
	| {
			type: 'unmapped_input_paths';
			unmapped_input_paths: Array<InputPath>;
			resolved_input_paths: Array<ResolvedInputPath>;
			reasons: Array<string>;
	  }
	| {
			type: 'input_directories_with_no_files';
			input_directories_with_no_files: Array<InputPath>;
			resolved_input_files: Array<ResolvedInputFile>;
			resolved_input_paths: Array<ResolvedInputPath>;
			reasons: Array<string>;
	  };

/**
 * Finds the genfiles beneath the input paths that are directories, and takes the ones that are files
 * as they are, whatever their names (`resolve_input_paths`). It fails when an input path names
 * nothing, or only directories where the search finds no genfile.
 * @param root_dirs - the absolute directories a relative input path is looked for in
 * @param root - the absolute project root `config.search_filters` test paths relative to,
 * defaults to the project of `fs_paths`
 */
export const find_genfiles = async (
	fs_paths: FsPaths,
	input_paths: Array<InputPath>,
	root_dirs: Array<PathId>,
	config: GroConfig,
	timings?: Timings,
	root: PathId = fs_paths.project.path
): Promise<FindGenfilesResult> => {
	const extensions: Array<string> = [GEN_FILE_PATTERN];

	const timing_to_resolve_input_paths = timings?.start('resolve input paths');
	const { resolved_input_paths, unmapped_input_paths } = await resolve_input_paths(
		fs_paths,
		input_paths,
		root_dirs,
		extensions
	);
	timing_to_resolve_input_paths?.();

	// Error if any input path could not be mapped.
	if (unmapped_input_paths.length) {
		return {
			ok: false,
			type: 'unmapped_input_paths',
			unmapped_input_paths,
			resolved_input_paths,
			reasons: unmapped_input_paths.map(
				(input_path) =>
					`Input path ${print_path(input_path, root)} cannot be mapped to a file or directory.`
			)
		};
	}

	// Find all of the files for any directories.
	const timing_to_fs_search = timings?.start('find files');
	const { resolved_input_files, input_directories_with_no_files } = await resolve_input_files(
		resolved_input_paths,
		async (id) =>
			await fs_paths.search_path(id, {
				filter: to_search_filters_relative(config.search_filters, root, id),
				file_filter: is_gen_path
			})
	);
	timing_to_fs_search?.();

	// Error if any input directory has no genfiles.
	if (input_directories_with_no_files.length) {
		return {
			ok: false,
			type: 'input_directories_with_no_files',
			input_directories_with_no_files,
			resolved_input_files,
			resolved_input_paths,
			reasons: input_directories_with_no_files.map(
				(input_path) =>
					`Input directory contains no matching files: ${print_path(input_path, root)}`
			)
		};
	}

	return {
		ok: true,
		value: {
			resolved_input_files,
			resolved_input_paths
		}
	};
};

export interface GenfileModule {
	gen: Gen;
}

export type GenfileModuleMeta = ModuleMeta<GenfileModule>;

export interface LoadedGenfiles {
	modules: Array<GenfileModuleMeta>;
	found_genfiles: FoundGenfiles;
}

export type LoadGenfilesResult = Result<{ value: LoadedGenfiles }, LoadGenfilesFailure>;
export type LoadGenfilesFailure = LoadModulesFailure<GenfileModuleMeta>;

/**
 * Imports the genfiles `find_genfiles` found, failing with every one that doesn't import or has no
 * valid `gen` export.
 * @param root - the absolute project root the failures name paths relative to
 */
export const load_genfiles = async (
	found_genfiles: FoundGenfiles,
	root: PathId,
	import_module: ImportModule,
	timings?: Timings
): Promise<LoadGenfilesResult> => {
	const loaded_modules = await load_modules(
		found_genfiles.resolved_input_files,
		validate_gen_module,
		(resolved_input_file, mod): GenfileModuleMeta => ({ id: resolved_input_file.id, mod }),
		root,
		import_module,
		timings
	);
	if (!loaded_modules.ok) {
		return loaded_modules;
	}
	return {
		ok: true,
		value: { modules: loaded_modules.modules, found_genfiles }
	};
};

export const validate_gen_module = (mod: Record<string, any>): mod is GenfileModule => {
	if (typeof mod.gen === 'function') return true;
	if (typeof mod.gen === 'object' && mod.gen !== null && typeof mod.gen.generate === 'function') {
		return true;
	}
	return false;
};

/**
 * Normalizes a genfile's `gen` export to a `GenConfig`, validating its `inputs`.
 * @param id - the genfile, named in the error
 * @param root - the absolute project root that `inputs` patterns anchor at
 * @throws `TaskError` - for `inputs` of the wrong shape, or with a pattern `GenInputs` refuses
 */
export const normalize_gen_config = (gen: Gen, id: PathId, root: PathId): GenConfig => {
	if (typeof gen === 'function') return { generate: gen };
	const problem = to_gen_inputs_problem(gen.inputs, root);
	if (problem !== null) {
		throw new TaskError(`Genfile ${print_path(id, root)} has invalid \`inputs\`: ${problem}`);
	}
	return gen;
};

const is_string_array = (value: unknown): value is Array<string> =>
	Array.isArray(value) && value.every((v) => typeof v === 'string');

/** What's wrong with a genfile's `inputs`, whose type nothing checks at runtime, or `null`. */
const to_gen_inputs_problem = (inputs: unknown, root: PathId): string | null => {
	if (inputs === undefined || inputs === 'all') return null;
	if (typeof inputs !== 'object' || inputs === null || Array.isArray(inputs)) {
		return "expected `'all'` or an object with `files` and `patterns`";
	}
	const { files, patterns } = inputs as { files?: unknown; patterns?: unknown };
	if (files !== undefined && !is_string_array(files)) return '`files` must be an array of strings';
	if (patterns === undefined) return null;
	if (!is_string_array(patterns)) return '`patterns` must be an array of strings';
	for (const pattern of patterns) {
		const problem = to_gen_pattern_problem(pattern, root);
		if (problem !== null) return problem;
	}
	return null;
};

/**
 * Why a pattern starting with `./`, `../`, or the root's path, after any `!`, can never match, or
 * `null` for any other. A leading `/` is gitignore's root anchor, so only a path through the root
 * itself is read as absolute.
 */
const to_gen_pattern_problem = (pattern: string, root: PathId): string | null => {
	const negation = pattern.startsWith('!') ? '!' : '';
	const path = pattern.slice(negation.length);
	const root_prefix = ensure_end(root, '/');
	const replacement = path.startsWith('./')
		? '/' + path.slice(2)
		: root_prefix !== '/' && path.startsWith(root_prefix)
			? '/' + path.slice(root_prefix.length)
			: null;
	if (replacement !== null) {
		return (
			`pattern \`${pattern}\` can never match, as patterns are relative to the project root` +
			` like a root \`.gitignore\`, so write \`${negation}${replacement}\``
		);
	}
	if (path.startsWith('../')) {
		return (
			`pattern \`${pattern}\` can never match, as patterns match only files inside the project` +
			' root, so name a file outside it in `files`'
		);
	}
	return null;
};
