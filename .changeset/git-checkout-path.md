---
'@fuzdev/gro': patch
---

fix: `git_checkout` never reads its branch as a path, where a name that was no branch but was a file or directory restored that path, losing its uncommitted edits, and returned as if it had switched
