---
'@fuzdev/gro': minor
---

**breaking** fix: a `package.json` that isn't valid JSON or can't be read fails every task that reads it, naming the file; read as empty, it dropped a project's default plugins and had `gro typecheck`, `test`, and `lint` say to add a dependency it declares
- `package_json_load` fails on one with `parse` `false` too, which skips only the schema; a missing file is still empty
- `package_json_load`, `project_has_dependency`, and `project_has_sveltekit_app` lose their `log` parameter, and `TestDeps` its `log`
