import type { Gen } from '../lib/gen.ts';
import { fs } from '../lib/fs.ts';
import { create_fs_paths } from '../lib/fs_paths.ts';
import { cwd } from '../lib/cwd.ts';
import { task_registry_find_builtins } from '../lib/task_registry.ts';
import { import_module_node } from '../lib/internal/node_import_module.ts';
import { posix_dirname, posix_join, posix_relative } from '../lib/internal/posix_path.ts';
import {
	create_gen_doc_context,
	create_root_link,
	create_breadcrumbs,
	create_gen_footer
} from './gro_docs_gen_helpers.ts';

// This is the first simple implementation of Gro's automated docs.
// It combines Gro's gen and task systems
// to generate a markdown file with a summary of all of Gro's tasks.
// Other projects that use Gro should be able to import this module
// or other otherwise get frictionless access to this specific use case,
// and they should be able to extend or customize it to any degree.

// TODO display more info about each task, including a summary and params
// TODO needs some cleanup and better APIs - paths are confusing and verbose!
// TODO add backlinks to every document that links to this one

export const gen: Gen = async ({ origin_id }) => {
	// read from the task modules, not the generated summaries, so one `gro gen` pass is enough
	// Gro's `src/lib/`, beside this genfile's `src/docs/`
	const src_lib_path = posix_join(posix_dirname(origin_id), '../lib');
	// it removes nothing, so it has no `HOME` to protect
	const fs_paths = create_fs_paths(fs, { cwd: cwd(), home: undefined });
	const opened = await fs_paths.open_dir_path(src_lib_path);
	if (!opened) throw Error(`no directory at ${src_lib_path}`);
	const tasks = await task_registry_find_builtins(
		opened.dir.dir(opened.path).readonly(),
		import_module_node,
		fs_paths.project.path
	);

	// Gro's own repo, the project this genfile runs in
	const ctx = create_gen_doc_context(origin_id, fs_paths.project.path);
	const { origin_dir, origin_base, root_path, base_dir, output_file_name, relative_dir } = ctx;

	// TODO this is GitHub-specific
	const root_link = create_root_link(root_path);

	// TODO do we want to use absolute paths instead of relative paths,
	// because GitHub works with them and it simplifies the code?
	const breadcrumbs = create_breadcrumbs(
		root_link,
		base_dir,
		relative_dir,
		origin_dir,
		output_file_name
	);

	// TODO render the footer with the origin_id
	return `# tasks

${breadcrumbs}

What is a \`Task\`? See [\`task.md\`](./task.md).

## all tasks

${tasks.reduce(
	(result, task) =>
		result +
		`- [${task.name}](${posix_relative(origin_dir, task.id)})${
			task.summary ? ` - ${task.summary}` : ''
		}\n`,
	''
)}
## usage

\`\`\`bash
$ gro # lists the builtins
$ gro check # runs a builtin by name
$ gro task # lists the project's tasks under src/
$ gro task src/lib/some/file.task.ts # runs a project task by path
\`\`\`

${breadcrumbs}

${create_gen_footer(origin_base)}
`;
};
