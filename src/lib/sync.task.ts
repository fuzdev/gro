import * as s from '@fuzdev/fuz_schema/schema.ts';
import { meta } from '@fuzdev/fuz_schema/meta.ts';
import type { Logger } from '@fuzdev/fuz_util/log.ts';
import { plural } from '@fuzdev/fuz_util/string.ts';
import type { PackageJsonExports } from '@fuzdev/fuz_util/package_json.ts';

import { package_json_sync, type PackageJsonSyncResult } from './package_json.ts';
import {
	project_has_sveltekit_app,
	SVELTEKIT_CLI_GRANT,
	sveltekit_sync
} from './sveltekit_helpers.ts';
import {
	install_with_cache_healing_or_throw,
	NPM_CLI_PROGRAM_GRANT
} from './npm_install_helpers.ts';
import type { FsPaths } from './fs_paths.ts';
import type { GroConfig } from './gro_config.ts';
import type { ProcessOutput } from './stdout.ts';
import type {
	BuiltinInvokes,
	BuiltinInvokeTask,
	BuiltinPrograms,
	BuiltinTask,
	BuiltinTaskGrants
} from './builtin_host.ts';

/** @nodocs */
export const Args = s.object({
	sveltekit: s.with_default(meta(s.boolean, { description: 'dual of no-sveltekit' }), true),
	'no-sveltekit': s.with_default(
		meta(s.boolean, { description: 'opt out of svelte-kit sync' }),
		false
	),
	package_json: s.with_default(meta(s.boolean, { description: 'dual of no-package_json' }), true),
	'no-package_json': s.with_default(
		meta(s.boolean, { description: 'opt out of package.json sync' }),
		false
	),
	gen: s.with_default(meta(s.boolean, { description: 'dual of no-gen' }), true),
	'no-gen': s.with_default(meta(s.boolean, { description: 'opt out of running gen' }), false),
	install: s.with_default(meta(s.boolean, { description: 'opt into installing packages' }), false)
});
export type Args = s.Infer<typeof Args>;

const grants = {
	// reads `package.json` and Gro's installed packages, and writes `package.json`'s exports
	fs: { read: ['.'], write: ['.'] },
	programs: {
		// `--install`
		npm_cli: NPM_CLI_PROGRAM_GRANT,
		// `svelte-kit sync` loads the project's Vite config, code whose environment Gro can't know
		sveltekit_cli: SVELTEKIT_CLI_GRANT
	},
	// the install's output
	stderr: true,
	invokes: { gen: {} }
} as const satisfies BuiltinTaskGrants;

/** @nodocs */
export const task: BuiltinTask<Args, typeof grants> = {
	summary: 'optionally install packages, sync SvelteKit, update `package.json`, and run `gro gen`',
	Args,
	grants,
	run: ({ task_args, invoke_task, config, log, gro, host }) =>
		run_sync(
			task_args,
			{ map_package_json: config.map_package_json, gro_dir: gro.dir },
			{ fs_paths: host.fs_paths, programs: host.programs, stderr: host.stderr, invoke_task, log }
		)
};

/**
 * The data `run_sync` takes beside its args.
 */
export interface SyncOptions {
	map_package_json: GroConfig['map_package_json'];
	/**
	 * The running Gro's package directory, whose installed packages `install` checks for changes,
	 * `null` when the running Gro isn't on disk, so there's nothing loaded from it to go stale.
	 */
	gro_dir: string | null;
}

/**
 * What `run_sync` reaches, picked from a builtin's `host` and context.
 */
export interface SyncDeps {
	fs_paths: FsPaths;
	programs: BuiltinPrograms<'npm_cli' | 'sveltekit_cli'>;
	stderr: ProcessOutput;
	invoke_task: BuiltinInvokeTask<BuiltinInvokes<typeof grants>>;
	log: Logger;
}

/**
 * Installs packages, syncs SvelteKit and `package.json`, and runs gen, each optional,
 * `gro sync`'s body.
 * @param args - the task's parsed args
 * @param options - the config's `map_package_json` and the running Gro's package directory
 * @param deps - the project's boundary, the programs, stderr, the nested `gen`, and the log
 */
export const run_sync = async (args: Args, options: SyncOptions, deps: SyncDeps): Promise<void> => {
	const { sveltekit, package_json, gen, install } = args;
	const { map_package_json, gro_dir } = options;
	const { fs_paths, programs, stderr, invoke_task, log } = deps;

	if (install) {
		await install_with_cache_healing_or_throw(
			{ program: () => programs.program('npm_cli') },
			gro_dir === null
				? { log, stderr }
				: { log, stderr, throw_if_gro_packages_changed: true, fs_paths, gro_dir }
		);
	}

	// a project declaring SvelteKit that isn't installed still gets the install hint
	if (sveltekit && (await project_has_sveltekit_app(fs_paths, log))) {
		await sveltekit_sync({ find: () => programs.find('sveltekit_cli') });
		log.info('synced SvelteKit');
	}

	if (package_json && map_package_json) {
		const synced = await package_json_sync(fs_paths, map_package_json);
		log.info(to_package_json_synced_message(synced));
	}

	if (gen) {
		await invoke_task('gen');
	}
};

/**
 * How many exports `exports` declares: a string, or an object of conditions with no subpath key,
 * is the package's one export, the root's, as Node reads an object's keys as all subpaths,
 * starting with `.`, or all conditions.
 */
const to_export_count = (exports: PackageJsonExports | undefined): number => {
	if (!exports) return 0;
	if (typeof exports === 'string') return 1;
	const keys = Object.keys(exports);
	return keys.some((key) => key.startsWith('.')) ? keys.length : 1;
};

/**
 * What `gro sync` reports of its write of `package.json`, worded from what changed.
 * @param synced - what `package_json_sync` found, having written it
 */
const to_package_json_synced_message = (synced: PackageJsonSyncResult): string => {
	if (!synced.changed) return 'package.json is up to date';
	if (!synced.exports_changed) return 'updated package.json, its exports unchanged';
	const count = to_export_count(synced.package_json?.exports);
	return `updated package.json exports with ${count} total export${plural(count)}`;
};
