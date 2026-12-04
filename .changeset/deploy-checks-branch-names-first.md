---
'@fuzdev/gro': patch
---

fix: `gro deploy` refuses a `--source` or `--target` that git would read as more than one name before any git call, where a bad `--target` was refused only after checking out and pulling the source; `git.ts` exports `assert_git_ref_name`, the check every function there runs on a branch or tag name. The refusals of a target needing `--force` or `--dangerous` now come before the deploy directory's checks, as they read only the args
