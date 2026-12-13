---
'@fuzdev/gro': minor
---

**breaking** fix: on gro, the hint of a refused grant flag after the command's args, or of a flag before `gro task`'s path, keeps the grant flags given right after the command word, as the Node gro's does; `GroMainDeps` takes a required `grant_flags`, those the root's runtime split off and enforces, `null` on the Node gro, where `gro_main` splits them off itself, and `BinaryMainPlan` a required `grant_flags`, those gro split off
