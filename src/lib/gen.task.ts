import { print_ms, st } from '@fuzdev/fuz_util/print.ts';
import { plural } from '@fuzdev/fuz_util/string.ts';
import type { Logger } from '@fuzdev/fuz_util/log.ts';
import type { Timings } from '@fuzdev/fuz_util/timings.ts';
import * as s from '@fuzdev/fuz_schema/schema.ts';
import { meta } from '@fuzdev/fuz_schema/meta.ts';

import { is_task_error, TaskError } from './task_error.ts';
import { run_gen } from './run_gen.ts';
import { RawInputPath, to_input_paths } from './input_path.ts';
import { format_file } from './format_file.ts';
import { print_path } from './paths.ts';
import { log_error_reasons } from './task_logging.ts';
import { append_error_causes, print_error_with_causes } from './internal/error_report.ts';
import { assert_no_implicit_rest_args } from './internal/forwarded_info_flags.ts';
import {
	write_gen_results,
	analyze_gen_results,
	find_genfiles,
	load_genfiles,
	validate_gen_outputs,
	type AnalyzedGenResult,
	type GenResults
} from './gen.ts';
import { SOURCE_DIRNAME } from './constants.ts';
import type { FsPaths } from './fs_paths.ts';
import type { GroConfig } from './gro_config.ts';
import type { ImportModule } from './modules.ts';
import type { ParsedSvelteConfig } from './svelte_config.ts';
import { cwd } from './cwd.ts';
import { SVELTEKIT_CLI_GRANT, sveltekit_sync_if_obviously_needed } from './sveltekit_helpers.ts';
import type { BuiltinPrograms, BuiltinTask, BuiltinTaskGrants } from './builtin_host.ts';

/** @nodocs */
export const Args = s.object({
	_: s.with_default_fn(
		meta(s.array(RawInputPath), { description: 'input paths to generate' }),
		() => [SOURCE_DIRNAME]
	),
	root_dirs: s.with_default_fn(
		meta(s.array(s.string), {
			description:
				'root directories to look for relative input paths in, except ones starting with `.`'
		}), // TODO `PathId` schema
		() => [cwd()]
	),
	check: s.with_default(
		meta(s.boolean, { description: 'exit with a nonzero code if any files need to be generated' }),
		false
	)
});
export type Args = s.Infer<typeof Args>;

const grants = {
	// reads the genfiles and their inputs, and writes what they generate
	fs: { read: ['.'], write: ['.'] },
	// for a genfile that builds an `FsRemovablePaths`, whose removals refuse the home directory
	env: ['HOME'],
	// loads the genfiles, which run as the project's code
	project_modules: true,
	programs: {
		// syncs SvelteKit's files when they're missing, as a genfile reading the library's types
		// needs `$app/tsconfig`; `svelte-kit sync` loads the project's Vite config,
		// code whose environment Gro can't know
		sveltekit_cli: SVELTEKIT_CLI_GRANT
	}
} as const satisfies BuiltinTaskGrants;

/** @nodocs */
export const task: BuiltinTask<Args, typeof grants> = {
	summary: 'run code generation scripts',
	Args,
	grants,
	run: (ctx) => {
		assert_no_implicit_rest_args('gen', ctx.implicit_rest_args);
		return run_gen_task(
			ctx.task_args,
			{ config: ctx.config },
			{
				fs_paths: ctx.host.fs_paths,
				import_module: ctx.host.import_module,
				programs: ctx.host.programs,
				load_svelte_config: () => ctx.svelte_config,
				log: ctx.log,
				timings: ctx.timings
			}
		);
	}
};

export interface GenTaskOptions {
	/** Its `search_filters` narrow which genfiles are found, and each genfile gets it in its context. */
	config: GroConfig;
}

