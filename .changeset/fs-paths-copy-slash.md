---
'@fuzdev/gro': patch
---

fix: `FsPaths.copy_path` reads a trailing `/`, `/.`, or `/..` on either path as `FsDir.copy` does, so `copy_path('a.txt', 'new/')` fails `is_a_directory` and `copy_path('a.txt/', 'new')` fails `not_a_directory`, where the ending was dropped and the file copied
