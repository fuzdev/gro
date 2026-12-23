---
'@fuzdev/gro': patch
---

fix: on Node, calls on one open file run in the order they're made, awaited or not, as on gro:

- `FsWriteFile.write` calls made without awaiting the one before interleaved past a write's first chunk, with `append` too, and `FsReadFile.read` calls could take the file out of order
- `stat` and `sync` wait for the writes called before them, and `close` for every call before it, so `read_all` followed by `close` no longer fails `io_error`
