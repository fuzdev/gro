---
'@fuzdev/gro': patch
---

fix: `gro run` on gro matches the `development` condition unless `NODE_ENV` is `production`, as a command of Gro's and the Node gro's `gro run` do, where it matched none, so a package with a `development` target (like `esm-env`'s `DEV`) loads the same file on each
