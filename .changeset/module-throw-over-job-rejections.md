---
'@fuzdev/gro': patch
---

fix: `gro run` and `gro eval` report a module's top-level throw over the rejections of the jobs that ran in the same drain, as Node does, where a job's rejection came first; and they report a drain's unhandled rejections before the next turn's timers and tasks run, so a rejection handled only in a later turn (a `.catch` attached in a 0 ms timer) now fails the run, as on Node
