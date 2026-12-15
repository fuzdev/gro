---
'@fuzdev/gro': minor
---

**breaking** feat: `FsDir.sync()` flushes a handle's directory to storage, `stat` reports `nlink`, and a full filesystem is the `FsError` kind `no_space`

- `FileInfo` has a required `nlink`, so a `FileInfo` built by hand, like a fake `stat`'s, adds one
- a full filesystem was `io_error`; a `switch` on `kind` that handled it there adds `no_space`, and a reached quota is still `io_error`