export interface GenTaskDeps {
	fs_paths: FsPaths;
	/** Loads the genfiles. */
	import_module: ImportModule;
	/** Finds `svelte-kit` to sync SvelteKit's files when they're missing. */
	programs: Pick<BuiltinPrograms<'sveltekit_cli'>, 'find'>;
	/** Called each time a genfile reads the Svelte config, so it should memoize. */
	load_svelte_config: () => Promise<ParsedSvelteConfig>;
	log: Logger;
	timings: Timings;
}

/**
 * Runs the genfiles under the input paths and writes what they generate, or with `check` compares it
 * to what's on disk, `gro gen`'s body.
 *
 * With the input path `src` alone, the default, finding no genfiles is a success.
 * @throws `TaskError` - when an input path is missing or has no genfile, unless it's `src` alone;
 * when a genfile doesn't load, before any runs; when two write the same output or one writes outside
 * the project, before any output is written; when one fails, though without `check` the others'
 * outputs are written first; and with `check`, when an output is new or changed
 */
export const run_gen_task = async (
	args: Args,
	options: GenTaskOptions,
	deps: GenTaskDeps
): Promise<void> => {
	const { _: raw_input_paths, root_dirs, check } = args;
	const { config } = options;
	const { fs_paths, import_module, programs, load_svelte_config, log, timings } = deps;

	await sveltekit_sync_if_obviously_needed(
		fs_paths,
		{ find: () => programs.find('sveltekit_cli') },
		log
	);

	const root = fs_paths.project.path;
	const input_paths = to_input_paths(raw_input_paths, root);

	// load all of the gen modules
	const found = await find_genfiles(fs_paths, input_paths, root_dirs, config, timings);
	if (!found.ok) {
		// most projects have no genfiles, and some no `src/`, so `src` on its own, the default, may be
		// missing or hold none
		const is_default_input = raw_input_paths.length === 1 && raw_input_paths[0] === SOURCE_DIRNAME;
		if (is_default_input) {
			log.info('no gen modules found in ' + input_paths.join(', '));
			return;
		}
		log_error_reasons(log, found.reasons);
		throw new TaskError('Failed to find gen modules.');
	}
	const found_genfiles = found.value;
	log.info(
		'gen files',
		found_genfiles.resolved_input_files.map((f) => f.id)
	);
	const loaded = await load_genfiles(found_genfiles, root, import_module, timings);
	if (!loaded.ok) {
		log_error_reasons(log, loaded.reasons);
		throw new TaskError('Failed to load gen modules.');
	}
	const loaded_genfiles = loaded.value;

	// run `gen` on each of the modules
	const timing_to_generate_code = timings.start('generate code'); // TODO this ignores `gen_results.elapsed` - should it return `Timings` instead?
	const gen_results = await run_gen(
		loaded_genfiles.modules,
		{ config, log, timings, load_svelte_config },
		root,
		format_file
	);
	timing_to_generate_code();

	validate_gen_outputs(gen_results, root);

	const fail_count = gen_results.failures.length;
	const analyzed_gen_results = await analyze_gen_results(fs_paths, gen_results);
	if (check) {
		// check if any files changed, and if so, throw errors,
		// but if there are gen failures, skip the check and defer to their errors
		if (!fail_count) {
			log.info('checking generated files for changes');
			const timing_to_check_results = timings.start('check results for changes');

			let has_unexpected_changes = false;
			for (const analyzed of analyzed_gen_results) {
				if (!analyzed.has_changed) continue;
				has_unexpected_changes = true;
				log.error(
					st(
						'red',
						`Generated file ${print_path(analyzed.file.id, root)} via ${print_path(
							analyzed.file.origin_id,
							root
						)} ${analyzed.is_new ? 'is new' : 'has changed'}.`
					)
				);
			}
			timing_to_check_results();
			if (has_unexpected_changes) {
				throw new TaskError(
					'Failed gen check. Some generated files have unexpectedly changed.' +
						' Run `gro gen` and try again.'
				);
			}
			log.info('check passed, no files have changed');
		}
	} else {
		const timing_to_output_results = timings.start('output results');
		await write_gen_results(fs_paths, gen_results, analyzed_gen_results, log);
		timing_to_output_results();
	}

	// collect and format output with summary
	const output_lines = collect_output_lines(gen_results, analyzed_gen_results, root);
	const new_count = analyzed_gen_results.filter((r) => r.is_new).length;
	const changed_count = analyzed_gen_results.filter((r) => r.has_changed && !r.is_new).length;
	const unchanged_count = analyzed_gen_results.filter((r) => !r.is_new && !r.has_changed).length;
	const error_count = gen_results.failures.length;

	log.info(
		format_gen_output(output_lines) +
			`\n\n\t${new_count} ${st(new_count > 0 ? 'green' : 'gray', 'new')}, ${changed_count} ${st(
				changed_count > 0 ? 'cyan' : 'gray',
				'changed'
			)}, ${unchanged_count} ${st('gray', 'unchanged')}${
				error_count ? `, ${error_count} ${st('red', 'error' + plural(error_count))}` : ''
			} from ${gen_results.input_count} input file${plural(gen_results.input_count)}`
	);

	if (fail_count) {
		for (const result of gen_results.failures) {
			log.error(
				result.reason,
				'\n',
				is_task_error(result.error)
					? st('yellow', result.error.message)
					: print_error_with_causes(result.error)
			);
		}
		throw new TaskError(`Failed to generate ${fail_count} file${plural(fail_count)}.`);
	}
};

