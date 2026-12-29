---
'@fuzdev/gro': minor
---

**breaking** feat: remove two unused workspace checks, and a parameter of the input path helpers

- `git_check_fully_staged_workspace` and `git_workspace_is_fully_staged` are gone: read `git_check_workspace`'s status in their place
- `resolve_input_paths` and `get_possible_paths` no longer take `extensions`, and try each path only as it is
