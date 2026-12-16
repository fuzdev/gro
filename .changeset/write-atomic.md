---
'@fuzdev/gro': minor
---

feat: `FsDir.write` takes `atomic`, which replaces the file whole or not at all, by a fresh file beside it, flushed and renamed over it, then the directory flushed; without `mode` the new file keeps the old one's bits, and a final symlink is refused with `io_error`
