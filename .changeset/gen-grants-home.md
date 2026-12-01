---
'@fuzdev/gro': patch
---

fix: `gen`'s builtin grants include the `HOME` environment variable, so on gro a genfile that builds its `FsPaths` with `env.get('HOME')`, as the `gen_task_registry` genfile does, no longer fails with `EnvError` `not_granted: HOME`; `check` and `sync`, which run `gen`, hold it too
