---
'@fuzdev/gro': patch
---

fix: `git_pull` and `git_fetch` name no branch when one called with none fails, as `gro upgrade`'s pull does, not `branch 'undefined'`
