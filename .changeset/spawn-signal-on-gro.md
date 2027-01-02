---
'@fuzdev/gro': minor
---

feat: gro takes a `spawn` call's `signal`, which it rejected

- `run`, `out`, `out_bytes`, and `start` stop the child when the signal aborts, the result of kind `aborted`, as on Node
- a signal that had aborted starts nothing, and the call rejects with a `SpawnError` of kind `launch_failed`
