---
'@fuzdev/gro': patch
---

fix: gro waits to print its own lines, `gro eval`'s out-of-memory envelope included, on a full stdout or stderr that something else made non-blocking, where it cut them short or lost them
