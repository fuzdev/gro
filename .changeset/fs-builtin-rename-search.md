---
'@fuzdev/gro': patch
---

fix: on gro, `FsDir.rename` from a directory the run can't search fails as on Node:

- a source in a directory without search permission fails `permission_denied`, as the kernel's walk of the source's directory meets it first, where it failed `not_found` or `not_a_directory` when the destination's directory was missing or a file, so `rename('shut/x', 'missing/x')` with `shut` at mode 000 now names the refusal
- a file reached through a symlink, or a non-directory before the destination's directory, still fails `not_a_directory`, as on Node
