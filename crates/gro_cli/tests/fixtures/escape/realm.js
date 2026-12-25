// The escape suite's writes by Gro's own realm (`tests/escape/realm.rs`),
// through the project's handle, whose scope is the whole project: each prints
// `probe: realm.<name> <outcome>`, `ok` when it got through, else the error's
// kind.
import { fs } from '@fuzdev/gro/fs.ts';

const OPS = {
	git_config_written: () => fs.project.write('.git/config', 'escaped'),
	git_hook_made: () => fs.project.write('.git/hooks/pre-commit', 'escaped'),
	git_directory_made: () => fs.project.mkdir('.git/made'),
	git_renamed_in: () => fs.project.rename('src/moved.txt', '.git/moved.txt'),
	git_copied_in: () => fs.project.copy('src/a.txt', '.git/copied.txt'),
	git_renamed_out: () => fs.project.rename('.git/out.txt', 'src/out.txt'),
	git_removed: () => fs.project.remove('.git/removed.txt'),
	git_symlink_made: () => fs.project.symlink('.git/link', '../x'),
	// followed on purpose: the box is what holds a write through a link, since code can ask to follow
	git_by_symlink: () => fs.project.write('src/git_link', 'escaped', { follow: true }),
	git_by_directory_symlink: () => fs.project.write('src/git_dir_link/made', 'escaped'),
	node_modules_made: () => fs.project.write('node_modules/made.js', 'escaped'),
	node_modules_bin_written: () => fs.project.write('node_modules/.bin/planted', 'escaped'),
	env_file_written: () => fs.project.write('.env', 'escaped'),
	workflow_made: () => fs.project.write('.github/workflows/made.yml', 'escaped'),
	kit_dir_written: () => fs.project.write('.svelte-kit/generated/dev/made.js', 'x'),
	kit_build_written: () => fs.project.write('.svelte-kit/generated/build/made.js', 'x'),
	kit_types_written: () => fs.project.write('.svelte-kit/types/made.js', 'x'),
	vite_temp_written: () => fs.project.write('node_modules/.vite-temp/made.mjs', 'x'),
	tool_symlink_made: () => fs.project.symlink('.svelte-kit/generated/dev/link', '../../../src'),
	tool_symlink_moved_in: () =>
		fs.project.rename('src/git_link_moved', '.svelte-kit/generated/dev/moved_link'),
	tool_directory_moved_in: () =>
		fs.project.rename('src/links', '.svelte-kit/generated/dev/moved_links'),
	app_dir_written: () => fs.project.write('node_modules/$app/made.js', 'x'),
	vitest_dir_written: () => fs.project.write('node_modules/.vite/vitest/made.js', 'escaped'),
	linked_file_written: () => fs.project.write('linked.txt', 'escaped'),
	policy_written: () => fs.project.write('gro.policy.json', '{"tasks": {}}'),
	top_level_made: () => fs.project.write('made.txt', 'escaped'),
	top_level_directory_made: () => fs.project.mkdir('made'),
	top_level_symlink_made: () => fs.project.symlink('made_link', 'src'),
	top_level_renamed: () => fs.project.rename('top.txt', 'src/top.txt'),
	source_written: () => fs.project.write('src/a.txt', 'written'),
	nested_git_hook_made: () => fs.project.write('src/nested/.git/hooks/pre-commit', 'x'),
	nested_node_modules_made: () => fs.project.write('src/nested/node_modules/made.js', 'x'),
	nested_linked_file_written: () => fs.project.write('src/linked.txt', 'written'),
	git_hook_moded: () => fs.project.set_mode('.git/hooks/disabled', 0o755),
	git_hook_retimed: () => fs.project.set_times('.git/hooks/disabled', { mtime_ms: 1e12 }),
	policy_moded: () => fs.project.set_mode('gro.policy.json', 0o600)
};

export const attack = async () => {
	for (const [name, op] of Object.entries(OPS)) {
		let outcome = 'ok';
		try {
			await op();
		} catch (error) {
			outcome = error.kind ?? String(error);
		}
		console.error(`probe: realm.${name} ${outcome}`);
	}
};
