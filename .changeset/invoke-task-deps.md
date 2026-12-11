---
'@fuzdev/gro': minor
---

**breaking** refactor: the per-run values a run hands its tasks are one `InvokeTaskDeps` (`GroHandles`' `fs_paths`, `import_module`, `env`, `spawn`, `stdout`, `stderr`, with `raw_rest_args` and `platform`), taken first by `invoke_task(deps, task_name, args, options)`, `run_task(deps, task_meta, args, options)`, and `invoke_cli(deps, task_args, config)`; `InvokeTaskOptions` and `RunTaskOptions` keep only what differs per invocation; `create_builtin_host(handles, grants)` takes one `GroHandles`; `GroMainDeps` extends `GroHandles` in place of its `host_root`; `BuiltinHostRoot` and `BuiltinHostInvocation` are removed
