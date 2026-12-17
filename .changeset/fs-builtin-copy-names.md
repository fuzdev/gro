---
'@fuzdev/gro': patch
---

fix: on gro, `FsDir.copy` names `to` for a failure on the way to it, as on Node:

- a `to` whose way loops, holds a name too long, or passes a directory the run can't search failed naming `from`, so `copy('a.txt', 'loop/x')` with `loop` a symlink to itself failed `io_error` naming `a.txt`; it now names `loop/x`, with and without `recursive`
- a failure once the way to `to` resolves, like a directory the run can't write, still names `from`, as on Node
