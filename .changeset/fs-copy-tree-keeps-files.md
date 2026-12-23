---
'@fuzdev/gro': patch
---

fix: `FsDir.copy` with `recursive` keeps the file at a destination whose source can't be read, and copies no tree into itself through a mount:

- a file in the tree that can't be read leaves the file at its destination, which was removed first
- a tree that would copy a directory it's filling, or fill one it's copying, as a bind mount can make it, fails `io_error` there, leaving what it copied until then, where it was copied into itself until the disk or a limit stopped it, or lost files of its own, removed or overwritten; on Node, `cp` refused it only where the parent of `to` was there beneath a mount of `from`, or a directory was mounted at its own destination
