---
'@fuzdev/gro': patch
---

fix: on gro, a command of Gro's whose project root, the working directory, is or holds the home directory is refused, exit 2, as `gro run`'s already was, since its box reads the root whole: a stray `~/package.json` no longer lets `gro check` from the home directory read all of it
