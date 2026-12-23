---
'@fuzdev/gro': patch
---

fix: `gro format` reports a file that isn't UTF-8 and leaves it as it is, where it wrote it back with each malformed byte replaced by U+FFFD; `gro format --check` and `gro check` now fail on such a file
