---
'@fuzdev/gro': patch
---

fix: on Node, `FsDir` ops given a path a `/` follows, through a final symlink, fail as on gro:

- `copy` without `recursive` to `link/` fails `is_a_directory` once the way to it resolves, as the kernel's creating open does, where it followed the link and failed `outside_root` or `io_error` for one that leaves the handle or loops
- `copy` with `recursive` of a dangling symlink to `link/` follows the link, so one leaving the handle fails `outside_root`, where it failed `io_error`, `not_a_directory`, or `already_exists` by what was outside
- `write` with `atomic` to a name a `/` follows, through a handle whose directory is gone, a file, or a symlink, fails as the handle's other ops do, `not_found`, `not_a_directory`, or `outside_root`, where it failed `is_a_directory`
- `rename` from a name a `/` follows, through a symlink that leaves the handle, names the source when it fails `not_found` or `not_a_directory`, as on gro, where a directory outside made it name the destination, which told what was outside
