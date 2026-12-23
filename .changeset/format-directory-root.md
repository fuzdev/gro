---
'@fuzdev/gro': patch
---

fix: `format_directory` adds the root files when `dir` is the root's `src` in any spelling, where it needed the trailing slash, and takes a relative `root`, whose root files it couldn't match against the ignore file
