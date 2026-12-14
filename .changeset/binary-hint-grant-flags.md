---
'@fuzdev/gro': minor
---

**breaking** fix: on gro, the hint for a misplaced grant flag, or for a flag before `gro task`'s path, keeps the grant flags already given after the command word, as the Node gro's does; `GroMainDeps` and `BinaryMainPlan` take a required `grant_flags`, `null` in `GroMainDeps` on the Node gro
