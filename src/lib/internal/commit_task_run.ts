import type { TaskContext } from '../task.ts';
import type { Args } from '../commit.task.ts';
import { spawn_result_is_ok } from '../cli.ts';
import { git_push, to_git_program } from '../git.ts';
import { spawn } from '../spawn.ts';
import { TaskError } from '../task_error.ts';

/**
 * Runs `gro commit`, the body `commit.task.ts` imports when the task runs.
 */
export const run_commit_task = async ({ task_args }: TaskContext<Args>): Promise<void> => {
	const {
		_: [message],
		origin
	} = task_args;

	// signs and pushes with whatever the user's git is set up with, so the whole environment
	const git = to_git_program(spawn, { pass_env: 'all' });

	// `Args` holds exactly one positional
	const commit_result = await git.run(['commit', '-a', '-m', message!]);
	if (!spawn_result_is_ok(commit_result)) {
		throw new TaskError('`git commit` failed, so nothing was pushed');
	}
	// read after the commit, since a branch with no commit yet can't be read
	await git_push(git, origin, undefined, undefined, true);
};
