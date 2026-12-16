---
'@fuzdev/gro': patch
---

fix: `gro eval` prints its out-of-memory envelope when V8 runs out of memory on several threads at once, where the process could exit 1 with nothing on stdout
