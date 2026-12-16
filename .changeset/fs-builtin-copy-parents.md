---
'@fuzdev/gro': patch
---

fix: on gro, `FsDir`'s ops fail as on Node where the two differed:

- `copy` with `recursive` to a path whose parent directory is already there copies into it, where it failed `already_exists`, so `copy('src', 'dist/src', {recursive: true})` failed whenever `dist` existed
- `copy` with `recursive` of a dangling symlink fails `not_a_directory` when the parent of `to` is a file, or when `to` names a file with a trailing `/`, where it failed `already_exists`
- `symlink` naming a handle's own directory fails as the handle's other ops do once that directory is gone, `not_found`, or replaced, `not_a_directory` for a file and `outside_root` for a symlink, where it returned `'exists'`
