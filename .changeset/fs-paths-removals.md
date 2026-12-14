---
'@fuzdev/gro': minor
---

**breaking** feat: an `FsPaths` removes nothing unless it's built to: `create_fs_paths(fs)` has no removals, and `create_fs_paths(fs, {cwd, home})` builds an `FsRemovablePaths`, which does

- `remove_path` and `empty_dir_path` move from `FsPaths` to `FsRemovablePaths`; type what removes through one as `FsRemovablePaths`
- a root that only opens, searches, or copies drops the options, like a genfile's `gen_task_registry(create_fs_paths(fs))`, and needs no `HOME`
- a plugin's `host.fs_paths` has no removals; a plugin that removes builds its own
- `clean_fs`, `load_build_cache_metadata`, `is_build_cache_valid`, and `invoke_task`'s `InvokeTaskDeps` take an `FsRemovablePaths`
- `render_sveltekit_shim_app_env_vars` loses its `cwd_module_specifier`, and the `$app/env/*` modules it renders no longer import `cwd.ts`
