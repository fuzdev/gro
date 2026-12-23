---
'@fuzdev/gro': patch
---

fix: `task_registry_find` searches a `dir` relative to the project, as its docs say, where it threw a `TypeError`
