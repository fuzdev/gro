---
'@fuzdev/gro': patch
---

fix: the errors of `git_check_workspace` and `git_check_upstream` escape control and format characters in git's own message, keeping its line breaks and tabs
