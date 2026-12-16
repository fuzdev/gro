---
'@fuzdev/gro': patch
---

fix: on Node, `FsDir`'s ops fail as on gro where the two differed:

- `copy` and `rename` refused at both ends fail with the source's failure, in the OS's order: `copy` reads its source before the way to `to`, and `rename` takes the way to `from` before the way to `to`
- `write` with `create_new` onto a symlink that loops or leaves the handle returns `'exists'`, where it followed the link and failed `io_error` or `outside_root`
- `write`, and `open_write` but with `create: false`, of a name a `/` follows fail `is_a_directory` before a final symlink is followed, as the kernel's creating `open` does, where a link that loops or leaves the handle failed `io_error` or `outside_root`
- an op through a handle whose directory, or a directory on the way to it, is now a symlink that loops or dangles fails `outside_root`, where it failed `io_error` or `not_found`, and `stat` returned `null` and `exists` `false`
- an op on a handle's own directory with a file in its place fails `not_a_directory`, where `stat`, `exists`, `read`, `write`, `set_mode`, and `set_times` acted on the file
