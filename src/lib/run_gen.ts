import { st } from '@fuzdev/fuz_util/print.ts';
import type { PathId } from '@fuzdev/fuz_util/path.ts';
import { map_concurrent } from '@fuzdev/fuz_util/async.ts';

import {
	type GenFile,
	type GenResults,
	type GenfileModuleResult,
	type GenfileModuleMeta,
	to_gen_result,
	type RawGenResult,
	normalize_gen_config,
	create_gen_context,
	type GenContextBase
} from './gen.ts';
import { print_path } from './paths.ts';
import { escape_controls } from './escape_controls.ts';
import type { format_file as base_format_file } from './format_file.ts';

/**
 * Runs each genfile, normalizing and optionally formatting what it returns.
 * @param base - the context every genfile shares
 * @param root - the absolute project root, `origin_path` relative to it and `inputs` anchored at it
 */
export const run_gen = async (
	gen_modules: Array<GenfileModuleMeta>,
	base: GenContextBase,
	root: PathId,
	format_file?: typeof base_format_file
): Promise<GenResults> => {
	const { timings } = base;
	let input_count = 0;
	let output_count = 0;
	const timing_for_run_gen = timings.start('run_gen');
	const results = await map_concurrent(
		gen_modules,
		10,
		async (module_meta): Promise<GenfileModuleResult> => {
			input_count++;
			const { id } = module_meta;
			// the label prints in the debug log
			const timing_for_module = timings.start(escape_controls(id));

			let gen_config;
			try {
				gen_config = normalize_gen_config(module_meta.mod.gen, id, root);
			} catch (error) {
				return {
					ok: false,
					id,
					error,
					reason: st('red', `Error generating ${print_path(id, root)}`),
					elapsed: timing_for_module()
				};
			}
			const gen_ctx = create_gen_context(base, id, root);
			let raw_gen_result: RawGenResult;
			try {
				raw_gen_result = await gen_config.generate(gen_ctx);
			} catch (error) {
				return {
					ok: false,
					id,
					error,
					reason: st('red', `Error generating ${print_path(id, root)}`),
					elapsed: timing_for_module()
				};
			}

			// Convert the module's return value to a normalized form.
			let gen_result;
			try {
				gen_result = to_gen_result(id, raw_gen_result, root);
			} catch (error) {
				return {
					ok: false,
					id,
					error,
					reason: st('red', `Error generating ${print_path(id, root)}`),
					elapsed: timing_for_module()
				};
			}

			// Format the files if needed. `format_file` is synchronous and throws
			// on a real formatting error, which fails the genfile, so none of its files are written.
			const files: Array<GenFile> = [];
			for (const file of gen_result.files) {
				if (!format_file || !file.format) {
					files.push(file);
					continue;
				}
				try {
					files.push({ ...file, content: format_file(file.content, { filepath: file.id }) });
				} catch (error) {
					return {
						ok: false,
						id,
						error,
						reason: st(
							'red',
							`Error formatting ${print_path(file.id, root)} via ${print_path(id, root)}`
						),
						elapsed: timing_for_module()
					};
				}
			}

			output_count += files.length;
			return {
				ok: true,
				id,
				files,
				elapsed: timing_for_module()
			};
		}
	);
	return {
		results,
		successes: results.filter((r) => r.ok),
		failures: results.filter((r) => !r.ok),
		input_count,
		output_count,
		elapsed: timing_for_run_gen()
	};
};
