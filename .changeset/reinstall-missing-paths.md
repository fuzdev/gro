---
'@fuzdev/gro': patch
---

fix: `gro reinstall` works where npm makes no lockfile, as with `package-lock=false`, or no `node_modules`, as in a project with no deps, where it failed after deleting the other one
