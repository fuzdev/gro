---
'@fuzdev/gro': minor
---

feat: `FsReadDir.open_read` and `FsDir.open_write` open a regular file to hold, an `FsReadFile` with `read(buffer)`, `read_all({max_bytes})`, and `stat()`, or an `FsWriteFile` with `write(data)`, `sync()`, and `stat()`, each closed by `close()` or `await using`; `open_write` takes `create` (`true`, `false`, or `'new'`), `append`, `mode`, and `follow`
