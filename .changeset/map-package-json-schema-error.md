---
'@fuzdev/gro': patch
---

fix: a `package.json` that the config's `map_package_json` returns and that fails the schema is a `TaskError` saying the config's `map_package_json` returned it, followed by the issues, its `cause` the `SchemaError`, where it was a plain `Error` printed with its stack
