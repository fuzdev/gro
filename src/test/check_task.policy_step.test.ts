import { test, assert, vi } from 'vitest';

import { run_check, type Args, type CheckDeps } from '#lib/check.task.ts';

import { create_mock_logger } from './test_helpers.ts';
import { create_mock_fs_dir, create_mock_fs_paths } from './fs_mocks.ts';

/*

gro diffs the policy file natively before a `gro check` command runs, and the Node gro doesn't, so
`check` says so in one line where the project has a policy file, as it does when `--no-policy_diff`
skips the diff on either: a skip is never silent, and a project with no file hears nothing.

*/

// every step off, so the policy line is all `check` says
const NONE = {
	typecheck: false,
	test: false,
	gen: false,
	format: false,
	package_json: false,
	lint: false,
	build: false,
	lockfile: false,
	install: false,
	workspace: false
} as unknown as Args;

const NOT_DIFFED =
	"the Node gro doesn't diff gro.policy.json against what gro runs here; gro check on gro does";
const SKIPPED = '--no-policy_diff skips diffing gro.policy.json against what gro runs here';

const logged = async (
	policy_diff: boolean,
	diffs_policy: boolean,
	has_file: boolean
): Promise<{ info: Array<unknown>; asked: Array<unknown> }> => {
	const project = create_mock_fs_dir('/project');
	project.exists.mockImplementation(async (path) => has_file && path === 'gro.policy.json');
	const log = create_mock_logger();
	const deps: CheckDeps = {
		fs_paths: create_mock_fs_paths(project),
		env: { get: () => undefined },
		programs: { find: () => null },
		invoke_task: vi.fn(() => Promise.resolve()),
		log
	};
	await run_check(
		{ ...NONE, policy_diff },
		{ map_package_json: null, raw_rest_args: [], diffs_policy },
		deps
	);
	return {
		info: vi.mocked(log.info).mock.calls.map((call) => call[0]),
		asked: project.exists.mock.calls.map((call) => call[0])
	};
};

test('on the Node gro, `check` says it diffed no policy file, only where there is one', async () => {
	assert.deepEqual((await logged(true, false, true)).info, [NOT_DIFFED]);
	assert.deepEqual((await logged(true, false, false)).info, []);
});

test('`--no-policy_diff` says it skipped the diff of a policy file on gro and the Node gro', async () => {
	assert.deepEqual((await logged(false, true, true)).info, [SKIPPED]);
	assert.deepEqual((await logged(false, false, true)).info, [SKIPPED]);
	assert.deepEqual((await logged(false, true, false)).info, []);
});

test('on gro, whose diff ran before `check`, `check` says nothing and reads no file', async () => {
	const { info, asked } = await logged(true, true, true);
	assert.deepEqual(info, []);
	assert.deepEqual(asked, []);
});
