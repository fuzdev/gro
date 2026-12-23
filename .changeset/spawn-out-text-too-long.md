---
'@fuzdev/gro': patch
---

fix: on Node, `SpawnProgram.out` rejects with a `RangeError` for output longer than a string holds, about 512 MiB and past the default `max_bytes`, as on gro, where it rejected with Node's own `Error`
