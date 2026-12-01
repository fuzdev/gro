---
'@fuzdev/gro': minor
---

fix: the paths `gro format` lists print their control characters escaped, and both of its lists sort by code unit

**breaking** `gro format` fails, naming each, when a file or glob it's given finds no file to format (a missing path, a directory, a file of a type it doesn't format, or a glob matching none), before formatting any, where it skipped each in silence and exited 0; with no patterns, `gro format` and `gro check` sweep as before
