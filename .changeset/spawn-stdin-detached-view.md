---
'@fuzdev/gro': patch
---

fix: on the Node gro, `spawn`'s `stdin` data and a started child's `stdin.write` refuse a view of a detached buffer with gro's `TypeError`, `stdin can't write a view of a detached buffer`, where V8's message came through, `write` refusing it after `close` too; a view a resize left out of its buffer's bounds sends nothing, where it threw, as on gro
