---
'@fuzdev/gro': patch
---

fix: `FsRemovablePaths.remove_path` of a path ending in `/.` or `/..` removes only a directory, as `FsDir.remove` does, so `remove_path('link/.')` with `link` a symlink fails `not_a_directory`, where it removed the link
