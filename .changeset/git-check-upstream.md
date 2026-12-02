---
'@fuzdev/gro': minor
---

feat: add `git_check_upstream` to `@fuzdev/gro/git.ts`, which reads whether `HEAD`'s commits are on its branch's upstream as the local tracking ref knows it, a `GitUpstreamStatus` of `detached`, `no_upstream`, `gone` (a configured upstream with no remote-tracking ref), `local_upstream` (another local branch, never on-upstream), or `tracking` with the count `ahead`, with `git_head_is_on_upstream` and `git_upstream_status_message` over it; `git_check_workspace` now passes `--untracked-files=normal`, so a `status.showUntrackedFiles=no` in the user's config no longer hides untracked files and lets the workspace read as clean, and `gro check --workspace` prints `git status --untracked-files=normal` on a dirty workspace
