---
'@fuzdev/gro': patch
---

fix: a task's path prints with its control characters and bidi controls escaped wherever a run, a failure, the timings, `--help`, and `gro task`'s listing name it, where they reached the terminal raw
