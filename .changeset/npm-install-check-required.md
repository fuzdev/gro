---
'@fuzdev/gro': patch
---

fix: `npm_install_check`, which `gro check` runs, fails when a package that's `devOptional`, or has an `os` or `cpu`, isn't installed, which passed before: npm leaves out only one locked as `optional`, so run `npm i`
