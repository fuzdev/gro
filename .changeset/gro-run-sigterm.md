---
'@fuzdev/gro': minor
---

**breaking** fix: on Node, `gro` becomes the process of the command it runs, and `gro run` that of its script, so a script gets a signal once and can shut down cleanly on it, where `gro` died first
- `gro run` no longer loads `gro.config.ts` or prints a line of its own, like `node`
- a `gro` killed by a signal ends by it, where it exited with `128` plus the signal's number; a shell shows the same code
