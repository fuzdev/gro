import type { FsPaths } from './fs_paths.ts';

/**
 * The config files ESLint reads at a project's root, in the order it looks for them:
 * the flat config names, then the legacy `.eslintrc` names, which an older ESLint reads,
 * or ESLint 9 with `ESLINT_USE_FLAT_CONFIG=false`.
 */
export const ESLINT_CONFIG_FILENAMES: ReadonlyArray<string> = [
	'eslint.config.js',
	'eslint.config.mjs',
	'eslint.config.cjs',
	'eslint.config.ts',
	'eslint.config.mts',
	'eslint.config.cts',
	'.eslintrc.js',
	'.eslintrc.cjs',
	'.eslintrc.yaml',
	'.eslintrc.yml',
	'.eslintrc.json',
	'.eslintrc'
];

/**
 * Finds the first of `ESLINT_CONFIG_FILENAMES` at the project's root, to tell whether the project
 * means to lint. Any entry at a name counts, even a symlink to nothing.
 *
 * It doesn't look for other configs ESLint can read, such as one in a directory above the root or an
 * `eslintConfig` in `package.json`.
 * @returns the config's file name, or `null` when the root has none
 * @throws `FsError` - when checking a name fails other than by its absence
 */
export const find_eslint_config = async (fs_paths: FsPaths): Promise<string | null> => {
	for (const name of ESLINT_CONFIG_FILENAMES) {
		if ((await fs_paths.project.stat(name, { follow: false })) !== null) return name;
	}
	return null;
};
