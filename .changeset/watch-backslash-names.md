---
'@fuzdev/gro': patch
---

fix: on Node, `watch.dir` reports a file with a `\` in its name, like `a\b`, except beside a symlink `a`, and rejects with `io_error` for a directory whose path holds one, where it reported nothing
