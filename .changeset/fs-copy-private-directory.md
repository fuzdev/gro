---
'@fuzdev/gro': patch
---

fix: a directory that a recursive `FsDir.copy` makes has no permission bit for group or others that its source lacks, while the copy runs and when it fails too
