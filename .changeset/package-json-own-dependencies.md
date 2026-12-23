---
'@fuzdev/gro': patch
---

fix: `package_json_has_dependency` and `project_has_dependency` find a dependency whose version is empty, and none named like `constructor` that `package.json` doesn't list; `package_json_sync` and `package_json_update` type their `package_json` as never `null`, which it never was
