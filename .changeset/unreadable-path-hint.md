---
'@fuzdev/gro': patch
---

fix: `gro` given a path it can't read, like one under a directory without permission, no longer says `Nothing is at` it, and prints the rule for task paths instead
