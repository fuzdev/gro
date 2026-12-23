---
'@fuzdev/gro': patch
---

fix: `npm_install_check`, which `gro check` runs, passes three installs npm accepts: a package in both `dependencies` and `optionalDependencies`, one whose own `version` has a leading `v` or `=`, spaces, or build metadata, and a `package.json` or lockfile with a byte-order mark, which `package_json_load` and `package_json_sync` read too
