---
'@fuzdev/gro': minor
---

**breaking** fix: `package_json_load` fails on a `package.json` that isn't valid JSON or can't be read, where it read one as empty, so a project's default plugins were dropped with no word; a missing file is still empty, and so is a broken one with `parse` `false`
