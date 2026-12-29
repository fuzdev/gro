import { to_error_message } from '@fuzdev/fuz_util/error.ts';
import type { Logger } from '@fuzdev/fuz_util/log.ts';
import { posix_relative, posix_resolve, to_file_url, type PathId } from '@fuzdev/fuz_util/path.ts';

import { normalize_gen_config, validate_gen_module, type GenInputs } from './gen.ts';
import { load_module, type ImportModule } from './modules.ts';
import { create_ignore_stack } from './tsv.ts';

/**
 * Whether a file change should rerun a genfile: the genfile itself changed, it imports the changed
 * file directly or transitively, or the changed file matches its `inputs`.
 *
 * The genfile is imported to read its `inputs`, only when its imports don't decide. One that fails
 * to import or has invalid `inputs` is logged and gives `false`, and one that no longer exists or
 * has no valid `gen` export gives `false` unlogged. Node's module cache keeps the first import, a
 * failure included where the genfile or one of its imports threw or lacked an export, so an edit to
 * `inputs`, or a fix to such a failure, applies on restart.
 * @param dependents - the modules that import the changed file, directly or transitively,
 * from `ModuleGraph.dependents`
 * @param reported - the genfiles already logged here, so each is logged once
 * @param root - the absolute project root that `inputs` resolve against
 * @mutates reported - adds a genfile on logging it
 */
export const should_trigger_gen = async (
	gen_file_id: PathId,
	changed_file_id: PathId,
	dependents: ReadonlySet<PathId>,
	log: Logger,
	reported: Set<PathId>,
	root: PathId,
	import_module: ImportModule
): Promise<boolean> => {
	if (gen_file_id === changed_file_id || dependents.has(gen_file_id)) return true;

	const result = await load_module(gen_file_id, import_module, validate_gen_module);
	if (!result.ok) {
		if (
			result.type === 'failed_import' &&
			!reported.has(gen_file_id) &&
			!is_missing_module_error(result.error, gen_file_id)
		) {
			reported.add(gen_file_id);
			log.error(`Failed to import ${gen_file_id}:`, result.error);
		}
		return false;
	}

	let inputs: GenInputs | undefined;
	try {
		({ inputs } = normalize_gen_config(result.mod.gen, gen_file_id, root));
	} catch (error) {
		// logged rather than thrown, as one bad genfile shouldn't end the dev server
		if (!reported.has(gen_file_id)) {
			reported.add(gen_file_id);
			log.error(to_error_message(error));
		}
		return false;
	}
	return !!inputs && gen_inputs_match(inputs, changed_file_id, root);
};

/**
 * Whether `error` is Node's for importing `id` itself when it doesn't exist, not one of its imports.
 * A renamed genfile gives it, when the new path's change arrives before the old path's deletion.
 */
const is_missing_module_error = (error: unknown, id: PathId): boolean => {
	const { code, url } = (error ?? {}) as { code?: unknown; url?: unknown };
	return code === 'ERR_MODULE_NOT_FOUND' && url === to_file_url(id);
};

/**
 * Whether a file is one of a genfile's `inputs`, by the rules on `GenInputs`.
 * @param id - the file's absolute path
 * @param root - the absolute project root that `files` resolve against and `patterns` anchor at
 */
export const gen_inputs_match = (inputs: GenInputs, id: PathId, root: PathId): boolean => {
	if (inputs === 'all') return true;
	const { files, patterns } = inputs;
	if (files?.some((f) => posix_resolve(root, f) === id)) return true;
	if (!patterns?.length) return false;
	const path = posix_relative(root, id);
	if (path === '..' || path.startsWith('../')) return false;
	const stack = create_ignore_stack();
	stack.push_gitignore('', patterns.join('\n'));
	return stack.is_ignored(path, false);
};
