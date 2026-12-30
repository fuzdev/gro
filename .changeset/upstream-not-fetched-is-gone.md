---
'@fuzdev/gro': patch
---

fix: `git_check_upstream` reads an upstream the remote's fetch refspec leaves out as `gone`, as in a `--single-branch` clone, where it threw
