import { st } from '@fuzdev/fuz_util/print.ts';
import type { WrittenConfig } from '@changesets/types';
import { join } from 'node:path';

import type { TaskContext } from '../task.ts';
import type { Args } from '../changeset.task.ts';
import { TaskError } from '../task_error.ts';
import {
	find_cli,
	spawn_cli,
	spawn_result_is_ok,
	to_local_cli_path,
	to_spawn_result_message
} from '../cli.ts';
import { format_error_detail } from '../error_detail.ts';
import {
	install_with_cache_healing_or_throw,
	to_install_programs
} from '../npm_install_helpers.ts';
import { stderr } from '../stderr.ts';
import { escape_controls } from '../escape_controls.ts';
import { has_sveltekit_library } from '../sveltekit_helpers.ts';
import {
	CHANGESET_CLI,
	ChangesetBump,
	CHANGESET_PUBLIC_ACCESS,
	CHANGESET_RESTRICTED_ACCESS
} from '../changeset_helpers.ts';
import { package_json_load } from '../package_json.ts';
import { fs } from '../fs.ts';
import { create_fs_paths, type FsOpenedPath } from '../fs_paths.ts';
import { spawn, type SpawnProgram } from '../spawn.ts';
import { is_spawn_error } from '../spawn_error.ts';
import { shell_quote, shell_quote_args } from './shell_quote.ts';

/** The first major version of Changesets whose `add` takes a message with a bump. */
const CHANGESETS_MESSAGE_MAJOR_MIN = 3;

export const run_changeset_task = async (ctx: TaskContext<Args>): Promise<void> => {
	const {
		invoke_task,
		task_args: {
			_: [message],
			minor,
			major,
			dir,
			access: access_arg,
			changelog,
			dep
		},
		log,
		gro
	} = ctx;

	if (!message && (minor || major)) throw new TaskError('cannot bump version without a message');
	if (minor && major) throw new TaskError('cannot bump both minor and major');

	if (message) assert_changesets_keeps_message(message);

	const bump: ChangesetBump = minor ? 'minor' : major ? 'major' : 'patch';

	const found_changeset_cli = find_cli(spawn, CHANGESET_CLI, { pass_env: 'all' });
	if (!found_changeset_cli) {
		throw new TaskError('changeset command not found: install @changesets/cli locally or globally');
	}

	const run_changeset_cli = async (cli_args: Array<string>): Promise<void> => {
		const result = await spawn_cli(found_changeset_cli, cli_args, log);
		if (!spawn_result_is_ok(result)) {
			const command = shell_quote_args([CHANGESET_CLI, ...cli_args]);
			throw new TaskError(`\`${command}\` failed: ${to_spawn_result_message(result)}`);
		}
	};

	// before anything is written
	if (message) await assert_changesets_takes_message(found_changeset_cli);

	const fs_paths = create_fs_paths(fs);

	const package_json = await package_json_load(fs_paths);

	const has_sveltekit_library_result = await has_sveltekit_library(fs_paths, package_json);
	if (!has_sveltekit_library_result.ok) {
		throw new TaskError(
			'Failed to find SvelteKit library: ' + has_sveltekit_library_result.message
		);
	}

	const path = join(dir, 'config.json');

	const config_file = await fs_paths.open_path(path);
	const inited = await config_file.dir.exists(config_file.path);

	if (!inited) {
		await run_changeset_cli(['init']);
		const inited_config_file = await fs_paths.open_path(path);
		// `changeset init` exits 0 when its prompts are cancelled
		if (!(await inited_config_file.dir.exists(inited_config_file.path))) {
			throw new TaskError(`\`changeset init\` wrote no ${escape_controls(path)}`);
		}

		const access =
			access_arg ?? (package_json.private ? CHANGESET_RESTRICTED_ACCESS : CHANGESET_PUBLIC_ACCESS);

		const access_color = access === CHANGESET_RESTRICTED_ACCESS ? 'blue' : 'red';
		log.info('initing changeset with ' + st(access_color, access) + ' access');
		await update_changeset_config(inited_config_file, (config) => ({
			...config,
			access,
			changelog
		}));

		if (dep) {
			await install_with_cache_healing_or_throw(
				to_install_programs(spawn),
				gro.dir === null
					? { install_args: ['-D', changelog], log, stderr }
					: {
							install_args: ['-D', changelog],
							log,
							stderr,
							throw_if_gro_packages_changed: true,
							fs_paths,
							gro_dir: gro.dir
						}
			);
		}
	}

	await invoke_task('sync', { install: inited || !dep }); // no second install right after the changelog's above

	await run_changeset_cli(
		// each joined by `=`, so a message that begins with `-` isn't read as a flag
		message ? ['add', `--message=${message}`, `--${bump}=${package_json.name}`] : []
	);
};

/**
 * Refuses a message Changesets would change: its arg parser reads one that's a number to JS, a blank
 * one included, as that number, so `007` would be written as `7`.
 */
const assert_changesets_keeps_message = (message: string): void => {
	const number = Number(message);
	if (Number.isFinite(number) && String(number) !== message) {
		throw new TaskError(
			`Changesets reads the message ${shell_quote(message)} as a number and would write ${number}: reword it`
		);
	}
};

/**
 * Refuses a Changesets too old to take a message with a bump, or whose version can't be read.
 */
const assert_changesets_takes_message = async (changeset_cli: SpawnProgram): Promise<void> => {
	const version = await load_changesets_version(changeset_cli);
	if (version !== null && Number.parseInt(version, 10) >= CHANGESETS_MESSAGE_MAJOR_MIN) return;
	// the project's own copy is found first, so a global install wouldn't replace it
	const install_flag = changeset_cli.name === to_local_cli_path(CHANGESET_CLI) ? '-D' : '-g';
	throw new TaskError(
		`gro changeset with a message needs Changesets ${CHANGESETS_MESSAGE_MAJOR_MIN} or later, and ` +
			(version === null ? "couldn't read the version of the one it found" : `found ${version}`) +
			`: npm i ${install_flag} @changesets/cli@latest`
	);
};

/** The version `changeset --version` prints, or `null` when it fails or prints anything else. */
const load_changesets_version = async (changeset_cli: SpawnProgram): Promise<string | null> => {
	let output;
	try {
		output = await changeset_cli.out(['--version']);
	} catch (error) {
		if (is_spawn_error(error)) throw new TaskError(format_error_detail(error), { cause: error });
		throw error;
	}
	if (!spawn_result_is_ok(output)) return null;
	return VERSION_MATCHER.exec(output.stdout.trim())?.[0] ?? null;
};

const VERSION_MATCHER = /^\d+\.\d+\.\d+(?:[-+][\w.+-]*)?$/;

/** Applies `update` to the config Changesets wrote, and rewrites it indented with tabs. */
const update_changeset_config = async (
	{ dir, path }: FsOpenedPath,
	update: (config: WrittenConfig) => WrittenConfig
): Promise<void> => {
	const contents = await dir.read_text(path);
	const updated = JSON.stringify(update(JSON.parse(contents)), null, '\t') + '\n';
	if (updated !== contents) await dir.write(path, updated);
};
