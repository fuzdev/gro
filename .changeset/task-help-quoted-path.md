---
'@fuzdev/gro': patch
---

fix: a project task's `--help` prints its command with the path quoted for a shell, as `gro task 'src/a b.task.ts'`, where it printed the path as it is, which a shell splits at the space