interface GenStatus {
	symbol: string;
	color: Parameters<typeof st>[0];
	text: string;
}

const format_gen_status = (analyzed: AnalyzedGenResult | undefined): GenStatus => {
	if (!analyzed) return { symbol: '?', color: 'gray', text: 'unknown' };
	if (analyzed.is_new) return { symbol: '\u25cf', color: 'green', text: 'new' };
	if (analyzed.has_changed) return { symbol: '\u25d0', color: 'cyan', text: 'changed' };
	return { symbol: '\u25cb', color: 'gray', text: 'unchanged' };
};

interface OutputLine {
	status: GenStatus;
	elapsed: string;
	source: string;
	target: string;
	is_error: boolean;
}

const to_error_text = (error: Error | null | undefined): string => {
	// a genfile can throw anything
	if (error === null || error === undefined) return `Unknown error: ${error}`;
	return (
		(is_task_error(error) || !error.stack ? null : append_error_causes(error.stack, error)) ||
		error.message ||
		'error'
	);
};

const collect_output_lines = (
	gen_results: GenResults,
	analyzed_gen_results: Array<AnalyzedGenResult>,
	root: string
): Array<OutputLine> => {
	const output_lines: Array<OutputLine> = [];

	for (const result of gen_results.results) {
		if (result.ok) {
			for (const file of result.files) {
				const analyzed = analyzed_gen_results.find((a) => a.file.id === file.id);
				output_lines.push({
					status: format_gen_status(analyzed),
					elapsed: print_ms(result.elapsed),
					source: print_path(result.id, root),
					target: print_path(file.id, root),
					is_error: false
				});
			}
		} else {
			output_lines.push({
				status: { symbol: '\u{1f7a9}', color: 'red', text: 'error' },
				elapsed: print_ms(result.elapsed),
				source: print_path(result.id, root),
				target: st('red', to_error_text(result.error)),
				is_error: true
			});
		}
	}

	return output_lines;
};

const format_gen_output = (output_lines: Array<OutputLine>): string => {
	// calculate column widths for alignment
	const max_elapsed_length = Math.max(...output_lines.map((l) => l.elapsed.length));
	const max_source_length = Math.max(...output_lines.map((l) => l.source.length));

	// format the output lines
	let log_result = 'gen results:';
	for (const line of output_lines) {
		const elapsed_text = line.elapsed.padStart(max_elapsed_length);
		const source_text = line.source.padEnd(max_source_length);
		log_result += `\n\t${st(line.status.color, line.status.symbol)}  ${elapsed_text}  ${
			source_text
		} \u2192 ${line.target}`;
	}
	return log_result;
};
