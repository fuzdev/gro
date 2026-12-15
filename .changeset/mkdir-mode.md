---
'@fuzdev/gro': minor
---

feat: `FsDir.mkdir` takes a `mode` for each directory it makes, so a private directory is `0o700` from the start, with no window between `mkdir` and `set_mode`
