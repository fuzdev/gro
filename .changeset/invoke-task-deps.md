---
'@fuzdev/gro': minor
---

**breaking** refactor: the per-run values a run hands its tasks are one `InvokeTaskDeps` (`GroHandles`' `fs_paths`, `import_module`, `env`, `spawn`, `stdout`, `stderr`, with `raw_rest_args`, `platform`, and `plan`), taken first by `invoke_task(deps, task_name, args, options)`, `run_task(deps, task_meta, args, options)`, and `invoke_cli(deps, task_args, config)`; `InvokeTaskOptions` and `RunTaskOptions` keep only what differs per invocation; `create_builtin_host(handles, grants)` takes one `GroHandles`; `BuiltinHostRoot` and `BuiltinHostInvocation` are removed; `GroPlatform` keeps what differs between runtimes, and `vitest_module_cache`, `diffs_policy`, and `listed_task` move to the new `CommandPlan`, `GroMainDeps.plan`; `GroMainDeps` extends `GroHandles` in place of its `host_root`
