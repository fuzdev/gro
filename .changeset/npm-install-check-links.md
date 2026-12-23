---
'@fuzdev/gro': patch
---

fix: `npm_install_check`, which `gro check` runs, checks links and nested installs, so run `npm i` where it newly fails:

- a workspace member's or a `file:` dependency's link missing from `node_modules` fails, where it passed
- a package in the own `node_modules` of a member, or of a `file:` dependency in the project, that's missing or differs from the lockfile fails, where it passed
- an optional `file:` dependency that npm left out passes, where it failed
