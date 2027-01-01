---
'@fuzdev/gro': patch
---

fix: `gro publish` says how to undo the version bump when a step between it and the release commit fails, like a GitHub request for the changelog, the install, or gen

- it names `git reset --hard`, and the untracked files to delete after it when there are some, like a first release's `CHANGELOG.md`
- when the workspace already had uncommitted changes, it says to undo the bump by hand, as the reset would discard them: the error of a failed release commit named the reset there too
