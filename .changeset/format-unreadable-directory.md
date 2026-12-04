---
'@fuzdev/gro': patch
---

fix: `gro format` and `gro check` fail with `` cannot read ./src/locked to find the files to format: `` followed by the failure's kind and the OS's detail when a directory, a named file's path (a pattern with glob syntax among them, named as the path), or the ignore file can't be read while finding the files, a default sweep's included, before formatting any, where they failed with an `FsError`'s stack; `format_directory` throws it as a `TaskError`
