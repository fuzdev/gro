---
'@fuzdev/gro': minor
---

**breaking** fix: a `package.json` that isn't valid JSON or can't be read fails every task that reads it, naming the file, where it was read as empty, so a project's default plugins were dropped with no word and `gro typecheck`, `test`, and `lint` said to add a dependency it declares; `package_json_load` fails on one with `parse` `false` too, which skips only the schema, and it, `project_has_dependency`, and `project_has_sveltekit_app` lose their `log` parameter; a missing file is still empty
